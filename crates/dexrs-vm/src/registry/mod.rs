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
use std::hash::Hash;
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

/// Where the members of one class are looked up, in order.
#[derive(Default)]
struct Lineage {
    /// The class and its registered superclasses, nearest first.
    classes: Vec<&'static ClassDef>,
    /// The registered interfaces of those classes, each once, in the order the classes and
    /// interfaces declare them.
    interfaces: Vec<&'static ClassDef>,
    /// Every supertype by name, the ones without a definition here included.
    supertypes: HashSet<&'static str>,
}

/// Indexed, read-only registry built once from the modules' `ALL_CLASSES`.
pub struct ClassRegistry {
    all: Vec<&'static ClassDef>,
    classes: HashMap<&'static str, &'static ClassDef>,
    lineages: HashMap<&'static str, Lineage>,
    ctors: HashMap<(&'static str, &'static str), CtorFn>,
    /// Constructors whose model is not a handler of the class's definition.
    legacy_ctors: HashSet<(&'static str, &'static str)>,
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
        ClassRegistry::build(defs, types::LEGACY_CTORS)
            .unwrap_or_else(|e| unreachable!("the class definitions of the registry: {e}"))
    })
}

/// Adds `key`, which nothing else may define.
fn define<K: Copy + Eq + Hash + fmt::Debug, V>(
    map: &mut HashMap<K, V>,
    key: K,
    value: V,
) -> Result<(), String> {
    match map.insert(key, value) {
        Some(_) => Err(format!("{key:?} is defined twice")),
        None => Ok(()),
    }
}

impl ClassRegistry {
    /// Indexes `defs`, whose order has no effect on any lookup.
    ///
    /// # Errors
    ///
    /// Two definitions of one class or member, a cycle in the hierarchy, a class listed as an
    /// interface, or a legacy constructor of a class that has none or its own handler.
    fn build(
        defs: Vec<&'static ClassDef>,
        legacy: &[(&'static str, &'static [&'static str])],
    ) -> Result<Self, String> {
        let mut classes = HashMap::with_capacity(defs.len());
        let mut ctors = HashMap::new();
        let mut static_methods = HashMap::new();
        let mut instance_methods = HashMap::new();
        let mut static_fields = HashMap::new();
        let mut instance_fields = HashMap::new();

        for &def in &defs {
            define(&mut classes, def.desc, def)?;
            for c in def.ctors {
                define(&mut ctors, (def.desc, c.desc), c.handler)?;
            }
            for m in def.static_methods {
                define(&mut static_methods, (def.desc, m.name, m.desc), m.handler)?;
            }
            for m in def.instance_methods {
                let key = (def.desc, m.name, m.desc);
                if static_methods.contains_key(&key) {
                    return Err(format!("{key:?} is static and not static"));
                }
                define(&mut instance_methods, key, m.handler)?;
            }
            for f in def.static_fields {
                define(&mut static_fields, (def.desc, f.name, f.ty), f.handler)?;
            }
            for f in def.instance_fields {
                define(&mut instance_fields, (def.desc, f.name, f.ty), f.handler)?;
            }
        }

        let mut legacy_ctors = HashSet::new();
        for &(class, descs) in legacy {
            if !classes.get(class).is_some_and(|d| d.constructible) {
                return Err(format!("legacy constructors of {class}"));
            }
            for &desc in descs {
                if ctors.contains_key(&(class, desc)) || !legacy_ctors.insert((class, desc)) {
                    return Err(format!("{class}-><init>{desc} is defined twice"));
                }
            }
        }

        let mut lineages = HashMap::with_capacity(defs.len());
        for &def in &defs {
            lineages.insert(def.desc, Self::lineage_of(def, &classes)?);
        }

        Ok(Self {
            all: defs,
            classes,
            lineages,
            ctors,
            legacy_ctors,
            static_methods,
            instance_methods,
            static_fields,
            instance_fields,
        })
    }

    fn lineage_of(
        def: &'static ClassDef,
        classes: &HashMap<&'static str, &'static ClassDef>,
    ) -> Result<Lineage, String> {
        let mut out = Lineage::default();
        let mut cur = Some(def);
        while let Some(c) = cur {
            out.classes.push(c);
            cur = None;
            if let Some(sup) = c.superclass {
                if sup == def.desc || !out.supertypes.insert(sup) {
                    return Err(format!("{} is in a superclass cycle", def.desc));
                }
                cur = classes.get(sup).copied();
            }
        }
        // Depth first, each interface before its superinterfaces.
        let mut stack: Vec<&'static str> = Vec::new();
        for c in &out.classes {
            stack.extend(c.interfaces);
        }
        stack.reverse();
        while let Some(name) = stack.pop() {
            if name == def.desc {
                return Err(format!("{name} is in an interface cycle"));
            }
            if !out.supertypes.insert(name) {
                continue;
            }
            if let Some(&iface) = classes.get(name) {
                if iface.superclass.is_some() {
                    return Err(format!("{} implements class {name}", def.desc));
                }
                out.interfaces.push(iface);
                stack.extend(iface.interfaces.iter().rev());
            }
        }
        Ok(out)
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
        let set = &self.lineages.get(sub)?.supertypes;
        Some(sub == sup || sup == "Ljava/lang/Object;" || set.contains(sup))
    }

    #[must_use]
    pub fn ctor(&self, desc: &str, proto: &str) -> Option<CtorFn> {
        self.ctors.get(&(desc, proto)).copied()
    }

    /// Whether a registered `class` itself declares constructor `proto`; `None` for a class that
    /// is not in the registry. A superclass's constructor is not one of the class.
    #[must_use]
    pub fn declares_ctor(&self, class: &str, proto: &str) -> Option<bool> {
        self.classes.get(class)?;
        Some(
            self.ctors.contains_key(&(class, proto)) || self.legacy_ctors.contains(&(class, proto)),
        )
    }

    /// Static method `name` of `class` or its nearest superclass that declares it, with the
    /// declaring class. Interfaces do not pass theirs on.
    #[must_use]
    pub fn static_method(
        &self,
        class: &str,
        name: &str,
        desc: &str,
    ) -> Option<(&'static str, StaticMethodFn)> {
        self.lineages.get(class)?.classes.iter().find_map(|c| {
            let handler = self.static_methods.get(&(c.desc, name, desc))?;
            Some((c.desc, *handler))
        })
    }

    /// The one interface of `line` that `declares` a member and has no subinterface there that
    /// does too. `None` if no interface declares it, or if unrelated ones do.
    fn most_specific(
        &self,
        line: &Lineage,
        declares: impl Fn(&ClassDef) -> bool,
    ) -> Option<&'static ClassDef> {
        let found: Vec<_> = line
            .interfaces
            .iter()
            .copied()
            .filter(|i| declares(i))
            .collect();
        let mut specific = found.iter().copied().filter(|i| {
            !found
                .iter()
                .any(|o| o.desc != i.desc && self.is_subtype(o.desc, i.desc) == Some(true))
        });
        specific.next().filter(|_| specific.next().is_none())
    }

    /// Resolves an instance method on `class`, its superclasses, then the most specific of their
    /// interfaces.
    #[must_use]
    pub fn instance_method(&self, class: &str, name: &str, desc: &str) -> Option<InstanceMethodFn> {
        let line = self.lineages.get(class)?;
        let on = |c: &ClassDef| self.instance_methods.get(&(c.desc, name, desc)).copied();
        line.classes
            .iter()
            .find_map(|c| on(c))
            .or_else(|| on(self.most_specific(line, |i| on(i).is_some())?))
    }

    /// The full descriptor and staticness of method `name` with parameters `params`
    /// (`"(I)"`): what a reflective lookup, which names no return type, needs. It searches in
    /// the order of [`instance_method`](Self::instance_method) and
    /// [`static_method`](Self::static_method). Of a class's methods that differ only in what
    /// they return, it takes the one whose return type is a subtype of the others'.
    #[must_use]
    pub fn method_sig(&self, class: &str, name: &str, params: &str) -> Option<(String, bool)> {
        let line = self.lineages.get(class)?;
        let ret = |desc: &'static str| {
            let ret = desc.strip_prefix(params)?;
            (params.ends_with(')') && !ret.is_empty()).then_some(ret)
        };
        let instance = |c: &ClassDef| -> Vec<_> {
            let all = c.instance_methods.iter().filter(|m| m.name == name);
            all.filter_map(|m| Some((ret(m.desc)?, false))).collect()
        };
        let mut found = Vec::new();
        for c in &line.classes {
            found = instance(c);
            let statics = c.static_methods.iter().filter(|m| m.name == name);
            found.extend(statics.filter_map(|m| Some((ret(m.desc)?, true))));
            if !found.is_empty() {
                break;
            }
        }
        if found.is_empty() {
            found = instance(self.most_specific(line, |i| !instance(i).is_empty())?);
        }
        let below = |a: &str, b: &str| {
            a == b || b == "Ljava/lang/Object;" || self.is_subtype(a, b) == Some(true)
        };
        let (ret, is_static) = found
            .iter()
            .find(|(a, _)| found.iter().all(|(b, _)| below(a, b)))?;
        Some((format!("{params}{ret}"), *is_static))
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
        let line = self.lineages.get(class)?;
        line.classes
            .iter()
            .find_map(|c| self.instance_fields.get(&(c.desc, name, ty)).copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn never(
        _: &mut Evaluator<'_, '_>,
        _: ObjId,
        _: &NativeHandle,
        _: &str,
        _: &str,
        _: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        Ok(None)
    }

    // The return type tells whose `m` a lookup gives.
    class! {
        TOP = "Lt/Top;" extends "" implements [];
        fn "m" "()Ljava/lang/Object;" => never;
    }
    class! {
        LEFT = "Lt/Left;" extends "" implements ["Lt/Top;"];
        fn "m" "()Lt/Left;" => never;
    }
    class! { RIGHT = "Lt/Right;" extends "" implements ["Lt/Top;"]; }
    class! {
        OTHER = "Lt/Other;" extends "" implements [];
        fn "m" "()Ljava/lang/Object;" => never;
    }
    class! { DIAMOND = "Lt/Diamond;" extends "Lt/Base;" implements ["Lt/Left;"]; }
    class! {
        BASE = "Lt/Base;" extends "Ljava/lang/Object;" implements ["Lt/Right;"];
        new "()V" => |_, _, _, _| Ok(());
    }
    class! { CLASH = "Lt/Clash;" extends "Ljava/lang/Object;" implements ["Lt/Left;", "Lt/Other;"]; }
    class! {
        OWN = "Lt/Own;" extends "Ljava/lang/Object;" implements [];
        fn "m" "()Lt/Own;" => never;
        fn "m" "(I)Lt/Own;" => never;
    }
    class! { SUB = "Lt/Sub;" extends "Lt/Own;" implements ["Lt/Left;", "Lt/Other;"]; }

    #[test]
    fn lookups_do_not_depend_on_the_order_of_definitions() {
        let mut defs: Vec<&'static ClassDef> = vec![
            &TOP, &LEFT, &RIGHT, &OTHER, &DIAMOND, &BASE, &CLASH, &OWN, &SUB,
        ];
        for _ in 0..2 {
            let r = ClassRegistry::build(defs.clone(), &[]).unwrap();
            let sig = |class: &str, params: &str| r.method_sig(class, "m", params).map(|s| s.0);
            // `Left` overrides the `m` that `Right` has from `Top`.
            assert_eq!(sig("Lt/Diamond;", "()").unwrap(), "()Lt/Left;");
            assert!(
                r.instance_method("Lt/Diamond;", "m", "()Ljava/lang/Object;")
                    .is_some()
            );
            // Neither of two unrelated interfaces is preferred.
            assert_eq!(sig("Lt/Clash;", "()"), None);
            assert!(
                r.instance_method("Lt/Clash;", "m", "()Ljava/lang/Object;")
                    .is_none()
            );
            // A superclass comes before every interface, with all its overloads.
            assert_eq!(sig("Lt/Sub;", "()").unwrap(), "()Lt/Own;");
            assert_eq!(sig("Lt/Sub;", "(I)").unwrap(), "(I)Lt/Own;");
            assert_eq!(r.is_subtype("Lt/Diamond;", "Lt/Top;"), Some(true));
            assert_eq!(r.declares_ctor("Lt/Base;", "()V"), Some(true));
            assert_eq!(r.declares_ctor("Lt/Diamond;", "()V"), Some(false));
            assert_eq!(r.declares_ctor("Lt/Unknown;", "()V"), None);
            defs.reverse();
        }
    }

    #[test]
    fn duplicates_and_cycles_are_rejected() {
        class! {
            TWICE = "Lt/Twice;" extends "Ljava/lang/Object;" implements [];
            fn "m" | "m" "()V" => never;
        }
        class! { A = "Lt/A;" extends "Lt/B;" implements []; }
        class! { B = "Lt/B;" extends "Lt/A;" implements []; }
        class! { BELOW = "Lt/Below;" extends "Lt/A;" implements []; }
        class! { I = "Lt/I;" extends "" implements ["Lt/J;"]; }
        class! { J = "Lt/J;" extends "" implements ["Lt/I;"]; }
        class! { WRONG = "Lt/Wrong;" extends "Ljava/lang/Object;" implements ["Lt/Own;"]; }
        let bad: [&[&'static ClassDef]; 5] = [
            &[&OWN, &OWN],
            &[&TWICE],
            &[&BELOW, &A, &B],
            &[&I, &J],
            &[&WRONG, &OWN],
        ];
        for defs in bad {
            let mut defs = defs.to_vec();
            assert!(ClassRegistry::build(defs.clone(), &[]).is_err());
            defs.reverse();
            assert!(ClassRegistry::build(defs, &[]).is_err());
        }
        // A legacy constructor of a class that has it already, or that nobody allocates.
        assert!(ClassRegistry::build(vec![&BASE], &[("Lt/Base;", &["()V"])]).is_err());
        assert!(ClassRegistry::build(vec![&OWN], &[("Lt/Own;", &["()V"])]).is_err());
    }

    /// Every member of the catalog is found from every class that has it, and every class code
    /// may allocate has a constructor.
    #[test]
    fn the_catalog_has_no_ambiguous_member() {
        let r = registry();
        for def in r.all_classes() {
            let line = &r.lineages[def.desc];
            for c in line.classes.iter().chain(&line.interfaces) {
                for m in c.instance_methods {
                    let at = format!("{}->{}{}", def.desc, m.name, m.desc);
                    assert!(
                        r.instance_method(def.desc, m.name, m.desc).is_some(),
                        "{at}"
                    );
                    let params = &m.desc[..=m.desc.rfind(')').unwrap()];
                    assert!(r.method_sig(def.desc, m.name, params).is_some(), "{at}");
                }
            }
            let mut ctors = r.ctors.keys().chain(&r.legacy_ctors);
            assert!(
                !def.constructible || ctors.any(|c| c.0 == def.desc),
                "{}",
                def.desc
            );
        }
    }
}
