//! Type names: classes through the alias table, nesting, imports.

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
    pub(super) fn decide_imports(&mut self, referenced: &BTreeSet<(String, String)>) {
        if self.qualify_all {
            return;
        }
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
        for (simple, pkgs) in by_simple {
            let shadowed = self.member_types.contains(simple) || self.type_params.contains(simple);
            let own = top.as_deref() == Some(simple);
            if own {
                // The unit's own top-level class keeps its name unless something inside it
                // hides it; every other type of that name prints qualified.
                if !shadowed && pkgs.contains(&self.pkg.as_str()) {
                    self.simple_types
                        .insert((self.pkg.clone(), simple.to_owned()));
                }
                continue;
            }
            if shadowed || self.unit_names.contains(simple) {
                continue;
            }
            let chosen = if pkgs.contains(&self.pkg.as_str()) {
                Some(self.pkg.as_str())
            } else if self.env.package_has(&self.pkg, simple) {
                None
            } else if pkgs.contains(&"java.lang") {
                Some("java.lang")
            } else {
                pkgs.first().copied()
            };
            if let Some(pkg) = chosen {
                if pkg != self.pkg && pkg != "java.lang" && !pkg.is_empty() {
                    self.imports.push(format!("{pkg}.{simple}"));
                }
                self.simple_types
                    .insert((pkg.to_owned(), simple.to_owned()));
            }
        }
        self.imports.sort();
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
    /// simple), and no step `Outer.Inner` of its qualified name names a field of `Outer`,
    /// which javac would take instead of the member type (JLS §6.5.2).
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
            // A top-level name a variable would obscure prints fully qualified.
            _ => true,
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

    /// Writes a top-level type by its simple name or fully qualified.
    pub(super) fn top_level(&mut self, pkg: &str, simple: &str, expr_ctx: bool) {
        if !self.emit() {
            self.referenced.insert((pkg.to_owned(), simple.to_owned()));
            self.heads.insert(simple.into());
            if let Some(root) = pkg.split('.').next() {
                if !root.is_empty() {
                    self.heads.insert(root.into());
                }
            }
            return;
        }
        let mut qualified = self.qualify_all
            || !self
                .simple_types
                .contains(&(pkg.to_owned(), simple.to_owned()));
        if !qualified && expr_ctx && self.obscured(simple) {
            qualified = true;
        }
        if qualified && !pkg.is_empty() {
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
    /// environment, or the class's own declarations when it is in the unit.
    fn is_field_of(&mut self, ty: TypeId, name: &str) -> bool {
        if self.env.has_field(ty, name) {
            return true;
        }
        let Some(c) = self.by_type.get(&ty).copied() else {
            return false;
        };
        let (symbols, aliases) = (self.symbols, self.aliases);
        self.field_names
            .entry(c.id)
            .or_insert_with(|| {
                c.fields()
                    .map(|x| aliases.field_name(symbols, x.id).into())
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
