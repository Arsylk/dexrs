//! Type names: classes through the alias table, nesting, imports, and the obscured root
//! packages of `docs/DECOMPILE.md` §7 (JLS §6.4.2): a qualified name is printed only where
//! its first segment names no type or variable in scope, and a type that cannot be named
//! so is imported.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_model::TypeId;

use super::{Frame, Printer};
use crate::alias::ClassNesting;
use crate::ty::{JType, JTypeArg};

/// How a type prints.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TyMode {
    /// A declaration: type arguments, intersections as their first component.
    Decl,
    /// A cast or a bound: type arguments and `A & B`.
    Cast,
    /// After `new`, in `instanceof`, a class literal, an array creation: raw.
    Raw,
    /// The qualifier of a static member or a method reference: raw, and a simple name a
    /// variable could obscure prints qualified.
    Expr,
}

/// The longest nesting chain followed when printing `Outer.Inner`.
const MAX_NESTING: usize = 32;

impl Printer<'_> {
    /// Decides which referenced top-level types print by simple name and which need an
    /// import.
    ///
    /// First by name alone: per simple name at most one type, the unit's own top-level
    /// class, else a type of the unit's package, else (unless the package has a type of
    /// that name) `java.lang`'s, else the first imported; none when a type declared in the
    /// unit, a member type or a type parameter has the name. Then the obscured packages of
    /// `docs/DECOMPILE.md` §7 (JLS §6.4.2): a type whose package's first segment is the
    /// simple name of a type in the unit's scope (anywhere in the unit), or of a field
    /// where `field_obscured` says an expression names it, cannot print qualified, so it
    /// takes its simple name when it is free, or when the type holding it prints qualified
    /// through a free first segment instead; the names it brings into scope may obscure
    /// further packages, so this repeats until nothing changes. What cannot be helped
    /// prints as before and is listed in [`crate::JavaOutput::obscured`]. A unit printed
    /// with every type qualified (`qualify_all`) takes only this second step: a qualified
    /// name that cannot mean its type is not printed there either.
    pub(super) fn decide_imports(
        &mut self,
        referenced: &BTreeSet<(String, String)>,
        field_obscured: &BTreeSet<(String, String)>,
    ) {
        let top = self.classes.get(&self.unit.top).map(|c| {
            self.aliases
                .class_name(self.symbols, c.ty)
                .simple
                .into_owned()
        });
        let mut by_simple: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (pkg, simple) in referenced {
            by_simple.entry(simple).or_default().push(pkg);
        }
        // The package each simple name prints for, and the names no other type may take.
        let mut chosen: BTreeMap<String, String> = BTreeMap::new();
        let mut locked: BTreeSet<String> = BTreeSet::new();
        for (simple, pkgs) in &by_simple {
            let simple = *simple;
            let shadowed = self.member_types.contains(simple) || self.type_params.contains(simple);
            let own = top.as_deref() == Some(simple);
            if own {
                // The unit's own top-level class keeps its name unless something inside it
                // hides it; every other type of that name prints qualified (JLS §7.5.1
                // forbids importing it).
                if !shadowed && pkgs.contains(&self.pkg.as_str()) && !self.qualify_all {
                    chosen.insert(simple.to_owned(), self.pkg.clone());
                }
                locked.insert(simple.to_owned());
                continue;
            }
            if shadowed || self.unit_names.contains(simple) {
                locked.insert(simple.to_owned());
                continue;
            }
            if self.qualify_all {
                continue;
            }
            let pick = if pkgs.contains(&self.pkg.as_str()) {
                Some(self.pkg.as_str())
            } else if self.env.package_has(&self.pkg, simple) {
                None
            } else if pkgs.contains(&"java.lang") {
                Some("java.lang")
            } else {
                pkgs.first().copied()
            };
            if let Some(pkg) = pick {
                chosen.insert(simple.to_owned(), pkg.to_owned());
            }
        }
        self.obscured_imports(referenced, field_obscured, chosen, &locked);
        for (pkg, simple) in &self.simple_types {
            // `java.lang` is imported on demand, unless a type of the unit's package has the
            // name, which only a single-type import shadows (JLS §6.4.1).
            let implicit = pkg == &self.pkg
                || pkg.is_empty()
                || (pkg == "java.lang" && !self.env.package_has(&self.pkg, simple));
            if !implicit {
                self.imports.push(format!("{pkg}.{simple}"));
            }
        }
        self.imports.sort();
    }

    /// The obscured-package step of [`Printer::decide_imports`] over the decisions by name
    /// (`chosen`, simple name to package; `locked`, names no other type may take); fills
    /// `simple_types` and `simple_names`.
    fn obscured_imports(
        &mut self,
        referenced: &BTreeSet<(String, String)>,
        field_obscured: &BTreeSet<(String, String)>,
        mut chosen: BTreeMap<String, String>,
        locked: &BTreeSet<String>,
    ) {
        self.simple_names = chosen.keys().map(|s| s.as_str().into()).collect();
        let must = |p: &Self, ty: &(String, String)| {
            root_of(&ty.0).is_some_and(|r| p.type_named(r)) || field_obscured.contains(ty)
        };
        // Each round either gives a free name to a type that needs it or moves a name from a
        // type that does not need it to one that does, which never moves back: the rounds
        // are bounded by twice the number of names.
        let rounds = referenced.len().saturating_mul(2).saturating_add(1);
        for _ in 0..rounds {
            let mut changed = false;
            for ty in referenced {
                let (pkg, simple) = ty;
                if pkg.is_empty()
                    || chosen.get(simple) == Some(pkg)
                    || locked.contains(simple)
                    || !must(self, ty)
                {
                    continue;
                }
                let take = match chosen.get(simple) {
                    // A type of the unit's package or of `java.lang` with this name that the
                    // unit does not name is shadowed by the import (JLS §6.4.1), harmlessly.
                    None => true,
                    // The type holding the name prints qualified instead, when its own first
                    // segment is free and it does not need the name itself.
                    Some(other) => {
                        root_of(other).is_some_and(|r| !self.type_named(r))
                            && !must(self, &(other.clone(), simple.clone()))
                    }
                };
                if take {
                    chosen.insert(simple.clone(), pkg.clone());
                    self.simple_names.insert(simple.as_str().into());
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        self.simple_types = chosen.into_iter().map(|(s, p)| (p, s)).collect();
    }

    /// Whether a type named `name` is in scope somewhere in the unit, so that a qualified
    /// name starting with `name` means that type, not a package (JLS §6.4.2, §6.5.4.1): a
    /// class declared in the unit, a member type of one of its classes or their supertypes,
    /// a type parameter, a type of the unit's package or of `java.lang`, or a type the unit
    /// prints by its simple name. Over the whole unit, which at worst imports a type that
    /// did not need it.
    fn type_named(&self, name: &str) -> bool {
        self.unit_names.contains(name)
            || self.member_types.contains(name)
            || self.type_params.contains(name)
            || self.simple_names.contains(name)
            || self.env.package_has(&self.pkg, name)
            || self.env.package_has("java.lang", name)
    }

    /// Whether the qualified name of a type of `pkg` would not mean that type where it
    /// prints now: its first segment names a type in the unit's scope or, where an
    /// expression name may stand (`expr_ctx`), a field in scope.
    fn root_obscured(&mut self, pkg: &str, expr_ctx: bool) -> bool {
        root_of(pkg).is_some_and(|r| self.type_named(r) || (expr_ctx && self.obscured(r)))
    }

    /// Writes the package and import declarations.
    pub(super) fn header(&mut self) {
        if !self.pkg.is_empty() {
            self.out.w("package ");
            let pkg = self.pkg.clone();
            self.ident_path(&pkg);
            self.out.w(";");
            self.out.nl();
            self.out.nl();
        }
        if !self.imports.is_empty() {
            let imports = std::mem::take(&mut self.imports);
            for i in &imports {
                self.out.w("import ");
                self.ident_path(i);
                self.out.w(";");
                self.out.nl();
            }
            self.out.nl();
            self.imports = imports;
        }
    }

    /// Writes a dotted name, each segment sanitised.
    fn ident_path(&mut self, path: &str) {
        for (i, seg) in path.split('.').enumerate() {
            if i > 0 {
                self.out.w(".");
            }
            self.ident(seg);
        }
    }

    /// Writes a type. Types nest on their own budget, [`crate::MAX_TYPE_DEPTH`], which
    /// [`crate::verify()`] checks too; past it the printer writes a type name javac cannot
    /// resolve.
    pub(super) fn ty(&mut self, t: &JType, mode: TyMode) {
        if self.ty_depth >= crate::MAX_TYPE_DEPTH {
            self.mark_too_deep(None);
            self.out
                .w("/* dex-rs: type nesting too deep */ dexrs$TooDeep");
            return;
        }
        self.ty_depth += 1;
        match t {
            JType::Prim(p) => self.out.w(prim_keyword(*p)),
            JType::Class { ty, args, outer } => {
                match outer {
                    Some(o) if !matches!(mode, TyMode::Raw | TyMode::Expr) => {
                        self.ty(o, TyMode::Decl);
                        self.out.w(".");
                        let name = self.aliases.class_name(self.symbols, *ty);
                        let simple = name.simple.into_owned();
                        self.ident(&simple);
                    }
                    _ => self.class_ref(*ty, mode == TyMode::Expr),
                }
                if !args.is_empty() && !matches!(mode, TyMode::Raw | TyMode::Expr) {
                    self.type_args(args);
                }
            }
            JType::Array(_) => {
                let inner = if mode == TyMode::Cast {
                    TyMode::Decl
                } else {
                    mode
                };
                // Dimensions print in a loop: an array of 255 dimensions is one level.
                self.ty(t.element(), inner);
                for _ in 0..t.array_dims() {
                    self.out.w("[]");
                }
            }
            JType::TypeVar { name, .. } => self.ident(name),
            JType::Wildcard(a) => self.type_arg(a),
            JType::Null => self.top_level("java.lang", "Object", mode == TyMode::Expr),
            JType::Intersection(parts) => {
                if mode == TyMode::Cast {
                    for (i, p) in parts.iter().enumerate() {
                        if i > 0 {
                            self.out.w(" & ");
                        }
                        self.ty(p, TyMode::Decl);
                    }
                } else if let Some(first) = parts.first() {
                    self.ty(first, mode);
                } else {
                    self.top_level("java.lang", "Object", mode == TyMode::Expr);
                }
            }
        }
        self.ty_depth = self.ty_depth.saturating_sub(1);
    }

    /// Writes `<A, B>`.
    pub(super) fn type_args(&mut self, args: &[JTypeArg]) {
        self.out.w("<");
        for (i, a) in args.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            self.type_arg(a);
        }
        self.out.w(">");
    }

    fn type_arg(&mut self, a: &JTypeArg) {
        match a {
            JTypeArg::Type(t) => self.ty(t, TyMode::Decl),
            JTypeArg::Any => self.out.w("?"),
            JTypeArg::Extends(t) => {
                self.out.w("? extends ");
                self.ty(t, TyMode::Decl);
            }
            JTypeArg::Super(t) => {
                self.out.w("? super ");
                self.ty(t, TyMode::Decl);
            }
        }
    }

    /// Writes the name of class `ty`: a lexically visible member type or a local class by
    /// its simple name, another member type as `Outer.Inner`, a top-level type as decided
    /// for imports.
    pub(super) fn class_ref(&mut self, ty: TypeId, expr_ctx: bool) {
        self.class_ref_at(ty, expr_ctx, 0);
    }

    /// Writes the qualifier of a static member of class `ty`, with its dot: `Cls.` where
    /// that name resolves to the class in an expression, else `((Cls) null).`, the class
    /// named in a cast, where no variable can obscure it (the null is never dereferenced: a
    /// static member's qualifier is evaluated and discarded, JLS §15.11.1, §15.12.4.1).
    pub(super) fn static_qualifier(&mut self, ty: TypeId) {
        if self.expr_name_resolves(ty, 0) {
            self.class_ref(ty, true);
            self.out.w(".");
        } else {
            self.out.w("((");
            self.class_ref(ty, false);
            self.out.w(") null).");
        }
    }

    /// Whether the name [`Printer::class_ref`] writes for `ty` in an expression context
    /// resolves to the class: no variable in scope has its simple name (when it prints
    /// simple), no step `Outer.Inner` of its qualified name names a field of `Outer`, which
    /// javac would take instead of the member type (JLS §6.5.2), and the first segment of a
    /// qualified top-level name names no type or variable in scope (JLS §6.4.2). Also true
    /// where no form reaches the class, a cast included (a type obscures its qualified name
    /// and it cannot print simply), so that the name prints as before and is listed.
    fn expr_name_resolves(&mut self, ty: TypeId, level: usize) -> bool {
        let name = self.aliases.class_name(self.symbols, ty);
        let simple = name.simple.into_owned();
        match (name.nesting, name.outer) {
            (ClassNesting::Local | ClassNesting::Anonymous, _) => !self.obscured(&simple),
            (ClassNesting::Member, Some(outer)) if level < MAX_NESTING => {
                (self.member_visible(outer, &simple) && !self.obscured(&simple))
                    || (!self.is_field_of(outer, &simple)
                        && self.expr_name_resolves(outer, level + 1))
            }
            _ => {
                let pkg = name.package.into_owned();
                self.note_expr_ref(&pkg, &simple);
                if pkg.is_empty() {
                    return !self.obscured(&simple);
                }
                // A top-level name a variable would obscure prints fully qualified.
                let simple_ok = self.prints_simple(&pkg, &simple);
                let resolves =
                    (simple_ok && !self.obscured(&simple)) || !self.root_obscured(&pkg, true);
                // A cast reaches the type where a variable is all that obscures it; where a
                // type obscures its qualified name too, nothing does, and the name prints
                // as before (listed by `top_level`).
                let cast_reaches = simple_ok || root_of(&pkg).is_none_or(|r| !self.type_named(r));
                resolves || !cast_reaches
            }
        }
    }

    /// Whether the top-level type `pkg.simple` prints by its simple name where no variable
    /// obscures it.
    fn prints_simple(&self, pkg: &str, simple: &str) -> bool {
        self.simple_types
            .contains(&(pkg.to_owned(), simple.to_owned()))
    }

    /// Dry run: records that `pkg.simple` is named where an expression name may stand while
    /// a field in scope has the name of its package's first segment, so that the import
    /// decision gives it its simple name if it can.
    fn note_expr_ref(&mut self, pkg: &str, simple: &str) {
        if self.emit() {
            return;
        }
        if root_of(pkg).is_some_and(|r| self.obscured(r)) {
            self.field_obscured
                .insert((pkg.to_owned(), simple.to_owned()));
        }
    }

    fn class_ref_at(&mut self, ty: TypeId, expr_ctx: bool, level: usize) {
        let name = self.aliases.class_name(self.symbols, ty);
        let simple = name.simple.clone().into_owned();
        match (name.nesting, name.outer) {
            (ClassNesting::Local | ClassNesting::Anonymous, _) => {
                self.heads.insert(simple.as_str().into());
                if expr_ctx && self.obscured(&simple) {
                    // A variable of that name wins over the type (JLS §6.5.2) and a local
                    // class has no qualified name to fall back on.
                    self.obscured_marker(&simple);
                    return;
                }
                self.ident(&simple);
            }
            (ClassNesting::Member, Some(outer)) if level < MAX_NESTING => {
                // Where an expression name may stand, a variable of the same name obscures
                // the type (JLS §6.4.2): qualify through the enclosing class instead,
                // unless that class has a field of the name, which `Outer.Inner` would
                // then mean.
                if self.member_visible(outer, &simple) && !(expr_ctx && self.obscured(&simple)) {
                    self.heads.insert(simple.as_str().into());
                    self.ident(&simple);
                } else if expr_ctx && self.is_field_of(outer, &simple) {
                    self.obscured_marker(&simple);
                } else {
                    self.class_ref_at(outer, expr_ctx, level + 1);
                    self.out.w(".");
                    self.ident(&simple);
                }
            }
            _ => {
                let pkg = name.package.into_owned();
                self.top_level(&pkg, &simple, expr_ctx);
            }
        }
    }

    /// Whether a member type `simple` of `outer` is in scope by its simple name: `outer` is
    /// the innermost class or encloses it, and no class in between, type parameter or
    /// local class of the unit with that name hides it. A local class shadows member types
    /// only in its block (JLS §6.4.1); any local class of that name in the unit counts,
    /// which at worst qualifies a name that did not need it.
    fn member_visible(&self, outer: TypeId, simple: &str) -> bool {
        if self.type_params.contains(simple) || self.local_names.contains(simple) {
            return false;
        }
        for f in self.frames.iter().rev() {
            if let Frame::Class(c) = f {
                if c.ty == outer {
                    return true;
                }
                if self.env.has_member_type(c.ty, simple) {
                    return false;
                }
            }
        }
        false
    }

    /// Writes a top-level type by its simple name or fully qualified. A qualified name whose
    /// first segment is obscured where it prints (JLS §6.4.2) is what the import decision
    /// could not avoid: it prints as before and is listed in [`crate::JavaOutput::obscured`].
    pub(super) fn top_level(&mut self, pkg: &str, simple: &str, expr_ctx: bool) {
        if !self.emit() {
            self.referenced.insert((pkg.to_owned(), simple.to_owned()));
            self.heads.insert(simple.into());
            if let Some(root) = root_of(pkg) {
                self.heads.insert(root.into());
            }
            if expr_ctx {
                self.note_expr_ref(pkg, simple);
            }
            return;
        }
        let mut qualified = !self.prints_simple(pkg, simple);
        if !qualified && expr_ctx && self.obscured(simple) {
            qualified = true;
        }
        if qualified && !pkg.is_empty() {
            if self.root_obscured(pkg, expr_ctx) {
                self.obscured_names.insert(format!("{pkg}.{simple}"));
            }
            self.ident_path(pkg);
            self.out.w(".");
        }
        self.ident(simple);
    }

    /// Writes, in place of a class name in an expression context that no name can reach
    /// (a variable obscures it and no qualified form avoids the variable), something javac
    /// rejects: a method reference or annotation value needs the plan to rename one of the
    /// two. A static member's qualifier never gets here ([`Printer::static_qualifier`]).
    fn obscured_marker(&mut self, simple: &str) {
        self.comment_inline(&format!("dex-rs: class {simple} is obscured by a field"));
        self.out.w("dexrs$obscured");
    }

    /// Whether a variable named `name` is in scope where an expression name may stand: a
    /// field of a class lexically enclosing the code, declared or inherited.
    fn obscured(&mut self, name: &str) -> bool {
        let classes: Vec<TypeId> = self
            .frames
            .iter()
            .filter_map(|f| match f {
                Frame::Class(c) => Some(c.ty),
                Frame::Code(_) => None,
            })
            .collect();
        classes.into_iter().any(|c| self.is_field_of(c, name))
    }

    /// Whether class `ty` declares or inherits a field named `name`: from the name
    /// environment, or the class's own declarations when it is in the unit, its enum
    /// constants that no field names included.
    fn is_field_of(&mut self, ty: TypeId, name: &str) -> bool {
        if self.env.has_field(ty, name) {
            return true;
        }
        let Some(c) = self.by_type.get(&ty).copied() else {
            return false;
        };
        let (symbols, aliases) = (self.symbols, self.aliases);
        // A constant no field names declares a field in Java all the same.
        self.field_names
            .entry(c.id)
            .or_insert_with(|| {
                c.fields()
                    .map(|x| aliases.field_name(symbols, x.id).into())
                    .chain(c.named_enum_constants.iter().map(|(_, k)| k.name.clone()))
                    .collect()
            })
            .contains(name)
    }

    /// The simple name of class `ty`.
    pub(super) fn simple_name(&self, ty: TypeId) -> String {
        self.aliases
            .class_name(self.symbols, ty)
            .simple
            .into_owned()
    }

    /// Whether `ty` is `java.lang.Object` (or another `java.lang` class `simple`).
    pub(super) fn is_java_lang(&self, ty: Option<&JType>, simple: &str) -> bool {
        ty.and_then(JType::class_id).is_some_and(|t| {
            self.symbols
                .get_type_string(t)
                .and_then(|s| self.symbols.get_string(s))
                .is_some_and(|d| d == format!("Ljava/lang/{simple};"))
        })
    }
}

/// The first segment of a dotted package name, `None` for the unnamed package.
fn root_of(pkg: &str) -> Option<&str> {
    pkg.split('.').next().filter(|r| !r.is_empty())
}

/// The keyword of a primitive type.
pub(crate) const fn prim_keyword(p: dexrs_model::Prim) -> &'static str {
    use dexrs_model::Prim;
    match p {
        Prim::Void => "void",
        Prim::Boolean => "boolean",
        Prim::Byte => "byte",
        Prim::Short => "short",
        Prim::Char => "char",
        Prim::Int => "int",
        Prim::Long => "long",
        Prim::Float => "float",
        Prim::Double => "double",
    }
}
