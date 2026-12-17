#![allow(missing_docs)]
//! Single-source-of-truth registry for emulated Java/Android framework classes.
//!
//! Adding a new class means defining one [`ClassDef`] and adding it to [`builtins::ALL_CLASSES`].
//! From that single definition, [`ClassRegistry`] automatically serves:
//! - `new-instance` constructibility ([`ClassRegistry::is_constructible`])
//! - transitive `instance-of` / `check-cast` subtyping ([`ClassRegistry::is_subtype`])
//! - `Class.getSuperclass()` ([`ClassRegistry::superclass`])
//! - O(1) dispatch for constructors, static methods, instance methods (with superclass walk),
//!   static fields, and instance fields
//! - CLI/MCP introspection ([`ClassRegistry::all_classes`])

pub mod builtins;

use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::rc::Rc;
use std::sync::OnceLock;

use crate::eval::Evaluator;
use crate::refusal::EvalResult;
use crate::value::{EvalValue, ObjId};

/// Shared handle to a registered class's runtime state.
pub type NativeHandle = Rc<RefCell<dyn NativeObject>>;

/// Object-safe runtime state owned by one registered framework class.
pub trait NativeObject: Any + fmt::Debug {
    /// JVM descriptor of this object's concrete class (e.g. `"Ljava/util/Locale;"`).
    fn class_desc(&self) -> &'static str;

    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;

    /// Optional custom `Object.toString()` formatting.
    fn to_java_string(&self) -> Option<String> {
        None
    }

    /// Optional custom `Object.equals(Object)` comparison against another native object.
    fn java_equals(&self, _other: &dyn NativeObject) -> Option<bool> {
        None
    }

    /// Optional custom `Object.hashCode()`.
    fn java_hash_code(&self) -> Option<i32> {
        None
    }
}

/// Constructor handler: `(ev, receiver_val, desc, args)`.
pub type CtorFn = fn(&mut Evaluator<'_, '_>, &EvalValue, &str, &[EvalValue]) -> EvalResult<()>;

/// Static method handler: `(ev, class, name, desc, args)`.
pub type StaticMethodFn =
    fn(&mut Evaluator<'_, '_>, &str, &str, &str, &[EvalValue]) -> EvalResult<Option<EvalValue>>;

/// Instance method handler: `(ev, recv_id, handle, name, desc, args)`.
pub type InstanceMethodFn = fn(
    &mut Evaluator<'_, '_>,
    ObjId,
    &NativeHandle,
    &str,
    &str,
    &[EvalValue],
) -> EvalResult<Option<EvalValue>>;

/// Static field reader: `(ev, class, name, ty)`.
pub type StaticFieldFn = fn(&mut Evaluator<'_, '_>, &str, &str, &str) -> EvalResult<EvalValue>;

/// Instance field reader: `(ev, handle, name, ty)`.
pub type InstanceFieldFn =
    fn(&mut Evaluator<'_, '_>, &NativeHandle, &str, &str) -> EvalResult<Option<EvalValue>>;

pub struct CtorDef {
    pub desc: &'static str,
    pub handler: CtorFn,
}

pub struct StaticMethodDef {
    pub name: &'static str,
    pub desc: &'static str,
    pub handler: StaticMethodFn,
}

pub struct InstanceMethodDef {
    pub name: &'static str,
    pub desc: &'static str,
    pub handler: InstanceMethodFn,
}

pub struct StaticFieldDef {
    pub name: &'static str,
    pub ty: &'static str,
    pub handler: StaticFieldFn,
}

pub struct InstanceFieldDef {
    pub name: &'static str,
    pub ty: &'static str,
    pub handler: InstanceFieldFn,
}

/// Complete, self-contained descriptor for one emulated framework class.
pub struct ClassDef {
    pub desc: &'static str,
    /// Direct superclass (`None` implies `Ljava/lang/Object;`).
    pub superclass: Option<&'static str>,
    /// Direct interfaces / additional supertypes.
    pub interfaces: &'static [&'static str],
    /// Whether `new-instance` is allowed on this class.
    pub constructible: bool,
    pub static_fields: &'static [StaticFieldDef],
    pub instance_fields: &'static [InstanceFieldDef],
    pub ctors: &'static [CtorDef],
    pub static_methods: &'static [StaticMethodDef],
    pub instance_methods: &'static [InstanceMethodDef],
}

/// Indexed, read-only registry built once from [`builtins::ALL_CLASSES`].
pub struct ClassRegistry {
    classes: HashMap<&'static str, &'static ClassDef>,
    supertypes: HashMap<&'static str, HashSet<&'static str>>,
    ctors: HashMap<(&'static str, &'static str), CtorFn>,
    static_methods: HashMap<(&'static str, &'static str, &'static str), StaticMethodFn>,
    instance_methods: HashMap<(&'static str, &'static str, &'static str), InstanceMethodFn>,
    static_fields: HashMap<(&'static str, &'static str, &'static str), StaticFieldFn>,
    instance_fields: HashMap<(&'static str, &'static str, &'static str), InstanceFieldFn>,
}

static REGISTRY: OnceLock<ClassRegistry> = OnceLock::new();

/// Global singleton [`ClassRegistry`].
pub fn registry() -> &'static ClassRegistry {
    REGISTRY.get_or_init(|| ClassRegistry::build(builtins::ALL_CLASSES))
}

impl ClassRegistry {
    fn build(defs: &'static [&'static ClassDef]) -> Self {
        let mut classes = HashMap::with_capacity(defs.len());
        let mut ctors = HashMap::new();
        let mut static_methods = HashMap::new();
        let mut instance_methods = HashMap::new();
        let mut static_fields = HashMap::new();
        let mut instance_fields = HashMap::new();

        for &def in defs {
            classes.insert(def.desc, def);
            for c in def.ctors {
                ctors.insert((def.desc, c.desc), c.handler);
            }
            for m in def.static_methods {
                static_methods.insert((def.desc, m.name, m.desc), m.handler);
            }
            for m in def.instance_methods {
                instance_methods.insert((def.desc, m.name, m.desc), m.handler);
            }
            for f in def.static_fields {
                static_fields.insert((def.desc, f.name, f.ty), f.handler);
            }
            for f in def.instance_fields {
                instance_fields.insert((def.desc, f.name, f.ty), f.handler);
            }
        }

        // Precompute transitive supertypes for O(1) subtype checks.
        let mut supertypes: HashMap<&'static str, HashSet<&'static str>> =
            HashMap::with_capacity(defs.len());
        for &def in defs {
            let mut set = HashSet::new();
            let mut stack: Vec<&'static str> = Vec::new();
            if let Some(sc) = def.superclass {
                stack.push(sc);
            }
            for &iface in def.interfaces {
                stack.push(iface);
            }
            while let Some(cur) = stack.pop() {
                if !set.insert(cur) {
                    continue;
                }
                if let Some(parent) = classes.get(cur) {
                    if let Some(sc) = parent.superclass {
                        stack.push(sc);
                    }
                    for &iface in parent.interfaces {
                        stack.push(iface);
                    }
                }
            }
            supertypes.insert(def.desc, set);
        }

        Self {
            classes,
            supertypes,
            ctors,
            static_methods,
            instance_methods,
            static_fields,
            instance_fields,
        }
    }

    /// All registered class definitions (for CLI introspection / coverage reports).
    #[must_use]
    pub fn all_classes(&self) -> &'static [&'static ClassDef] {
        builtins::ALL_CLASSES
    }

    #[must_use]
    pub fn get(&self, desc: &str) -> Option<&'static ClassDef> {
        self.classes.get(desc).copied()
    }

    #[must_use]
    pub fn is_constructible(&self, desc: &str) -> Option<bool> {
        self.classes.get(desc).map(|d| d.constructible)
    }

    #[must_use]
    pub fn superclass(&self, desc: &str) -> Option<&'static str> {
        self.classes
            .get(desc)
            .map(|d| d.superclass.unwrap_or("Ljava/lang/Object;"))
    }

    /// `Some(true/false)` when `sub` is a registered class; `None` if `sub` is not in the registry.
    #[must_use]
    pub fn is_subtype(&self, sub: &str, sup: &str) -> Option<bool> {
        let set = self.supertypes.get(sub)?;
        Some(sub == sup || sup == "Ljava/lang/Object;" || set.contains(sup))
    }

    #[must_use]
    pub fn ctor(&self, desc: &str, proto: &str) -> Option<CtorFn> {
        self.ctors.get(&(desc, proto)).copied()
    }

    #[must_use]
    pub fn static_method(&self, class: &str, name: &str, desc: &str) -> Option<StaticMethodFn> {
        self.static_methods.get(&(class, name, desc)).copied()
    }

    /// Resolves an instance method on `class`, walking registered superclasses on miss.
    #[must_use]
    pub fn instance_method(&self, class: &str, name: &str, desc: &str) -> Option<InstanceMethodFn> {
        let mut cur = Some(class);
        while let Some(c) = cur {
            if let Some(&h) = self.instance_methods.get(&(c, name, desc)) {
                return Some(h);
            }
            cur = self.classes.get(c).and_then(|d| d.superclass);
        }
        None
    }

    #[must_use]
    pub fn static_field(&self, class: &str, name: &str, ty: &str) -> Option<StaticFieldFn> {
        self.static_fields.get(&(class, name, ty)).copied()
    }

    #[must_use]
    pub fn instance_field(&self, class: &str, name: &str, ty: &str) -> Option<InstanceFieldFn> {
        let mut cur = Some(class);
        while let Some(c) = cur {
            if let Some(&h) = self.instance_fields.get(&(c, name, ty)) {
                return Some(h);
            }
            cur = self.classes.get(c).and_then(|d| d.superclass);
        }
        None
    }
}
