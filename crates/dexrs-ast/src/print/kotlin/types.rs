//! Kotlin types (`docs/KOTLIN.md` §5.3), class names and imports (§5.1).
//!
//! A JDK type Kotlin maps prints as the Kotlin type (`Any`, `String`, `Int?`,
//! `MutableList<T>`); a primitive array as `IntArray` and the like, another array as
//! `Array<T?>`; a raw generic type with star projections; a function type
//! (`kotlin.jvm.functions.FunctionN`) as `(A) -> R`. Classes print through the alias
//! table: a local or anonymous class by its simple name, a member class through its
//! enclosing classes (`Outer.Inner`), a top-level class by its simple name when the import
//! decision gave it that name, else qualified.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_model::{Prim, TypeId};

use super::names::type_descriptor;
use crate::alias::ClassNesting;
use crate::kotlin::{KFunType, KType, KTypeArg};
use crate::print::Printer;
use crate::ty::{JType, JTypeArg};

/// The longest nesting chain followed when printing `Outer.Inner`.
const MAX_NESTING: usize = 32;

/// A JDK type Kotlin maps to a builtin (`docs/KOTLIN.md` §5.3): its descriptor, its
/// Kotlin name (qualified, the last segment printed when free), the mutable form's name
/// (for the collections), and its number of type parameters.
pub(super) struct Mapped {
    pub desc: &'static str,
    pub kotlin: &'static str,
    pub mutable: Option<&'static str>,
    pub params: u16,
}

const fn mapped(
    desc: &'static str,
    kotlin: &'static str,
    mutable: Option<&'static str>,
    params: u16,
) -> Mapped {
    Mapped {
        desc,
        kotlin,
        mutable,
        params,
    }
}

const MAPPED: &[Mapped] = &[
    mapped("Ljava/lang/Object;", "kotlin.Any", None, 0),
    mapped("Ljava/lang/String;", "kotlin.String", None, 0),
    mapped("Ljava/lang/CharSequence;", "kotlin.CharSequence", None, 0),
    mapped("Ljava/lang/Throwable;", "kotlin.Throwable", None, 0),
    mapped("Ljava/lang/Number;", "kotlin.Number", None, 0),
    mapped("Ljava/lang/Comparable;", "kotlin.Comparable", None, 1),
    mapped("Ljava/lang/Enum;", "kotlin.Enum", None, 1),
    mapped("Ljava/lang/Cloneable;", "kotlin.Cloneable", None, 0),
    mapped(
        "Ljava/lang/annotation/Annotation;",
        "kotlin.Annotation",
        None,
        0,
    ),
    mapped("Ljava/lang/Integer;", "kotlin.Int", None, 0),
    mapped("Ljava/lang/Long;", "kotlin.Long", None, 0),
    mapped("Ljava/lang/Short;", "kotlin.Short", None, 0),
    mapped("Ljava/lang/Byte;", "kotlin.Byte", None, 0),
    mapped("Ljava/lang/Character;", "kotlin.Char", None, 0),
    mapped("Ljava/lang/Boolean;", "kotlin.Boolean", None, 0),
    mapped("Ljava/lang/Float;", "kotlin.Float", None, 0),
    mapped("Ljava/lang/Double;", "kotlin.Double", None, 0),
    mapped(
        "Ljava/lang/Iterable;",
        "kotlin.collections.Iterable",
        Some("kotlin.collections.MutableIterable"),
        1,
    ),
    mapped(
        "Ljava/util/Iterator;",
        "kotlin.collections.Iterator",
        Some("kotlin.collections.MutableIterator"),
        1,
    ),
    mapped(
        "Ljava/util/ListIterator;",
        "kotlin.collections.ListIterator",
        Some("kotlin.collections.MutableListIterator"),
        1,
    ),
    mapped(
        "Ljava/util/Collection;",
        "kotlin.collections.Collection",
        Some("kotlin.collections.MutableCollection"),
        1,
    ),
    mapped(
        "Ljava/util/Set;",
        "kotlin.collections.Set",
        Some("kotlin.collections.MutableSet"),
        1,
    ),
    mapped(
        "Ljava/util/List;",
        "kotlin.collections.List",
        Some("kotlin.collections.MutableList"),
        1,
    ),
    mapped(
        "Ljava/util/Map;",
        "kotlin.collections.Map",
        Some("kotlin.collections.MutableMap"),
        2,
    ),
    mapped(
        "Ljava/util/Map$Entry;",
        "kotlin.collections.Map.Entry",
        Some("kotlin.collections.MutableMap.MutableEntry"),
        2,
    ),
];

/// The `java.lang` types that keep their qualified name in Kotlin: a Kotlin default import
/// has a different declaration of that simple name (`kotlin.Deprecated`), or Kotlin maps
/// the box (`Integer`'s statics are reached through `java.lang.Integer`).
const JAVA_LANG_QUALIFIED: &[&str] = &["Deprecated", "SuppressWarnings", "Override"];

/// Type parameter counts of JDK types the Kotlin printer names raw often enough to know
/// (`Class<*>`), besides [`MAPPED`].
const KNOWN_PARAMS: &[(&str, u16)] = &[
    ("Ljava/lang/Class;", 1),
    ("Ljava/lang/ThreadLocal;", 1),
    ("Ljava/lang/ref/WeakReference;", 1),
    ("Ljava/lang/ref/SoftReference;", 1),
    ("Ljava/util/ArrayList;", 1),
    ("Ljava/util/LinkedList;", 1),
    ("Ljava/util/HashMap;", 2),
    ("Ljava/util/LinkedHashMap;", 2),
    ("Ljava/util/TreeMap;", 2),
    ("Ljava/util/HashSet;", 1),
    ("Ljava/util/LinkedHashSet;", 1),
    ("Ljava/util/TreeSet;", 1),
    ("Ljava/util/Comparator;", 1),
    ("Ljava/util/concurrent/Callable;", 1),
    ("Ljava/util/concurrent/Future;", 1),
    ("Ljava/util/concurrent/atomic/AtomicReference;", 1),
    ("Ljava/util/function/Function;", 2),
    ("Ljava/util/function/Supplier;", 1),
    ("Ljava/util/function/Consumer;", 1),
    ("Ljava/util/function/Predicate;", 1),
    ("Ljava/util/function/BiFunction;", 3),
];

/// How a declared reference type prints its nullability.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::print) enum KtNull {
    /// `T`: a type argument, a creation, a supertype, a class literal.
    NotNull,
    /// `T?` for a reference (a primitive stays primitive): a declaration from the JVM
    /// form (`docs/KOTLIN.md` §5.3), a cast to a nullable type.
    Nullable,
}

impl Printer<'_> {
    /// The descriptor of `ty`, empty when unknown.
    pub(in crate::print) fn kt_desc(&self, ty: TypeId) -> &str {
        type_descriptor(self.symbols, ty).unwrap_or("")
    }

    /// The mapped-types row of `ty`.
    pub(super) fn kt_mapped(&self, ty: TypeId) -> Option<&'static Mapped> {
        let d = self.kt_desc(ty);
        MAPPED.iter().find(|m| m.desc == d)
    }

    /// Whether `ty` is a JDK type Kotlin maps (`Any`, `String`, a box, a collection).
    pub(in crate::print) fn kt_is_mapped(&self, ty: TypeId) -> bool {
        self.kt_mapped(ty).is_some()
    }

    /// The number of type parameters `ty` declares, when known.
    pub(in crate::print) fn kt_type_param_count(&self, ty: TypeId) -> Option<u16> {
        if let Some(m) = self.kt_mapped(ty) {
            return Some(m.params);
        }
        if let Some(c) = self.by_type.get(&ty) {
            let n = c
                .kotlin
                .as_deref()
                .map_or(c.type_params.len(), |kd| kd.type_params.len());
            return u16::try_from(n).ok();
        }
        if let Some(n) = self.env.type_param_count(ty) {
            return Some(n);
        }
        let d = self.kt_desc(ty);
        if let Some(n) = function_arity(d) {
            return u16::try_from(n).ok().and_then(|n| n.checked_add(1));
        }
        KNOWN_PARAMS.iter().find(|(k, _)| *k == d).map(|(_, n)| *n)
    }

    /// Decides which referenced top-level types print by simple name (`docs/KOTLIN.md`
    /// §5.1): per simple name at most one, never a name the unit declares, a type
    /// parameter's or a builtin's the unit prints; a type of the unit's package needs no
    /// import, a `java.lang` type none unless the unit's package has a type of that name,
    /// every other one an explicit import (which beats Kotlin's default imports). The
    /// others print qualified.
    pub(in crate::print) fn kt_decide_imports(&mut self, referenced: &BTreeSet<(String, String)>) {
        let mut by_simple: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (pkg, simple) in referenced {
            by_simple.entry(simple).or_default().push(pkg);
        }
        for (simple, pkgs) in by_simple {
            if self.unit_names.contains(simple)
                || self.type_params.contains(simple)
                || super::types::is_builtin_simple(simple)
                || self.qualify_all
            {
                continue;
            }
            let own = self.pkg.as_str();
            let pick = if pkgs.contains(&own) {
                Some(own)
            } else if self.env.package_has(own, simple) {
                // An explicit import beats the package's own type of that name.
                pkgs.first().copied()
            } else if pkgs.contains(&"java.lang") && !JAVA_LANG_QUALIFIED.contains(&simple) {
                Some("java.lang")
            } else {
                pkgs.first().copied()
            };
            let Some(pkg) = pick else { continue };
            if pkg == "java.lang" && JAVA_LANG_QUALIFIED.contains(&simple) {
                continue;
            }
            self.simple_types
                .insert((pkg.to_owned(), simple.to_owned()));
            self.simple_names.insert(simple.into());
            let implicit = pkg == own || (pkg == "java.lang" && !self.env.package_has(own, simple));
            if !implicit {
                let ident = super::names::kotlin_name(simple)
                    .unwrap_or_else(|| "`dexrs$unprintable`".to_owned());
                if pkg.is_empty() {
                    self.imports.push(ident);
                } else {
                    self.imports
                        .push(format!("{}.{ident}", super::names::escape_path(pkg)));
                }
            }
        }
        self.imports.sort();
    }

    /// Writes the top-level type `pkg.simple` by its simple name or qualified.
    pub(in crate::print) fn kt_top_level(&mut self, pkg: &str, simple: &str) {
        if !self.emit() {
            self.referenced.insert((pkg.to_owned(), simple.to_owned()));
            self.heads.insert(simple.into());
            if let Some(root) = pkg.split('.').next().filter(|r| !r.is_empty()) {
                self.heads.insert(root.into());
            }
            return;
        }
        if self
            .simple_types
            .contains(&(pkg.to_owned(), simple.to_owned()))
            || (pkg == self.pkg && (pkg.is_empty() || self.top_simple.as_deref() == Some(simple)))
        {
            self.kt_ident(simple);
            return;
        }
        if pkg.is_empty() {
            // A root-package declaration referenced from a named package cannot be qualified
            // in Kotlin; if it could not be imported, record it as obscured.
            self.obscured_names.insert(simple.to_owned());
            self.kt_ident(simple);
            return;
        }
        self.ktp.qualified.insert(simple.to_owned());
        let path = super::names::escape_path(pkg);
        self.out.w(&path);
        self.out.w(".");
        self.kt_ident(simple);
    }

    /// Writes the name of class `ty` (no type arguments): a local or anonymous class by
    /// its simple name, a member class as `Outer.Inner`, a top-level class as the imports
    /// decided. A JDK type Kotlin maps prints by its Java name, qualified
    /// (`java.lang.Integer`): only its statics and its class literal name it so.
    pub(in crate::print) fn kt_class_ref(&mut self, ty: TypeId) {
        self.kt_class_ref_at(ty, 0);
    }

    fn kt_class_ref_at(&mut self, ty: TypeId, level: usize) {
        if self.kt_is_mapped(ty) {
            let d = self.kt_desc(ty).to_owned();
            let name = d
                .strip_prefix('L')
                .and_then(|x| x.strip_suffix(';'))
                .unwrap_or("java/lang/Object")
                .replace(['/', '$'], ".");
            self.out.w(&super::names::escape_path(&name));
            return;
        }
        let name = self.aliases.class_name(self.symbols, ty);
        let simple = name.simple.clone().into_owned();
        match (name.nesting, name.outer) {
            (ClassNesting::Local | ClassNesting::Anonymous, _) => {
                self.heads.insert(simple.as_str().into());
                self.kt_ident(&simple);
            }
            (ClassNesting::Member, Some(outer)) if level < MAX_NESTING => {
                self.kt_class_ref_at(outer, level + 1);
                self.out.w(".");
                self.kt_ident(&simple);
            }
            _ => {
                let pkg = name.package.into_owned();
                self.kt_top_level(&pkg, &simple);
            }
        }
    }

    /// Writes a builtin Kotlin type by its simple name, or qualified when the unit or its
    /// package declares a type of that name (`kotlin.String`).
    pub(in crate::print) fn kt_builtin(&mut self, qualified: &str) {
        let simple = qualified.rsplit('.').next().unwrap_or(qualified);
        // `Map.Entry`, `MutableMap.MutableEntry`: the first segment after the package decides.
        let first = qualified
            .strip_prefix("kotlin.collections.")
            .or_else(|| qualified.strip_prefix("kotlin."))
            .unwrap_or(simple);
        let head = first.split('.').next().unwrap_or(first);
        if self.unit_names.contains(head)
            || self.type_params.contains(head)
            || self.env.package_has(&self.pkg, head)
        {
            self.out.w(qualified);
        } else {
            self.out.w(first);
        }
    }

    /// Writes source type `t` as a Kotlin type, `?` added to a reference type when `null`
    /// is [`KtNull::Nullable`]. Types nest on [`crate::MAX_TYPE_DEPTH`] as in Java.
    pub(in crate::print) fn kt_ty(&mut self, t: &JType, null: KtNull) {
        if self.ty_depth >= crate::MAX_TYPE_DEPTH {
            self.mark_too_deep(None);
            self.out
                .w("/* dex-rs: type nesting too deep */ `dexrs$tooDeep`");
            return;
        }
        self.ty_depth += 1;
        let q = null == KtNull::Nullable;
        match t {
            JType::Prim(p) => self.out.w(kotlin_prim(*p)),
            JType::Class { ty, args, outer } => {
                let fun = function_arity(self.kt_desc(*ty)).filter(|n| args.len() == n + 1);
                if let Some(n) = fun {
                    if q {
                        self.out.w("(");
                    }
                    self.kt_fun_type_jargs(args, n);
                    if q {
                        self.out.w(")?");
                    }
                } else {
                    self.kt_class_type(*ty, args, outer.as_deref(), true);
                    if q {
                        self.out.w("?");
                    }
                }
            }
            JType::Array(elem) => {
                match &**elem {
                    JType::Prim(p) => self.out.w(prim_array(*p)),
                    e => {
                        self.kt_builtin("kotlin.Array");
                        self.out.w("<");
                        self.kt_ty(e, KtNull::Nullable);
                        self.out.w(">");
                    }
                }
                if q {
                    self.out.w("?");
                }
            }
            JType::TypeVar { name, .. } => {
                self.kt_ident(name);
                if q {
                    self.out.w("?");
                }
            }
            JType::Wildcard(a) => match &**a {
                JTypeArg::Extends(b) | JTypeArg::Type(b) => self.kt_ty(b, null),
                JTypeArg::Super(_) | JTypeArg::Any => {
                    self.kt_builtin("kotlin.Any");
                    self.out.w("?");
                }
            },
            JType::Null => self.out.w("Nothing?"),
            JType::Intersection(parts) => {
                if let Some(p) = parts.first() {
                    self.kt_ty(p, null);
                } else {
                    self.kt_builtin("kotlin.Any");
                    if q {
                        self.out.w("?");
                    }
                }
            }
        }
        self.ty_depth = self.ty_depth.saturating_sub(1);
    }

    /// Writes class type `ty` with type arguments `args` (Java's), its enclosing type
    /// `outer` when parameterized: a mapped type under its Kotlin name, mutable when
    /// `mutable`; a raw generic type with star projections.
    fn kt_class_type(
        &mut self,
        ty: TypeId,
        args: &[JTypeArg],
        outer: Option<&JType>,
        mutable: bool,
    ) {
        if let Some(m) = self.kt_mapped(ty) {
            let name = if mutable {
                m.mutable.unwrap_or(m.kotlin)
            } else {
                m.kotlin
            };
            self.kt_builtin(name);
        } else if let Some(o) = outer {
            self.kt_ty(o, KtNull::NotNull);
            self.out.w(".");
            let simple = self.simple_name(ty);
            self.kt_ident(&simple);
        } else {
            self.kt_class_ref(ty);
        }
        if args.is_empty() {
            self.kt_star_args(ty);
        } else {
            self.out.w("<");
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    self.out.w(", ");
                }
                self.kt_type_arg(a);
            }
            self.out.w(">");
        }
    }

    /// Writes `<*, ..>` for a raw use of generic class `ty` (nothing when it is not generic
    /// or its count is unknown).
    pub(in crate::print) fn kt_star_args(&mut self, ty: TypeId) {
        let n = self.kt_type_param_count(ty).unwrap_or(0);
        if n == 0 {
            return;
        }
        self.out.w("<");
        for i in 0..n {
            if i > 0 {
                self.out.w(", ");
            }
            self.out.w("*");
        }
        self.out.w(">");
    }

    /// Writes `<Any?, ..>` for a raw creation of generic class `ty`.
    pub(in crate::print) fn kt_any_args(&mut self, ty: TypeId) {
        let n = self.kt_type_param_count(ty).unwrap_or(0);
        if n == 0 {
            return;
        }
        self.out.w("<");
        for i in 0..n {
            if i > 0 {
                self.out.w(", ");
            }
            self.kt_builtin("kotlin.Any");
            self.out.w("?");
        }
        self.out.w(">");
    }

    fn kt_type_arg(&mut self, a: &JTypeArg) {
        match a {
            JTypeArg::Type(t) => self.kt_ty(t, KtNull::NotNull),
            JTypeArg::Any => self.out.w("*"),
            JTypeArg::Extends(t) => {
                self.out.w("out ");
                self.kt_ty(t, KtNull::NotNull);
            }
            JTypeArg::Super(t) => {
                self.out.w("in ");
                self.kt_ty(t, KtNull::NotNull);
            }
        }
    }

    /// `(P1, ..) -> R` from the `n + 1` type arguments of a `FunctionN`.
    fn kt_fun_type_jargs(&mut self, args: &[JTypeArg], n: usize) {
        self.out.w("(");
        for (i, a) in args.iter().take(n).enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            self.kt_ty(bound_of(a), KtNull::NotNull);
        }
        self.out.w(") -> ");
        match args.get(n) {
            Some(r) => self.kt_ty(bound_of(r), KtNull::NotNull),
            None => self.out.w("Unit"),
        }
    }

    /// Writes Kotlin type `k` (`docs/KOTLIN.md` §5.3): its function type when it has one,
    /// else its source type with its mutability and type-argument facts, `?` when nullable
    /// or platform.
    pub(in crate::print) fn kt_ktype(&mut self, k: &KType) {
        let q = k.nullable || k.flexible;
        // Delegate plain non-function, non-special KTypes straight to `kt_ty` so `ty_depth`
        // is charged once per level, matching `KType::fits_depth`.
        if k.fun_type.is_none() {
            let special = match &k.ty {
                JType::Class { ty, .. } => !k.args.is_empty() || self.kt_mapped(*ty).is_some(),
                JType::Array(elem) => !k.args.is_empty() && !matches!(**elem, JType::Prim(_)),
                JType::Prim(_) => q,
                _ => false,
            };
            if !special {
                self.kt_ty(&k.ty, if q { KtNull::Nullable } else { KtNull::NotNull });
                return;
            }
        }
        if self.ty_depth >= crate::MAX_TYPE_DEPTH {
            self.mark_too_deep(None);
            self.out
                .w("/* dex-rs: type nesting too deep */ `dexrs$tooDeep`");
            return;
        }
        self.ty_depth += 1;
        if let Some(f) = &k.fun_type {
            if q {
                self.out.w("(");
            }
            self.kt_fun_type(f);
            if q {
                self.out.w(")?");
            }
        } else {
            match &k.ty {
                JType::Class { ty, args, outer }
                    if !k.args.is_empty() || self.kt_mapped(*ty).is_some() =>
                {
                    if k.args.is_empty() {
                        self.kt_class_type(*ty, args, outer.as_deref(), k.mutable);
                    } else {
                        if let Some(m) = self.kt_mapped(*ty) {
                            let name = if k.mutable {
                                m.mutable.unwrap_or(m.kotlin)
                            } else {
                                m.kotlin
                            };
                            self.kt_builtin(name);
                        } else if let Some(o) = outer {
                            self.kt_ty(o, KtNull::NotNull);
                            self.out.w(".");
                            let simple = self.simple_name(*ty);
                            self.kt_ident(&simple);
                        } else {
                            self.kt_class_ref(*ty);
                        }
                        self.out.w("<");
                        for (i, a) in k.args.iter().enumerate() {
                            if i > 0 {
                                self.out.w(", ");
                            }
                            match a {
                                KTypeArg::Star => self.out.w("*"),
                                KTypeArg::In(t) => {
                                    self.out.w("in ");
                                    self.kt_ktype(t);
                                }
                                KTypeArg::Out(t) => {
                                    self.out.w("out ");
                                    self.kt_ktype(t);
                                }
                                KTypeArg::Type(t) => self.kt_ktype(t),
                            }
                        }
                        self.out.w(">");
                    }
                    if q {
                        self.out.w("?");
                    }
                }
                JType::Array(elem) if !k.args.is_empty() && !matches!(**elem, JType::Prim(_)) => {
                    self.kt_builtin("kotlin.Array");
                    self.out.w("<");
                    match k.args.first() {
                        Some(KTypeArg::Type(t)) => self.kt_ktype(t),
                        Some(KTypeArg::Out(t)) => {
                            self.out.w("out ");
                            self.kt_ktype(t);
                        }
                        Some(KTypeArg::In(t)) => {
                            self.out.w("in ");
                            self.kt_ktype(t);
                        }
                        Some(KTypeArg::Star) | None => self.out.w("*"),
                    }
                    self.out.w(">");
                    if q {
                        self.out.w("?");
                    }
                }
                JType::Prim(p) if q => {
                    self.out.w(kotlin_prim(*p));
                    self.out.w("?");
                }
                t => self.kt_ty(t, if q { KtNull::Nullable } else { KtNull::NotNull }),
            }
        }
        self.ty_depth = self.ty_depth.saturating_sub(1);
    }

    /// `suspend R.(A) -> B`, `@Composable () -> Unit`.
    fn kt_fun_type(&mut self, f: &KFunType) {
        if f.composable {
            self.out.w("@");
            self.kt_compose_runtime("Composable");
            self.out.w(" ");
        }
        if f.suspend {
            self.out.w("suspend ");
        }
        if let Some(r) = &f.receiver {
            let paren = r.fun_type.is_some() && !(r.nullable || r.flexible);
            if paren {
                self.out.w("(");
            }
            self.kt_ktype(r);
            if paren {
                self.out.w(")");
            }
            self.out.w(".");
        }
        self.out.w("(");
        for (i, p) in f.params.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            self.kt_ktype(p);
        }
        self.out.w(") -> ");
        if f.ret.ty.is_void() && f.ret.fun_type.is_none() {
            self.out.w("Unit");
        } else {
            self.kt_ktype(&f.ret);
        }
    }

    /// Writes a name of the Compose runtime (`androidx.compose.runtime.<simple>`), imported
    /// like any top-level type.
    pub(in crate::print) fn kt_compose_runtime(&mut self, simple: &str) {
        self.kt_top_level("androidx.compose.runtime", simple);
    }
}

/// The type a type argument stands for in a function type.
fn bound_of(a: &JTypeArg) -> &JType {
    match a {
        JTypeArg::Type(t) | JTypeArg::Extends(t) | JTypeArg::Super(t) => t,
        JTypeArg::Any => &JType::Null,
    }
}

/// The arity of `kotlin.jvm.functions.FunctionN`, from its descriptor.
pub(in crate::print) fn function_arity(desc: &str) -> Option<usize> {
    let n = desc
        .strip_prefix("Lkotlin/jvm/functions/Function")?
        .strip_suffix(';')?;
    let n: usize = n.parse().ok()?;
    (n <= 22).then_some(n)
}

/// Whether `simple` is a builtin type name the printer may write bare (`Any`, `String`,
/// `List`, ...): no imported type may take it.
pub(in crate::print) fn is_builtin_simple(simple: &str) -> bool {
    MAPPED.iter().any(|m| {
        let first = |q: &str| {
            q.strip_prefix("kotlin.collections.")
                .or_else(|| q.strip_prefix("kotlin."))
                .and_then(|x| x.split('.').next())
                .is_some_and(|x| x == simple)
        };
        first(m.kotlin) || m.mutable.is_some_and(first)
    }) || matches!(
        simple,
        "Unit"
            | "Nothing"
            | "Array"
            | "IntArray"
            | "LongArray"
            | "ShortArray"
            | "ByteArray"
            | "CharArray"
            | "BooleanArray"
            | "FloatArray"
            | "DoubleArray"
    )
}

/// The Kotlin name of a primitive (`void` is `Unit`).
pub(in crate::print) const fn kotlin_prim(p: Prim) -> &'static str {
    match p {
        Prim::Void => "Unit",
        Prim::Boolean => "Boolean",
        Prim::Byte => "Byte",
        Prim::Short => "Short",
        Prim::Char => "Char",
        Prim::Int => "Int",
        Prim::Long => "Long",
        Prim::Float => "Float",
        Prim::Double => "Double",
    }
}

/// The Kotlin primitive array type of element `p` (`IntArray`).
pub(in crate::print) const fn prim_array(p: Prim) -> &'static str {
    match p {
        Prim::Void | Prim::Int => "IntArray",
        Prim::Boolean => "BooleanArray",
        Prim::Byte => "ByteArray",
        Prim::Short => "ShortArray",
        Prim::Char => "CharArray",
        Prim::Long => "LongArray",
        Prim::Float => "FloatArray",
        Prim::Double => "DoubleArray",
    }
}

/// The name of the function creating a primitive array from its elements (`intArrayOf`).
pub(in crate::print) const fn prim_array_of(p: Prim) -> &'static str {
    match p {
        Prim::Void | Prim::Int => "intArrayOf",
        Prim::Boolean => "booleanArrayOf",
        Prim::Byte => "byteArrayOf",
        Prim::Short => "shortArrayOf",
        Prim::Char => "charArrayOf",
        Prim::Long => "longArrayOf",
        Prim::Float => "floatArrayOf",
        Prim::Double => "doubleArrayOf",
    }
}
