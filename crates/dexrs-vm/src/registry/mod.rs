#![allow(missing_docs)]
#![allow(
    clippy::unnecessary_wraps,
    reason = "handlers share the function pointer types of `ClassDef`"
)]
#![allow(
    clippy::many_single_char_names,
    reason = "member handlers name their operands as the Java signatures do"
)]
//! Single-source-of-truth registry for emulated Java/Android framework classes.
//!
//! Adding a new class means defining one [`ClassDef`] (with the `class!` macro) and adding it to
//! its module's `ALL_CLASSES`.
//! From that single definition, [`ClassRegistry`] automatically serves:
//! - `new-instance` constructibility ([`ClassRegistry::is_constructible`])
//! - transitive `instance-of` / `check-cast` subtyping ([`ClassRegistry::is_subtype`])
//! - `Class.getSuperclass()` ([`ClassRegistry::superclass`])
//! - O(1) dispatch for constructors, static methods, instance methods (with superclass walk),
//!   static fields, and instance fields
//! - CLI/MCP introspection ([`ClassRegistry::all_classes`])

/// Defines one [`ClassDef`]:
///
/// ```text
/// class! {
///     /// Docs.
///     NAME = "Lpkg/Cls;" extends "Lpkg/Super;" implements ["Lpkg/Iface;"];
///     new "(I)V" => ctor_handler;                    // omit every `new` for an abstract class
///     sget "FIELD" "I" => static_field_handler;
///     iget "field" "I" => instance_field_handler;
///     static "name" "()V" => static_method_handler;
///     fn "name" | "alias" "()V" => instance_method_handler;
/// }
/// ```
///
/// Handlers are paths or non-capturing closures of [`CtorFn`], [`StaticFieldFn`],
/// [`InstanceFieldFn`], [`StaticMethodFn`] and [`InstanceMethodFn`]. The entries come in the
/// order above.
macro_rules! class {
    (
        $(#[$meta:meta])*
        $name:ident = $desc:literal extends $sup:literal implements [$($iface:literal),* $(,)?];
        $( new $cd:literal => $ch:expr; )*
        $( sget $sfn:literal $sft:literal => $sfh:expr; )*
        $( iget $ifn:literal $ift:literal => $ifh:expr; )*
        $( static $( $sn:literal )|+ $sd:literal => $sh:expr; )*
        $( fn $( $mn:literal )|+ $md:literal => $mh:expr; )*
    ) => {
        $(#[$meta])*
        pub static $name: $crate::registry::ClassDef = $crate::registry::ClassDef {
            desc: $desc,
            // An interface has no superclass (`extends ""`).
            superclass: if $sup.is_empty() { None } else { Some($sup) },
            interfaces: &[$($iface),*],
            constructible: { let ctors: &[&str] = &[$($cd),*]; !ctors.is_empty() },
            static_fields: &[$($crate::registry::StaticFieldDef {
                name: $sfn, ty: $sft, handler: $sfh,
            }),*],
            instance_fields: &[$($crate::registry::InstanceFieldDef {
                name: $ifn, ty: $ift, handler: $ifh,
            }),*],
            ctors: &[$($crate::registry::CtorDef { desc: $cd, handler: $ch }),*],
            static_methods: &[$($($crate::registry::StaticMethodDef {
                name: $sn, desc: $sd, handler: $sh,
            },)+)*],
            instance_methods: &[$($($crate::registry::InstanceMethodDef {
                name: $mn, desc: $md, handler: $mh,
            },)+)*],
        };
    };
}

/// Implements [`NativeObject`] for a state type whose class descriptor is the given literal or
/// (`self => expr`) computed from the value.
macro_rules! native_object {
    ($ty:ty, $this:ident => $desc:expr $(, $($extra:item)+)?) => {
        impl $crate::registry::NativeObject for $ty {
            fn class_desc(&self) -> &'static str {
                let $this = self;
                $desc
            }
            fn as_any(&self) -> &dyn std::any::Any {
                self
            }
            fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
                self
            }
            $($($extra)+)?
        }
    };
}

pub mod accounts;
pub mod android;
pub mod assets;
pub mod builtins;
pub mod clock;
pub mod collections;
pub mod concurrent;
pub mod crypto;
pub mod factories;
pub mod files;
pub mod io_in;
pub mod io_out;
pub mod io_text;
pub mod json;
pub mod lang;
pub mod logging;
pub mod maps;
pub mod net;
pub mod nio;
pub mod os;
pub mod regex;
pub(crate) mod regex_engine;
pub mod scanner;
pub mod service_loader;
pub mod small;
pub mod sqlite;
pub mod stream;
pub mod sun_misc;
pub(crate) mod support;
pub mod text;
pub mod thread;
pub(crate) mod throwable;
pub mod timer;
pub mod timezone;
pub mod types;
pub mod uri;
pub mod zip;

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

    /// The object as a wire recipe the JDK helper session can rebuild, for a value class that
    /// must cross to an algorithm only the helper has.
    fn session_recipe(&self) -> Option<dexrs_plugin::WireValue> {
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
    /// Direct superclass, `None` for an interface.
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

/// Every registered class, by module.
static MODULES: &[&[&ClassDef]] = &[
    builtins::ALL_CLASSES,
    accounts::ALL_CLASSES,
    android::ALL_CLASSES,
    assets::ALL_CLASSES,
    clock::ALL_CLASSES,
    factories::ALL_CLASSES,
    files::ALL_CLASSES,
    scanner::ALL_CLASSES,
    service_loader::ALL_CLASSES,
    json::ALL_CLASSES,
    lang::ALL_CLASSES,
    os::ALL_CLASSES,
    timer::ALL_CLASSES,
    timezone::ALL_CLASSES,
    thread::ALL_CLASSES,
    collections::ALL_CLASSES,
    concurrent::ALL_CLASSES,
    maps::ALL_CLASSES,
    io_in::ALL_CLASSES,
    io_out::ALL_CLASSES,
    io_text::ALL_CLASSES,
    zip::ALL_CLASSES,
    crypto::ALL_CLASSES,
    net::ALL_CLASSES,
    nio::ALL_CLASSES,
    regex::ALL_CLASSES,
    small::ALL_CLASSES,
    sqlite::ALL_CLASSES,
    stream::ALL_CLASSES,
    sun_misc::ALL_CLASSES,
    logging::ALL_CLASSES,
    text::ALL_CLASSES,
    uri::ALL_CLASSES,
];

/// Indexed, read-only registry built once from the modules' `ALL_CLASSES`.
pub struct ClassRegistry {
    all: Vec<&'static ClassDef>,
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
    REGISTRY.get_or_init(|| {
        let mut defs = MODULES.concat();
        defs.extend(nio::typed_classes());
        defs.extend(types::TYPES);
        ClassRegistry::build(defs)
    })
}

impl ClassRegistry {
    fn build(defs: Vec<&'static ClassDef>) -> Self {
        let mut classes = HashMap::with_capacity(defs.len());
        let mut ctors = HashMap::new();
        let mut static_methods = HashMap::new();
        let mut instance_methods = HashMap::new();
        let mut static_fields = HashMap::new();
        let mut instance_fields = HashMap::new();

        for &def in &defs {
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
        for &def in &defs {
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
            all: defs,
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
    pub fn all_classes(&self) -> &[&'static ClassDef] {
        &self.all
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
        self.classes.get(desc)?.superclass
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

    /// `class`, its registered superclasses, then its interfaces: where a member is looked up.
    fn lineage<'a>(&'a self, class: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        let supers = std::iter::successors(Some(class), |c| self.superclass(c));
        let interfaces = self.supertypes.get(class).into_iter().flatten().copied();
        supers.chain(interfaces)
    }

    /// Resolves an instance method on `class`, its superclasses and its interfaces.
    #[must_use]
    pub fn instance_method(&self, class: &str, name: &str, desc: &str) -> Option<InstanceMethodFn> {
        self.lineage(class)
            .find_map(|c| self.instance_methods.get(&(c, name, desc)).copied())
    }

    /// The full descriptor and staticness of method `name` with parameters `params`
    /// (`"(I)"`), looked up on `class` and its registered superclasses: what a reflective
    /// lookup, which names no return type, needs.
    #[must_use]
    pub fn method_sig(&self, class: &str, name: &str, params: &str) -> Option<(String, bool)> {
        let fits = |n: &str, d: &str| {
            n == name
                && d.strip_prefix(params)
                    .is_some_and(|ret| !ret.is_empty() && params.ends_with(')'))
        };
        self.lineage(class)
            .filter_map(|c| self.get(c))
            .find_map(|def| {
                let instance = def.instance_methods.iter().map(|m| (m.name, m.desc, false));
                let statics = def.static_methods.iter().map(|m| (m.name, m.desc, true));
                instance
                    .chain(statics)
                    .find(|(n, d, _)| fits(n, d))
                    .map(|(_, d, is_static)| (d.to_owned(), is_static))
            })
    }

    #[must_use]
    pub fn static_field(&self, class: &str, name: &str, ty: &str) -> Option<StaticFieldFn> {
        self.static_fields.get(&(class, name, ty)).copied()
    }

    /// The type of static field `name` of `class`, which a reflective lookup does not name.
    #[must_use]
    pub fn static_field_type(&self, class: &str, name: &str) -> Option<&'static str> {
        let fields = self.get(class)?.static_fields;
        fields.iter().find(|f| f.name == name).map(|f| f.ty)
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
