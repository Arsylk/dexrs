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
use crate::nav::{NavKind, NavTarget};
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
                let imp = if pkg.is_empty() {
                    ident
                } else {
                    format!("{}.{ident}", super::names::escape_path(pkg))
                };
                if self.nav_enabled {
                    if let Some(&target) =
                        self.top_targets.get(&(pkg.to_owned(), simple.to_owned()))
                    {
                        self.ktp.import_targets.push((imp.clone(), target));
                    }
                }
                self.imports.push(imp);
            }
        }
        self.imports.sort();
        if self.nav_enabled {
            self.ktp.import_targets.sort_by(|a, b| a.0.cmp(&b.0));
        }
    }

    /// Writes the top-level type `pkg.simple` by its simple name or qualified.
    pub(in crate::print) fn kt_top_level(&mut self, pkg: &str, simple: &str) {
        self.kt_top_level_nav(pkg, simple, None);
    }

    /// Like [`kt_top_level`](Self::kt_top_level), recording a navigation span (and import
    /// target during dry run) when `nav` is `Some((kind, use_target, import_target))`.
    pub(in crate::print) fn kt_top_level_nav(
        &mut self,
        pkg: &str,
        simple: &str,
        nav: Option<(NavKind, NavTarget, NavTarget)>,
    ) {
        if !self.emit() {
            self.referenced.insert((pkg.to_owned(), simple.to_owned()));
            if self.nav_enabled {
                if let Some((_, _, import_target)) = nav {
                    self.top_targets
                        .entry((pkg.to_owned(), simple.to_owned()))
                        .or_insert(import_target);
                }
            }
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
            match nav {
                Some((kind, target, _)) => self.kt_ident_nav(simple, kind, target),
                None => self.kt_ident(simple),
            }
            return;
        }
        if pkg.is_empty() {
            // A root-package declaration referenced from a named package cannot be qualified
            // in Kotlin; if it could not be imported, record it as obscured.
            self.obscured_names.insert(simple.to_owned());
            match nav {
                Some((kind, target, _)) => self.kt_ident_nav(simple, kind, target),
                None => self.kt_ident(simple),
            }
            return;
        }
        self.ktp.qualified.insert(simple.to_owned());
        let path = super::names::escape_path(pkg);
        self.out.w(&path);
        self.out.w(".");
        match nav {
            Some((kind, target, _)) => self.kt_ident_nav(simple, kind, target),
            None => self.kt_ident(simple),
        }
    }

    /// Records a top-level Kotlin declaration `pkg.simple` (e.g. an extension function or
    /// property called with a receiver) so the import pass emits `import pkg.simple` when needed.
    pub(in crate::print) fn kt_record_top_level_import(
        &mut self,
        pkg: &str,
        simple: &str,
        nav_target: NavTarget,
    ) {
        if !self.emit() && !pkg.is_empty() && pkg != self.pkg {
            self.referenced.insert((pkg.to_owned(), simple.to_owned()));
            if self.nav_enabled {
                self.top_targets
                    .entry((pkg.to_owned(), simple.to_owned()))
                    .or_insert(nav_target);
            }
            self.heads.insert(simple.into());
            if let Some(root) = pkg.split('.').next().filter(|r| !r.is_empty()) {
                self.heads.insert(root.into());
            }
        }
    }

    /// Writes the name of class `ty` (no type arguments): a local or anonymous class by
    /// its simple name, a member class as `Outer.Inner`, a top-level class as the imports
    /// decided. A JDK type Kotlin maps prints by its Java name, qualified
    /// (`java.lang.Integer`): only its statics and its class literal name it so.
    pub(in crate::print) fn kt_class_ref(&mut self, ty: TypeId) {
        self.kt_class_ref_at(ty, 0, NavKind::Type, NavTarget::Type(ty));
    }

    /// Like [`kt_class_ref`](Self::kt_class_ref), tagging the final class identifier with
    /// `(kind, target)`.
    pub(in crate::print) fn kt_class_ref_target(
        &mut self,
        ty: TypeId,
        kind: NavKind,
        target: NavTarget,
    ) {
        self.kt_class_ref_at(ty, 0, kind, target);
    }

    fn kt_class_ref_at(&mut self, ty: TypeId, level: usize, kind: NavKind, target: NavTarget) {
        if self.kt_is_mapped(ty) {
            let d = self.kt_desc(ty).to_owned();
            let name = d
                .strip_prefix('L')
                .and_then(|x| x.strip_suffix(';'))
                .unwrap_or("java/lang/Object")
                .replace(['/', '$'], ".");
            let escaped = super::names::escape_path(&name);
            if self.out.nav_enabled() {
                if let Some((prefix, last)) = escaped.rsplit_once('.') {
                    self.out.w(prefix);
                    self.out.w(".");
                    self.out.w_nav(last, kind, target);
                } else {
                    self.out.w_nav(&escaped, kind, target);
                }
            } else {
                self.out.w(&escaped);
            }
            return;
        }
        let name = self.aliases.class_name(self.symbols, ty);
        let simple = name.simple.clone().into_owned();
        match (name.nesting, name.outer) {
            (ClassNesting::Local | ClassNesting::Anonymous, _) => {
                self.heads.insert(simple.as_str().into());
                self.kt_ident_nav(&simple, kind, target);
            }
            (ClassNesting::Member, Some(outer)) if level < MAX_NESTING => {
                if self.env.is_kotlin_facade(outer) {
                    let pkg = name.package.into_owned();
                    self.kt_top_level_nav(&pkg, &simple, Some((kind, target, NavTarget::Type(ty))));
                } else {
                    self.kt_class_ref_at(outer, level + 1, NavKind::Type, NavTarget::Type(outer));
                    self.out.w(".");
                    self.kt_ident_nav(&simple, kind, target);
                }
            }
            _ => {
                let pkg = name.package.into_owned();
                if simple.contains('$')
                    && (self.env.is_kotlin_external_nested(ty)
                        || (pkg == "kotlin.jvm.internal" && simple.starts_with("Ref$")))
                {
                    let mut segs = simple.split('$');
                    if let Some(first) = segs.next() {
                        self.kt_top_level_nav(&pkg, first, None);
                        let rest: Vec<&str> = segs.collect();
                        for (i, seg) in rest.iter().enumerate() {
                            self.out.w(".");
                            if i + 1 == rest.len() {
                                self.kt_ident_nav(seg, kind, target);
                            } else {
                                self.kt_ident(seg);
                            }
                        }
                        return;
                    }
                }
                self.kt_top_level_nav(&pkg, &simple, Some((kind, target, NavTarget::Type(ty))));
            }
        }
    }

    /// Writes a builtin Kotlin type by its simple name, or qualified when the unit or its
    /// package declares a type of that name (`kotlin.String`).
    pub(in crate::print) fn kt_builtin(&mut self, qualified: &str) {
        self.kt_builtin_nav(qualified, None);
    }

    /// Like [`kt_builtin`](Self::kt_builtin), tagging the final identifier segment with
    /// `(kind, target)` when `nav` is `Some`.
    pub(in crate::print) fn kt_builtin_nav(
        &mut self,
        qualified: &str,
        nav: Option<(NavKind, NavTarget)>,
    ) {
        let simple = qualified.rsplit('.').next().unwrap_or(qualified);
        // `Map.Entry`, `MutableMap.MutableEntry`: the first segment after the package decides.
        let first = qualified
            .strip_prefix("kotlin.collections.")
            .or_else(|| qualified.strip_prefix("kotlin."))
            .unwrap_or(simple);
        let head = first.split('.').next().unwrap_or(first);
        let written = if self.unit_names.contains(head)
            || self.type_params.contains(head)
            || self.env.package_has(&self.pkg, head)
        {
            qualified
        } else {
            first
        };
        if let Some((kind, target)) = nav.filter(|_| self.out.nav_enabled()) {
            if let Some((prefix, last)) = written.rsplit_once('.') {
                self.out.w(prefix);
                self.out.w(".");
                self.out.w_nav(last, kind, target);
            } else {
                self.out.w_nav(written, kind, target);
            }
        } else {
            self.out.w(written);
        }
    }

    /// Writes source type `t` as a Kotlin type, `?` added to a reference type when `null`
    /// is [`KtNull::Nullable`]. Types nest on [`crate::MAX_TYPE_DEPTH`] as in Java.
    pub(in crate::print) fn kt_ty(&mut self, t: &JType, null: KtNull) {
        self.kt_ty_nav(t, null, NavKind::Type);
    }

    /// Like [`kt_ty`](Self::kt_ty), tagging its primary class identifier with `kind`.
    pub(in crate::print) fn kt_ty_nav(&mut self, t: &JType, null: KtNull, kind: NavKind) {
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
                    // A cast or type test against a mapped collection prints the read-only
                    // form: `as List<*>` / `is List<*>` compile to a plain `checkcast` /
                    // `instanceof`, while `as MutableList` / `is MutableList` go through
                    // `TypeIntrinsics.asMutableList` / `isMutableList`, which reject Kotlin
                    // read-only collections (`emptyList()`) that the original accepts.
                    let mutable = !matches!(kind, NavKind::Cast | NavKind::InstanceOf);
                    self.kt_class_type_nav(
                        *ty,
                        args,
                        outer.as_deref(),
                        mutable,
                        kind,
                        NavTarget::Type(*ty),
                    );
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
                        self.kt_ty_nav(e, KtNull::Nullable, NavKind::TypeArg);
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
                JTypeArg::Extends(b) | JTypeArg::Type(b) => self.kt_ty_nav(b, null, kind),
                JTypeArg::Super(_) | JTypeArg::Any => {
                    self.kt_builtin("kotlin.Any");
                    self.out.w("?");
                }
            },
            JType::Null => self.out.w("Nothing?"),
            JType::Intersection(parts) => {
                if let Some(p) = parts.first() {
                    self.kt_ty_nav(p, null, kind);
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
    pub(in crate::print) fn kt_class_type_nav(
        &mut self,
        ty: TypeId,
        args: &[JTypeArg],
        outer: Option<&JType>,
        mutable: bool,
        kind: NavKind,
        target: NavTarget,
    ) {
        if let Some(m) = self.kt_mapped(ty) {
            let name = if mutable {
                m.mutable.unwrap_or(m.kotlin)
            } else {
                m.kotlin
            };
            self.kt_builtin_nav(name, Some((kind, target)));
        } else if let Some(o) = outer {
            self.kt_ty_nav(o, KtNull::NotNull, NavKind::Type);
            self.out.w(".");
            let simple = self.simple_name(ty);
            self.kt_ident_nav(&simple, kind, target);
        } else {
            self.kt_class_ref_target(ty, kind, target);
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
            JTypeArg::Type(t) => self.kt_ty_nav(t, KtNull::NotNull, NavKind::TypeArg),
            JTypeArg::Any => self.out.w("*"),
            JTypeArg::Extends(t) => {
                self.out.w("out ");
                self.kt_ty_nav(t, KtNull::NotNull, NavKind::TypeArg);
            }
            JTypeArg::Super(t) => {
                self.out.w("in ");
                self.kt_ty_nav(t, KtNull::NotNull, NavKind::TypeArg);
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
            self.kt_ty_nav(bound_of(a), KtNull::NotNull, NavKind::TypeArg);
        }
        self.out.w(") -> ");
        match args.get(n) {
            Some(r) => self.kt_ty_nav(bound_of(r), KtNull::NotNull, NavKind::TypeArg),
            None => self.out.w("Unit"),
        }
    }

    /// Writes a supertype `t` in a class/object header: Kotlin forbids projections (`*`, `in`,
    /// `out`) on immediate type arguments of a supertype, so wildcards print as `Any?` and
    /// immediate variance keywords are stripped; raw generic supertypes print `<Any?, ..>`.
    pub(in crate::print) fn kt_supertype_ty(&mut self, t: &JType) {
        if let JType::Class { ty, args, outer } = t {
            let target = NavTarget::Type(*ty);
            if let Some(m) = self.kt_mapped(*ty) {
                self.kt_builtin_nav(m.kotlin, Some((NavKind::Type, target)));
            } else if let Some(o) = outer {
                self.kt_ty_nav(o, KtNull::NotNull, NavKind::Type);
                self.out.w(".");
                let simple = self.simple_name(*ty);
                self.kt_ident_nav(&simple, NavKind::Type, target);
            } else {
                self.kt_class_ref_target(*ty, NavKind::Type, target);
            }
            if args.is_empty() {
                self.kt_any_args(*ty);
            } else {
                self.out.w("<");
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        self.out.w(", ");
                    }
                    match a {
                        JTypeArg::Type(inner)
                        | JTypeArg::Extends(inner)
                        | JTypeArg::Super(inner) => {
                            self.kt_ty_nav(inner, KtNull::NotNull, NavKind::TypeArg);
                        }
                        JTypeArg::Any => {
                            self.kt_builtin("kotlin.Any");
                            self.out.w("?");
                        }
                    }
                }
                self.out.w(">");
            }
        } else {
            self.kt_ty(t, KtNull::NotNull);
        }
    }

    /// Writes Kotlin supertype `k` in a class/object header: strips immediate projections
    /// (`*` -> `Any?`, `in T`/`out T` -> `T`, raw generic -> `<Any?, ..>`) and trailing `?`.
    pub(in crate::print) fn kt_supertype_ktype(&mut self, k: &KType) {
        if let Some(f) = &k.fun_type {
            self.kt_fun_type(f);
            return;
        }
        if let JType::Class { ty, args, outer } = &k.ty {
            let target = NavTarget::Type(*ty);
            if let Some(m) = self.kt_mapped(*ty) {
                let name = if k.mutable {
                    m.mutable.unwrap_or(m.kotlin)
                } else {
                    m.kotlin
                };
                self.kt_builtin_nav(name, Some((NavKind::Type, target)));
            } else if let Some(o) = outer {
                self.kt_ty_nav(o, KtNull::NotNull, NavKind::Type);
                self.out.w(".");
                let simple = self.simple_name(*ty);
                self.kt_ident_nav(&simple, NavKind::Type, target);
            } else {
                self.kt_class_ref_target(*ty, NavKind::Type, target);
            }
            if !k.args.is_empty() {
                self.out.w("<");
                for (i, a) in k.args.iter().enumerate() {
                    if i > 0 {
                        self.out.w(", ");
                    }
                    match a {
                        KTypeArg::Star => {
                            self.kt_builtin("kotlin.Any");
                            self.out.w("?");
                        }
                        KTypeArg::In(t) | KTypeArg::Out(t) | KTypeArg::Type(t) => {
                            self.kt_ktype_nav(t, NavKind::TypeArg);
                        }
                    }
                }
                self.out.w(">");
            } else if !args.is_empty() {
                self.out.w("<");
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        self.out.w(", ");
                    }
                    match a {
                        JTypeArg::Type(inner)
                        | JTypeArg::Extends(inner)
                        | JTypeArg::Super(inner) => {
                            self.kt_ty_nav(inner, KtNull::NotNull, NavKind::TypeArg);
                        }
                        JTypeArg::Any => {
                            self.kt_builtin("kotlin.Any");
                            self.out.w("?");
                        }
                    }
                }
                self.out.w(">");
            } else {
                self.kt_any_args(*ty);
            }
        } else {
            self.kt_ktype(k);
        }
    }

    /// Writes Kotlin type `k` (`docs/KOTLIN.md` §5.3): its function type when it has one,
    /// else its source type with its mutability and type-argument facts, `?` when nullable
    /// or platform.
    pub(in crate::print) fn kt_ktype(&mut self, k: &KType) {
        self.kt_ktype_nav(k, NavKind::Type);
    }

    /// Like [`kt_ktype`](Self::kt_ktype), tagging its primary class identifier with `kind`.
    pub(in crate::print) fn kt_ktype_nav(&mut self, k: &KType, kind: NavKind) {
        let q = k.nullable || k.flexible;
        // Delegate plain non-function, non-special KTypes straight to `kt_ty_nav` so `ty_depth`
        // is charged once per level, matching `KType::fits_depth`.
        if k.fun_type.is_none() {
            let special = match &k.ty {
                JType::Class { ty, .. } => !k.args.is_empty() || self.kt_mapped(*ty).is_some(),
                JType::Array(elem) => !k.args.is_empty() && !matches!(**elem, JType::Prim(_)),
                JType::Prim(_) => q,
                _ => false,
            };
            if !special {
                self.kt_ty_nav(
                    &k.ty,
                    if q { KtNull::Nullable } else { KtNull::NotNull },
                    kind,
                );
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
                        self.kt_class_type_nav(
                            *ty,
                            args,
                            outer.as_deref(),
                            k.mutable,
                            kind,
                            NavTarget::Type(*ty),
                        );
                    } else {
                        if let Some(m) = self.kt_mapped(*ty) {
                            let name = if k.mutable {
                                m.mutable.unwrap_or(m.kotlin)
                            } else {
                                m.kotlin
                            };
                            self.kt_builtin_nav(name, Some((kind, NavTarget::Type(*ty))));
                        } else if let Some(o) = outer {
                            self.kt_ty_nav(o, KtNull::NotNull, NavKind::Type);
                            self.out.w(".");
                            let simple = self.simple_name(*ty);
                            self.kt_ident_nav(&simple, kind, NavTarget::Type(*ty));
                        } else {
                            self.kt_class_ref_target(*ty, kind, NavTarget::Type(*ty));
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
                                    self.kt_ktype_nav(t, NavKind::TypeArg);
                                }
                                KTypeArg::Out(t) => {
                                    self.out.w("out ");
                                    self.kt_ktype_nav(t, NavKind::TypeArg);
                                }
                                KTypeArg::Type(t) => self.kt_ktype_nav(t, NavKind::TypeArg),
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
                        Some(KTypeArg::Type(t)) => self.kt_ktype_nav(t, NavKind::TypeArg),
                        Some(KTypeArg::Out(t)) => {
                            self.out.w("out ");
                            self.kt_ktype_nav(t, NavKind::TypeArg);
                        }
                        Some(KTypeArg::In(t)) => {
                            self.out.w("in ");
                            self.kt_ktype_nav(t, NavKind::TypeArg);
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
                t => self.kt_ty_nav(t, if q { KtNull::Nullable } else { KtNull::NotNull }, kind),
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
