//! Type names: classes through the alias table, nesting, imports, and the obscured root
//! packages of `docs/DECOMPILE.md` §7 (JLS §6.4.2): a qualified name is printed only where
//! its first segment names no type or variable in scope, and a type that cannot be named
//! so is imported.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_model::TypeId;

use super::{Frame, Printer};
use crate::alias::ClassNesting;
use crate::nav::{NavKind, NavTarget};
use crate::ty::{JType, JTypeArg};
use crate::unit::JClassKind;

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
    /// import. Returns how many times the obscured-package step examined a type (for the
    /// tests of its bound).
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
    /// prints as a marker javac rejects and is listed in [`crate::JavaOutput::obscured`].
    /// A unit printed with every type qualified (`qualify_all`) takes only this second
    /// step, its own top-level class included (always in scope by its simple name, which
    /// JLS §7.5.1 forbids only to import): a qualified name that cannot mean its type is
    /// not printed there either.
    pub(super) fn decide_imports(
        &mut self,
        referenced: &BTreeSet<(String, String)>,
        field_obscured: &BTreeSet<(String, String)>,
    ) -> usize {
        let top = self.top_simple.clone();
        let mut by_simple: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (pkg, simple) in referenced {
            by_simple.entry(simple).or_default().push(pkg);
        }
        // The package each simple name prints for, and the names no other type may take.
        let mut chosen: BTreeMap<String, String> = BTreeMap::new();
        let mut locked: BTreeSet<String> = BTreeSet::new();
        // Under `qualify_all`: the own top-level class, when the obscured step may give it
        // its simple name.
        let mut own = None;
        for (simple, pkgs) in &by_simple {
            let simple = *simple;
            let shadowed = self.member_types.contains(simple) || self.type_params.contains(simple);
            if top.as_deref() == Some(simple) {
                // The unit's own top-level class keeps its name unless something inside it
                // hides it; every other type of that name prints qualified (JLS §7.5.1
                // forbids importing it).
                if !shadowed && pkgs.contains(&self.pkg.as_str()) {
                    if self.qualify_all {
                        own = Some(simple);
                    } else {
                        chosen.insert(simple.to_owned(), self.pkg.clone());
                    }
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
        let steps = self.obscured_imports(referenced, field_obscured, &chosen, &locked, own);
        self.release_roots(referenced, field_obscured);
        let mut import_targets: Vec<(String, Option<NavTarget>)> = Vec::new();
        for entry in referenced {
            if !self.simple_types.contains(entry) {
                continue;
            }
            let (pkg, simple) = entry;
            // `java.lang` is imported on demand, unless a type of the unit's package has the
            // name, which only a single-type import shadows (JLS §6.4.1).
            let implicit = pkg == &self.pkg
                || pkg.is_empty()
                || (pkg == "java.lang" && !self.env.package_has(&self.pkg, simple));
            if !implicit {
                let imp = format!("{pkg}.{simple}");
                if self.nav_enabled {
                    let target = self.top_targets.get(entry).copied();
                    import_targets.push((imp.clone(), target));
                }
                self.imports.push(imp);
            }
        }
        self.imports.sort();
        if self.nav_enabled {
            import_targets.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
            self.import_targets = import_targets;
        }
        steps
    }

    /// The obscured-package step of [`Printer::decide_imports`] over the decisions by name
    /// (`chosen`, simple name to package; `locked`, names no other type may take, except
    /// `own`, the simple name the own top-level class may take under `qualify_all`); fills
    /// `simple_types` and `simple_names`. Returns how many times it examined a type.
    ///
    /// It decides as rounds over the referenced types in order would, each round seeing
    /// the names the types before it took, until a round changes nothing; but it examines
    /// a type again only when the name of its package's first segment comes into scope,
    /// the one change that can make a type need its simple name. Nothing else can let a
    /// type take a name it could not take when examined: the type holding the name keeps
    /// it once it needs it, and a free first segment only gets taken. So every type is
    /// examined at most twice, where rounds over a chain of types, each obscured by the
    /// name the one before takes, would examine it once per link.
    fn obscured_imports(
        &mut self,
        referenced: &BTreeSet<(String, String)>,
        field_obscured: &BTreeSet<(String, String)>,
        chosen: &BTreeMap<String, String>,
        locked: &BTreeSet<String>,
        own: Option<&str>,
    ) -> usize {
        // The referenced types in order (that of `referenced`), by index.
        let types: Vec<(&str, &str)> = referenced
            .iter()
            .map(|(p, s)| (p.as_str(), s.as_str()))
            .collect();
        let index = |pkg: &str, simple: &str| types.binary_search(&(pkg, simple)).ok();
        let mut fobs = vec![false; types.len()];
        for (p, s) in field_obscured {
            if let Some(slot) = index(p, s).and_then(|i| fobs.get_mut(i)) {
                *slot = true;
            }
        }
        // The type holding each simple name: every chosen type is a referenced one.
        let mut holder: BTreeMap<&str, usize> = BTreeMap::new();
        for (s, p) in chosen {
            if let Some(i) = index(p, s) {
                holder.insert(s, i);
            }
        }
        self.simple_names = holder.keys().map(|&s| s.into()).collect();
        // The types by the first segment of their package.
        let mut by_root: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (i, (p, _)) in types.iter().enumerate() {
            if let Some(r) = root_of(p) {
                by_root.entry(r).or_default().push(i);
            }
        }
        let pkg_of = |i: usize| types.get(i).map_or("", |t| t.0);
        let must = |p: &Self, i: usize| {
            fobs.get(i).copied().unwrap_or(false)
                || root_of(pkg_of(i)).is_some_and(|r| p.type_named(r))
        };
        // (round, index): the rounds the plain iteration would take, in its order.
        let mut queue: BTreeSet<(usize, usize)> = (0..types.len()).map(|i| (0, i)).collect();
        let mut steps = 0usize;
        while let Some((round, i)) = queue.pop_first() {
            steps = steps.saturating_add(1);
            let Some(&(pkg, simple)) = types.get(i) else {
                continue;
            };
            let own_type = own == Some(simple) && pkg == self.pkg;
            if pkg.is_empty()
                || holder.get(simple) == Some(&i)
                || (locked.contains(simple) && !own_type)
                || !must(self, i)
            {
                continue;
            }
            let take = match holder.get(simple) {
                // A type of the unit's package or of `java.lang` with this name that the
                // unit does not name is shadowed by the import (JLS §6.4.1), harmlessly.
                None => true,
                // The type holding the name prints qualified instead, when its own first
                // segment is free and it does not need the name itself.
                Some(&h) => {
                    root_of(pkg_of(h)).is_some_and(|r| !self.type_named(r)) && !must(self, h)
                }
            };
            if !take {
                continue;
            }
            holder.insert(simple, i);
            if self.simple_names.insert(simple.into()) {
                // The types under a root of this name may need their simple names now: those
                // after this one in this round, the others in the next.
                for &j in by_root.get(simple).map_or(&[][..], Vec::as_slice) {
                    let at = if j > i {
                        round
                    } else {
                        round.saturating_add(1)
                    };
                    queue.insert((at, j));
                }
            }
        }
        self.simple_types = holder
            .into_iter()
            .map(|(s, i)| (pkg_of(i).to_owned(), s.to_owned()))
            .collect();
        steps
    }

    /// After [`Printer::obscured_imports`]: a type that needs its simple name and cannot have
    /// it, because a class of the unit or another type holds it, still prints qualified when
    /// all that obscures its package is the simple name of an imported type which can print
    /// qualified itself: that type gives its simple name up. Names only leave the scope
    /// here, so what printed qualified before still does.
    fn release_roots(
        &mut self,
        referenced: &BTreeSet<(String, String)>,
        field_obscured: &BTreeSet<(String, String)>,
    ) {
        // The type printing by each simple name.
        let holders: BTreeMap<&str, &(String, String)> = referenced
            .iter()
            .filter(|t| self.simple_types.contains(*t))
            .map(|t| (t.1.as_str(), t))
            .collect();
        for ty in referenced {
            let Some(root) = root_of(&ty.0) else {
                continue;
            };
            if !self.simple_names.contains(root)
                || self.simple_types.contains(ty)
                || field_obscured.contains(ty)
            {
                continue;
            }
            let Some(&held) = holders.get(root) else {
                continue;
            };
            // Only an imported type leaves the scope: one of the unit's package or of
            // `java.lang` is in it whatever prints.
            if held.0 == self.pkg
                || field_obscured.contains(held)
                || root_of(&held.0).is_none_or(|r| self.type_named(r))
            {
                continue;
            }
            self.simple_names.remove(root);
            if self.type_named(root) {
                self.simple_names.insert(root.into());
            } else {
                self.simple_types.remove(held);
            }
        }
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

    /// Whether a type named `name` is in scope where the printer is now (JLS §6.3): in the
    /// whole file the unit's top-level class, the types of its package and of `java.lang`
    /// and those it prints by simple name; a class lexically enclosing the code and the
    /// member types such a class declares or inherits; and, over the whole unit, a type
    /// parameter or a local class of that name. The part of [`Printer::type_named`] that
    /// reaches the place, which decides where the import decision could not help.
    fn type_in_scope(&self, name: &str) -> bool {
        self.simple_names.contains(name)
            || self.type_params.contains(name)
            || self.local_names.contains(name)
            || self.top_simple.as_deref() == Some(name)
            || self.env.package_has(&self.pkg, name)
            || self.env.package_has("java.lang", name)
            || self.frames.iter().any(|f| match f {
                Frame::Class(c) => {
                    self.aliases.class_name(self.symbols, c.ty).simple == name
                        || self.env.has_member_type(c.ty, name)
                        || self
                            .unit_members
                            .get(&c.ty)
                            .is_some_and(|m| m.contains(name))
                }
                Frame::Code(_) => false,
            })
    }

    /// Whether the qualified name of a type of `pkg` would not mean that type where it
    /// prints now: its first segment names a type in scope there or, where an expression
    /// name may stand (`expr_ctx`), a field in scope.
    fn root_obscured(&mut self, pkg: &str, expr_ctx: bool) -> bool {
        root_of(pkg).is_some_and(|r| self.type_in_scope(r) || (expr_ctx && self.obscured(r)))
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
            if self.out.nav_enabled() {
                let entries = std::mem::take(&mut self.import_targets);
                for (i, target) in &entries {
                    self.out.w("import ");
                    if let Some(target) = *target {
                        if let Some((pkg, simple)) = i.rsplit_once('.') {
                            self.ident_path(pkg);
                            self.out.w(".");
                            self.ident_nav(simple, NavKind::Import, target);
                        } else {
                            self.ident_nav(i, NavKind::Import, target);
                        }
                    } else {
                        self.ident_path(i);
                    }
                    self.out.w(";");
                    self.import_original(i);
                    self.out.nl();
                }
                self.import_targets = entries;
            } else {
                let imports = std::mem::take(&mut self.imports);
                for i in &imports {
                    self.out.w("import ");
                    self.ident_path(i);
                    self.out.w(";");
                    self.import_original(i);
                    self.out.nl();
                }
                self.imports = imports;
            }
            self.out.nl();
        }
    }

    /// Writes after the import of `path` the original name of a class the program does not
    /// define and Java cannot name.
    fn import_original(&mut self, path: &str) {
        if let Some(original) = self.external.get(path) {
            let text = crate::literal::escape_comment(&format!("renamed from: {original}"));
            self.out.w(&format!(" /* {text} */"));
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
        self.ty_nav(t, mode, NavKind::Type);
    }

    /// Writes a type, tagging its primary class identifier with `kind` when navigation
    /// collection is enabled.
    pub(super) fn ty_nav(&mut self, t: &JType, mode: TyMode, kind: NavKind) {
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
                        self.ty_nav(o, TyMode::Decl, NavKind::Type);
                        self.out.w(".");
                        let name = self.aliases.class_name(self.symbols, *ty);
                        let simple = name.simple.into_owned();
                        self.ident_nav(&simple, kind, NavTarget::Type(*ty));
                    }
                    _ => self.class_ref_nav(*ty, mode == TyMode::Expr, kind),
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
                self.ty_nav(t.element(), inner, kind);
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
                        self.ty_nav(p, TyMode::Decl, kind);
                    }
                } else if let Some(first) = parts.first() {
                    self.ty_nav(first, mode, kind);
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
            JTypeArg::Type(t) => self.ty_nav(t, TyMode::Decl, NavKind::TypeArg),
            JTypeArg::Any => self.out.w("?"),
            JTypeArg::Extends(t) => {
                self.out.w("? extends ");
                self.ty_nav(t, TyMode::Decl, NavKind::TypeArg);
            }
            JTypeArg::Super(t) => {
                self.out.w("? super ");
                self.ty_nav(t, TyMode::Decl, NavKind::TypeArg);
            }
        }
    }

    /// Writes the name of class `ty`: a lexically visible member type or a local class by
    /// its simple name, another member type as `Outer.Inner`, a top-level type as decided
    /// for imports.
    pub(super) fn class_ref(&mut self, ty: TypeId, expr_ctx: bool) {
        self.class_ref_at(ty, expr_ctx, 0, NavKind::Type, NavTarget::Type(ty));
    }

    /// Like [`class_ref`](Self::class_ref), tagging the final class identifier with `kind`.
    pub(super) fn class_ref_nav(&mut self, ty: TypeId, expr_ctx: bool, kind: NavKind) {
        self.class_ref_at(ty, expr_ctx, 0, kind, NavTarget::Type(ty));
    }

    /// Writes the raw class name of `ty` (respecting `MAX_TYPE_DEPTH`), tagging its final
    /// identifier with `(kind, target)` (used for `new Foo(...)` where the target may be
    /// the constructor's `MethodId`).
    pub(super) fn class_ref_target(
        &mut self,
        ty: TypeId,
        expr_ctx: bool,
        kind: NavKind,
        target: NavTarget,
    ) {
        if self.ty_depth >= crate::MAX_TYPE_DEPTH {
            self.mark_too_deep(None);
            self.out
                .w("/* dex-rs: type nesting too deep */ dexrs$TooDeep");
            return;
        }
        self.ty_depth += 1;
        self.class_ref_at(ty, expr_ctx, 0, kind, target);
        self.ty_depth = self.ty_depth.saturating_sub(1);
    }

    /// Writes the qualifier of a static member of class `ty`, with its dot: `Cls.` where
    /// that name resolves to the class in an expression, else `((Cls) null).`, the class
    /// named in a cast, where no variable can obscure it (the null is never dereferenced: a
    /// static member's qualifier is evaluated and discarded, JLS §15.11.1, §15.12.4.1).
    /// A static method of an interface (`method`) is invoked only through the interface's
    /// name (JLS §15.12.3): where that name does not resolve, the qualifier is a marker
    /// javac rejects, listed in [`crate::JavaOutput::obscured`].
    pub(super) fn static_qualifier(&mut self, ty: TypeId, method: bool) {
        if self.expr_name_resolves(ty, 0) {
            self.class_ref(ty, true);
        } else if method && self.is_interface(ty) {
            if self.emit() {
                let name = self.display_name(ty);
                self.obscured_marker(
                    &name,
                    "is obscured by a field and takes no cast",
                    Some((NavKind::Type, NavTarget::Type(ty))),
                );
            } else {
                // The dry run records the names the cast would print.
                self.class_ref(ty, false);
            }
        } else {
            self.out.w("((");
            self.class_ref(ty, false);
            self.out.w(") null)");
        }
        self.out.w(".");
    }

    /// Whether `ty` is an interface: the unit's own classes by their kind, any other type
    /// as the name environment recorded it ([`crate::NameEnv::is_interface`]).
    fn is_interface(&self, ty: TypeId) -> bool {
        self.by_type
            .get(&ty)
            .map_or_else(|| self.env.is_interface(ty), |c| c.kind.is_interface())
    }

    /// How class `ty` prints, whose alias says `nesting`: a local or anonymous class the unit
    /// lists as a member class is one, and prints `Outer.Name` where it is not in scope.
    fn nesting(&self, nesting: ClassNesting, ty: TypeId) -> ClassNesting {
        match nesting {
            ClassNesting::Local | ClassNesting::Anonymous
                if !self.kt && self.member_classes.contains(&ty) =>
            {
                ClassNesting::Member
            }
            n => n,
        }
    }

    /// The name of class `ty` as a diagnostic shows it: `pkg.Outer.Inner`, a local or
    /// anonymous class by its simple name.
    fn display_name(&self, ty: TypeId) -> String {
        let mut parts: Vec<String> = Vec::new();
        let mut at = ty;
        for _ in 0..MAX_NESTING {
            let name = self.aliases.class_name(self.symbols, at);
            parts.push(name.simple.into_owned());
            match (self.nesting(name.nesting, at), name.outer) {
                (ClassNesting::Member, Some(outer)) => at = outer,
                (ClassNesting::TopLevel, _) => {
                    if !name.package.is_empty() {
                        parts.push(name.package.into_owned());
                    }
                    break;
                }
                _ => break,
            }
        }
        parts.reverse();
        parts.join(".")
    }

    /// Whether the name [`Printer::class_ref`] writes for `ty` in an expression context
    /// resolves to the class: no variable in scope has its simple name (when it prints
    /// simple), no step `Outer.Inner` of its qualified name names a field of `Outer`, which
    /// javac would take instead of the member type (JLS §6.5.2), and the first segment of a
    /// qualified top-level name names no type or variable in scope (JLS §6.4.2). Also true
    /// where no form reaches the class, a cast included (a type obscures its qualified name
    /// and it cannot print simply), so that [`Printer::top_level`] prints its marker.
    fn expr_name_resolves(&mut self, ty: TypeId, level: usize) -> bool {
        let name = self.aliases.class_name(self.symbols, ty);
        let simple = name.simple.into_owned();
        match (self.nesting(name.nesting, ty), name.outer) {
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
                // as a marker (`top_level`).
                let cast_reaches = simple_ok || !self.root_obscured(&pkg, false);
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

    fn class_ref_at(
        &mut self,
        ty: TypeId,
        expr_ctx: bool,
        level: usize,
        kind: NavKind,
        target: NavTarget,
    ) {
        let name = self.aliases.class_name(self.symbols, ty);
        let simple = name.simple.clone().into_owned();
        match (self.nesting(name.nesting, ty), name.outer) {
            (ClassNesting::Local | ClassNesting::Anonymous, _) => {
                self.heads.insert(simple.as_str().into());
                if expr_ctx && self.obscured(&simple) {
                    // A variable of that name wins over the type (JLS §6.5.2) and a local
                    // class has no qualified name to fall back on.
                    self.obscured_marker(&simple, "is obscured by a field", Some((kind, target)));
                    return;
                }
                self.ident_nav(&simple, kind, target);
            }
            (ClassNesting::Member, Some(outer)) if level < MAX_NESTING => {
                // Where an expression name may stand, a variable of the same name obscures
                // the type (JLS §6.4.2): qualify through the enclosing class instead,
                // unless that class has a field of the name, which `Outer.Inner` would
                // then mean. In a static context an inner class of a generic class has no
                // simple name either (it would mean `Outer<T>.Inner`, JLS §4.8, §8.1.3).
                if self.member_visible(outer, &simple)
                    && !(expr_ctx && self.obscured(&simple))
                    && !self.needs_generic_outer(ty, outer)
                {
                    self.heads.insert(simple.as_str().into());
                    self.ident_nav(&simple, kind, target);
                } else if expr_ctx && self.is_field_of(outer, &simple) {
                    let name = self.display_name(ty);
                    self.obscured_marker(&name, "is obscured by a field", Some((kind, target)));
                } else {
                    self.class_ref_at(
                        outer,
                        expr_ctx,
                        level + 1,
                        NavKind::Type,
                        NavTarget::Type(outer),
                    );
                    self.out.w(".");
                    self.ident_nav(&simple, kind, target);
                }
            }
            _ => {
                let pkg = name.package.into_owned();
                if let Some(original) = self.aliases.external_class(ty) {
                    if !self.emit() {
                        self.external
                            .insert(format!("{pkg}.{simple}"), original.into());
                    } else if pkg.is_empty()
                        || pkg == self.pkg
                        || !self.prints_simple(&pkg, &simple)
                    {
                        // An import gives it otherwise.
                        self.original_name(Some(original));
                    }
                }
                self.top_level_nav(
                    &pkg,
                    &simple,
                    expr_ctx,
                    Some((kind, target, NavTarget::Type(ty))),
                );
            }
        }
    }

    /// Whether the simple name of `ty`, a member of the enclosing class `outer`, would name a
    /// type of an instance the place it prints in does not have: `ty` is an inner class, a
    /// class it is nested in is generic, and the place is in a static context of `outer` (a
    /// static member, or a static class between). javac rejects the name there, while the
    /// raw `Outer.Inner` means the same class.
    fn needs_generic_outer(&self, ty: TypeId, outer: TypeId) -> bool {
        let inner = |t: TypeId| {
            self.by_type
                .get(&t)
                .is_some_and(|c| c.kind == JClassKind::Class && !c.access.is_static())
        };
        if self.kt || !inner(ty) {
            return false;
        }
        // `outer` or a class it is an inner class of has type parameters.
        let mut at = outer;
        let mut generic = false;
        for _ in 0..MAX_NESTING {
            let Some(c) = self.by_type.get(&at) else {
                break;
            };
            if c.kind.is_interface() {
                // A member class of an interface is static.
                break;
            }
            generic |= !c.type_params.is_empty();
            let name = self.aliases.class_name(self.symbols, at);
            match (name.nesting, name.outer) {
                (ClassNesting::Member, Some(o)) if !generic && inner(at) => at = o,
                _ => break,
            }
        }
        if !generic {
            return false;
        }
        if self
            .member
            .is_some_and(|k| self.static_members.contains(&k))
        {
            return true;
        }
        for f in self.frames.iter().rev() {
            match f {
                Frame::Class(c) if c.ty == outer => return false,
                Frame::Class(c) => {
                    if c.kind != JClassKind::Class || c.access.is_static() {
                        return true;
                    }
                }
                Frame::Code(c) => {
                    if c.member.is_some_and(|k| self.static_members.contains(&k)) {
                        return true;
                    }
                }
            }
        }
        false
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

    /// Writes a top-level type by its simple name or fully qualified. Where neither means
    /// the type (JLS §6.4.2: a variable in scope has its simple name, or it prints
    /// qualified and the first segment of its package names a type in scope or, in an
    /// expression context, a variable), which the import decision could not avoid, it
    /// writes a marker javac rejects and lists the type in [`crate::JavaOutput::obscured`].
    pub(super) fn top_level(&mut self, pkg: &str, simple: &str, expr_ctx: bool) {
        self.top_level_nav(pkg, simple, expr_ctx, None);
    }

    fn top_level_nav(
        &mut self,
        pkg: &str,
        simple: &str,
        expr_ctx: bool,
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
            if let Some(root) = root_of(pkg) {
                self.heads.insert(root.into());
            }
            if expr_ctx {
                self.note_expr_ref(pkg, simple);
            }
            return;
        }
        // A type of the unnamed package has no other name.
        let simple_ok = pkg.is_empty() || self.prints_simple(pkg, simple);
        let field = expr_ctx && self.obscured(simple);
        if simple_ok && !field {
            match nav {
                Some((kind, target, _)) => self.ident_nav(simple, kind, target),
                None => self.ident(simple),
            }
            return;
        }
        if pkg.is_empty() {
            self.obscured_marker(
                simple,
                "is obscured by a field",
                nav.map(|(k, t, _)| (k, t)),
            );
            return;
        }
        if let Some(root) = root_of(pkg).filter(|_| self.root_obscured(pkg, expr_ctx)) {
            let reason = format!("is obscured by the name {root}");
            self.obscured_marker(
                &format!("{pkg}.{simple}"),
                &reason,
                nav.map(|(k, t, _)| (k, t)),
            );
            return;
        }
        self.ident_path(pkg);
        self.out.w(".");
        match nav {
            Some((kind, target, _)) => self.ident_nav(simple, kind, target),
            None => self.ident(simple),
        }
    }

    /// Writes, in place of a class name that no name reaches where it prints, something
    /// javac rejects: a comment naming the class `name` and why, and a name javac cannot
    /// resolve. Lists `name` in [`crate::JavaOutput::obscured`]: the plan must rename the
    /// class or what obscures it (`docs/DECOMPILE.md` §7).
    fn obscured_marker(&mut self, name: &str, why: &str, nav: Option<(NavKind, NavTarget)>) {
        if self.emit() {
            self.obscured_names.insert(name.to_owned());
        }
        self.comment_inline(&format!("dex-rs: class {name} {why}"));
        match nav {
            Some((kind, target)) => self.out.w_nav("dexrs$obscured", kind, target),
            None => self.out.w("dexrs$obscured"),
        }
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

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet, HashSet};

    use dexrs_model::{AccessFlags, ClassId, Symbols};

    use super::root_of;
    use crate::print::{PrintContext, PrintOptions, Printer};
    use crate::{AliasTable, ClassAst, NameEnv, UnitAst};

    /// The unit `p.k`, one class.
    fn unit_k(sym: &mut Symbols) -> UnitAst {
        let ty = sym.intern_type("Lp/k;").unwrap();
        UnitAst {
            top: ClassId(0),
            classes: vec![ClassAst::new(ClassId(0), ty, AccessFlags::PUBLIC)],
            kotlin: None,
        }
    }

    /// The chain of the robustness review: `k.s1` and `s_i.s_{i+1}` for `s_i = a<n - i>`,
    /// so that importing one type brings into scope the root of the next, which sorts
    /// before it.
    fn chain(n: usize) -> BTreeSet<(String, String)> {
        let s = |i: usize| format!("a{:06}", n - i);
        let mut r = BTreeSet::new();
        r.insert(("k".to_owned(), s(1)));
        for i in 1..n {
            r.insert((s(i), s(i + 1)));
        }
        r
    }

    /// Under `qualify_all` every link of the chain needs its import. Rounds over the types
    /// in order freed one link per round (n rounds of n types: 12 s at n = 8000 in a
    /// release build); the step examines each type at most twice.
    #[test]
    fn obscured_import_chains_examine_each_type_at_most_twice() {
        let mut sym = Symbols::new();
        let unit = unit_k(&mut sym);
        let (aliases, env) = (AliasTable::new(), NameEnv::new());
        let options = PrintOptions {
            qualify_all: [ClassId(0)].into_iter().collect(),
            ..PrintOptions::default()
        };
        let ctx = PrintContext {
            symbols: &sym,
            aliases: &aliases,
            env: &env,
            options: &options,
        };
        for n in [1, 2, 10, 2000] {
            let referenced = chain(n);
            let mut p = Printer::new(&unit, &ctx, true);
            let steps = p.decide_imports(&referenced, &BTreeSet::new());
            assert_eq!(p.imports.len(), n, "{n}");
            assert!(steps <= 2 * n, "{n} types: {steps} steps");
        }
    }

    /// A small deterministic generator (no external crates).
    struct Lcg(u64);

    impl Lcg {
        fn below(&mut self, n: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((self.0 >> 33) % n as u64) as usize
        }
    }

    /// The obscured-package step as it was, rounds over the types in order until one
    /// changes nothing: the reference the worklist must agree with.
    fn by_rounds(
        p: &mut Printer<'_>,
        referenced: &BTreeSet<(String, String)>,
        field_obscured: &BTreeSet<(String, String)>,
        mut chosen: BTreeMap<String, String>,
        locked: &BTreeSet<String>,
    ) -> HashSet<(String, String)> {
        p.simple_names = chosen.keys().map(|s| s.as_str().into()).collect();
        let must = |p: &Printer<'_>, ty: &(String, String)| {
            root_of(&ty.0).is_some_and(|r| p.type_named(r)) || field_obscured.contains(ty)
        };
        loop {
            let mut changed = false;
            for ty in referenced {
                let (pkg, simple) = ty;
                if pkg.is_empty()
                    || chosen.get(simple) == Some(pkg)
                    || locked.contains(simple)
                    || !must(p, ty)
                {
                    continue;
                }
                let take = match chosen.get(simple) {
                    None => true,
                    Some(other) => {
                        root_of(other).is_some_and(|r| !p.type_named(r))
                            && !must(p, &(other.clone(), simple.clone()))
                    }
                };
                if take {
                    chosen.insert(simple.clone(), pkg.clone());
                    p.simple_names.insert(simple.as_str().into());
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        chosen.into_iter().map(|(s, p)| (p, s)).collect()
    }

    /// On random small universes (roots and simple names drawn from a few letters, so that
    /// names collide and obscure each other), the worklist decides exactly as the rounds did.
    #[test]
    fn the_worklist_decides_as_the_rounds_did() {
        const NAMES: [&str; 6] = ["a", "b", "c", "d", "k", "q"];
        const PACKAGES: [&str; 9] = ["a", "b", "c.x", "d", "k", "q", "a.y", "", "p"];
        let mut rng = Lcg(0x5eed);
        let mut sym = Symbols::new();
        let unit = unit_k(&mut sym);
        let aliases = AliasTable::new();
        let options = PrintOptions::default();
        // How many cases the step changed a decision in, and re-examined a type in.
        let (mut changed, mut again) = (0, 0);
        for case in 0..2000 {
            let mut env = NameEnv::new();
            for n in NAMES {
                if rng.below(4) == 0 {
                    env.add_package_type("p", n);
                }
            }
            let mut referenced = BTreeSet::new();
            for _ in 0..rng.below(12) {
                let pkg = PACKAGES[rng.below(PACKAGES.len())];
                let simple = NAMES[rng.below(NAMES.len())];
                referenced.insert((pkg.to_owned(), simple.to_owned()));
            }
            let field_obscured: BTreeSet<(String, String)> = referenced
                .iter()
                .filter(|_| rng.below(5) == 0)
                .cloned()
                .collect();
            // Step 1's decisions: per simple name at most one of its types, or a lock.
            let mut chosen = BTreeMap::new();
            let mut locked = BTreeSet::new();
            for (pkg, simple) in &referenced {
                match rng.below(4) {
                    0 if !chosen.contains_key(simple) => {
                        chosen.insert(simple.clone(), pkg.clone());
                    }
                    1 if !chosen.contains_key(simple) => {
                        locked.insert(simple.clone());
                    }
                    _ => {}
                }
            }
            let ctx = PrintContext {
                symbols: &sym,
                aliases: &aliases,
                env: &env,
                options: &options,
            };
            let mut old = Printer::new(&unit, &ctx, true);
            let expected = by_rounds(
                &mut old,
                &referenced,
                &field_obscured,
                chosen.clone(),
                &locked,
            );
            let mut new = Printer::new(&unit, &ctx, true);
            let steps = new.obscured_imports(&referenced, &field_obscured, &chosen, &locked, None);
            assert_eq!(
                new.simple_types, expected,
                "case {case}: {referenced:?} fobs {field_obscured:?} chosen {chosen:?} \
                 locked {locked:?}"
            );
            assert_eq!(new.simple_names, old.simple_names, "case {case}");
            assert!(steps <= 2 * referenced.len(), "case {case}: {steps}");
            let before: HashSet<(String, String)> =
                chosen.into_iter().map(|(s, p)| (p, s)).collect();
            changed += usize::from(expected != before);
            again += usize::from(steps > referenced.len());
        }
        // The universes are not degenerate: the step decides something in many of them,
        // and the chains it follows reach back to types examined before.
        assert!(
            changed > 400 && again > 100,
            "{changed} changed, {again} again"
        );
    }
}
