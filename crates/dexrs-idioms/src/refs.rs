//! Reference queries.
//!
//! Two questions recur in the passes:
//!
//! - **Program-wide**: does every reference to a class or member lie in this unit
//!   (`docs/DECOMPILE.md` §2: a pass may fold or hide a class or member only then)?
//!   [`referring_classes`] answers which classes refer to it: the instruction sites of the
//!   program's reverse-reference index (method-handle targets included) and the
//!   declarations of [`DeclRefs`]. [`UnitFacts::all_refs_in_unit`] applies it to the
//!   pass's unit.
//! - **In the printed code**: does a body that will be printed still refer to it (an
//!   accessor is hidden once no printed body calls it; finish prints a hidden member after
//!   all when a final body refers to it, `docs/DECOMPILE.md` §10)? [`printed_refs`]
//!   collects every class, field and method the printed parts of a unit name, and
//!   [`printed_refs_without`] what they would name with one more class or member hidden,
//!   which is the question before hiding it: a class's own code naming the class or its
//!   members does not keep it printed.
//!
//! [`UnitFacts::all_refs_in_unit`]: crate::UnitFacts::all_refs_in_unit

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Body, ClassAst, Expr, ExprKind, FieldAst, JAnnotation, JElementValue, JParam, JRefQualifier,
    JType, JTypeArg, MemberAst, MemberKey, MethodAst, Stmt, UnitAst,
};
use dexrs_ir::InvokeTarget;
use dexrs_model::{ClassId, FieldId, MethodId, Program, Site, Symbols, TypeId};

use crate::plan::{DeclRefs, RefKey};
use crate::walk::{self, WALK_DEPTH};

/// The classes that refer to `key`, in id order without repeats: the classes whose code
/// holds an instruction naming it (for a class: naming the type itself or one of the
/// members its definition declares; for a member: the id itself, method-handle targets
/// included) and the classes whose declarations name it (`decl`).
///
/// An instruction site in code of a class no DEX entry defines cannot occur; a site whose
/// method has no class definition is skipped.
#[must_use]
pub fn referring_classes(program: &Program<'_>, decl: &DeclRefs, key: RefKey) -> Vec<ClassId> {
    let mut out: Vec<ClassId> = decl.of(key).to_vec();
    let mut add_sites = |sites: &[Site]| {
        for s in sites {
            if let Some(c) = site_class(program, s) {
                out.push(c);
            }
        }
    };
    match key {
        RefKey::Method(m) => {
            add_sites(program.xrefs_to_method(m));
            add_sites(program.handle_refs_to_method(m));
        }
        RefKey::Field(f) => {
            add_sites(program.xrefs_to_field(f));
            add_sites(program.handle_refs_to_field(f));
        }
        RefKey::Class(ty) => {
            add_sites(program.xrefs_to_type(ty));
            if let Some(def) = program.class(ty) {
                for m in &def.methods {
                    add_sites(program.xrefs_to_method(m.id));
                    add_sites(program.handle_refs_to_method(m.id));
                }
                for f in &def.fields {
                    add_sites(program.xrefs_to_field(f.id));
                    add_sites(program.handle_refs_to_field(f.id));
                }
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The class whose code holds site `s`.
fn site_class(program: &Program<'_>, s: &Site) -> Option<ClassId> {
    let class = program.symbols().get_method(s.method)?.class;
    program.class_id(class)
}

/// Everything the printed parts of a unit name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrintedRefs {
    /// Methods called, referred to (`Q::m`), or constructed through (`new`, `super(..)`,
    /// `this(..)`), and annotation elements named.
    pub methods: BTreeSet<MethodId>,
    /// Fields read or written, enum constants in case labels and annotation values.
    pub fields: BTreeSet<FieldId>,
    /// Classes named by a type in code or in a declaration (class types, `new`, casts,
    /// `instanceof`, class literals, `Outer.this`, annotation types and class values), and
    /// the classes the references of the members referred to name, which print as the
    /// qualifier of a static member (`B.m()`, `B.f`).
    pub types: BTreeSet<TypeId>,
    /// Classes of the unit printed in place: anonymous class bodies and local class
    /// declarations reached from printed code.
    pub placed: BTreeSet<ClassId>,
    /// Whether some part was too deep to walk completely ([`WALK_DEPTH`]); the sets may
    /// then miss references, and a caller deciding to hide something must not.
    pub truncated: bool,
}

impl PrintedRefs {
    /// Whether the printed parts refer to member or class `key` (a class by its type).
    #[must_use]
    pub fn refers_to(&self, unit: &UnitAst, key: MemberKey) -> bool {
        match key {
            MemberKey::Method(m) => self.methods.contains(&m),
            MemberKey::Field(f) => self.fields.contains(&f),
            MemberKey::Class(c) => {
                self.placed.contains(&c)
                    || unit.class(c).is_some_and(|k| self.types.contains(&k.ty))
            }
        }
    }
}

/// The classes of `unit` that print: the top-level class unless hidden, member classes that
/// are not hidden inside a printed class, and the anonymous and local classes printed code
/// places (whatever their `hidden`, as the printer does). In id order.
#[must_use]
pub fn printed_classes(unit: &UnitAst) -> Vec<ClassId> {
    printed_classes_in(unit, None)
}

/// The classes of a unit by id, built once per walk: `UnitAst::class` scans the unit, which
/// a walk visiting every class would pay once per class.
fn classes_by_id(unit: &UnitAst) -> BTreeMap<ClassId, &ClassAst> {
    let mut out = BTreeMap::new();
    for c in &unit.classes {
        // The first class of an id, as `UnitAst::class` finds it.
        out.entry(c.id).or_insert(c);
    }
    out
}

/// [`printed_classes`], with `skip` hidden too.
fn printed_classes_in(unit: &UnitAst, skip: Option<MemberKey>) -> Vec<ClassId> {
    printed_classes_with(&classes_by_id(unit), unit.top, skip)
}

/// [`printed_classes_in`] over the classes of a unit by id.
fn printed_classes_with(
    by_id: &BTreeMap<ClassId, &ClassAst>,
    top: ClassId,
    skip: Option<MemberKey>,
) -> Vec<ClassId> {
    let shown = |key: MemberKey| skip != Some(key);
    let mut out: BTreeSet<ClassId> = BTreeSet::new();
    let mut queue: Vec<ClassId> = Vec::new();
    if by_id.get(&top).is_some_and(|c| c.hidden.is_none()) {
        queue.push(top);
    }
    while let Some(id) = queue.pop() {
        if !shown(MemberKey::Class(id)) || !out.insert(id) {
            continue;
        }
        let Some(c) = by_id.get(&id) else {
            continue;
        };
        for m in &c.members {
            match m {
                MemberAst::Class(inner) => {
                    if by_id.get(inner).is_some_and(|k| k.hidden.is_none()) {
                        queue.push(*inner);
                    }
                }
                MemberAst::Method(x) if x.hidden.is_none() && shown(MemberKey::Method(x.id)) => {
                    placed_in_body(&x.body, &mut queue);
                }
                MemberAst::Synth(s) => placed_in_body(&s.body, &mut queue),
                MemberAst::Field(f) if f.hidden.is_none() && shown(MemberKey::Field(f.id)) => {
                    if let Some(init) = &f.init {
                        placed_in_expr(init, &mut queue);
                    }
                }
                MemberAst::Method(_) | MemberAst::Field(_) => {}
            }
        }
        for k in &c.enum_constants {
            if let Some(b) = k.body {
                queue.push(b);
            }
            for a in &k.args {
                placed_in_expr(a, &mut queue);
            }
        }
    }
    out.into_iter().collect()
}

fn placed_in_body(body: &Body, out: &mut Vec<ClassId>) {
    walk::for_each_stmt(&body.stmts, &mut |s| {
        if let Stmt::LocalClass(c) = s {
            out.push(*c);
        }
    });
    walk::for_each_expr(&body.stmts, &mut |e| {
        if let ExprKind::New { body: Some(c), .. } = &e.kind {
            out.push(*c);
        }
    });
}

fn placed_in_expr(e: &Expr, out: &mut Vec<ClassId>) {
    walk::for_each_expr_in(e, &mut |x| {
        if let ExprKind::New { body: Some(c), .. } = &x.kind {
            out.push(*c);
        }
    });
}

/// Collects everything the printed parts of `unit` name: the declarations and code of every
/// printed class ([`printed_classes`]), skipping hidden members. `symbols` gives the class
/// each member reference names.
#[must_use]
pub fn printed_refs(unit: &UnitAst, symbols: &Symbols) -> PrintedRefs {
    collect(unit, symbols, None)
}

/// What the printed parts of `unit` would name with class or member `key` hidden too: its
/// own declaration and code, and the classes printed inside a class, do not count. The
/// question to ask before hiding `key` ([`hide_if_unreferenced`](crate::hide::hide_if_unreferenced)
/// asks it).
#[must_use]
pub fn printed_refs_without(unit: &UnitAst, symbols: &Symbols, key: MemberKey) -> PrintedRefs {
    collect(unit, symbols, Some(key))
}

fn collect(unit: &UnitAst, symbols: &Symbols, skip: Option<MemberKey>) -> PrintedRefs {
    let mut r = Collector {
        symbols,
        skip,
        out: PrintedRefs::default(),
    };
    let by_id = classes_by_id(unit);
    for id in printed_classes_with(&by_id, unit.top, skip) {
        if let Some(c) = by_id.get(&id) {
            r.class(c);
        }
    }
    r.out
}

struct Collector<'s> {
    symbols: &'s Symbols,
    /// A class or member counted as hidden.
    skip: Option<MemberKey>,
    out: PrintedRefs,
}

impl Collector<'_> {
    fn shown(&self, key: MemberKey) -> bool {
        self.skip != Some(key)
    }

    /// A reference to method `m`, and the class it names.
    fn method_ref(&mut self, m: MethodId) {
        self.out.methods.insert(m);
        if let Some(s) = self.symbols.get_method(m) {
            self.out.types.insert(s.class);
        }
    }

    /// A reference to field `f`, and the class it names.
    fn field_ref(&mut self, f: FieldId) {
        self.out.fields.insert(f);
        if let Some(s) = self.symbols.get_field(f) {
            self.out.types.insert(s.class);
        }
    }

    fn annotations(&mut self, list: &[JAnnotation]) {
        for a in list {
            self.annotation(a, 0);
        }
    }

    fn annotation(&mut self, a: &JAnnotation, depth: usize) {
        if depth > WALK_DEPTH {
            self.out.truncated = true;
            return;
        }
        self.out.types.insert(a.ty);
        for el in &a.elements {
            if let Some(m) = el.method {
                self.method_ref(m);
            }
            self.element(&el.value, depth + 1);
        }
    }

    fn element(&mut self, v: &JElementValue, depth: usize) {
        if depth > WALK_DEPTH {
            self.out.truncated = true;
            return;
        }
        match v {
            JElementValue::Class(t) => self.ty(t, 0),
            JElementValue::Enum(f) => self.field_ref(*f),
            JElementValue::Annotation(a) => self.annotation(a, depth + 1),
            JElementValue::Array(items) => {
                for x in items {
                    self.element(x, depth + 1);
                }
            }
            JElementValue::Lit(_) | JElementValue::Raw(_) => {}
        }
    }

    fn params(&mut self, params: &[JParam], body: &Body) {
        for p in params {
            if let Some(d) = body.local(p.local) {
                self.ty(&d.ty, 0);
            }
            self.annotations(&p.annotations);
        }
    }

    fn class(&mut self, c: &ClassAst) {
        if let Some(s) = &c.superclass {
            self.ty(s, 0);
        }
        for t in c.interfaces.iter().chain(c.permits.iter()) {
            self.ty(t, 0);
        }
        for tp in &c.type_params {
            for b in &tp.bounds {
                self.ty(b, 0);
            }
        }
        self.annotations(&c.annotations);
        for k in &c.enum_constants {
            self.out.fields.insert(k.field);
            if let Some(b) = k.body {
                if self.shown(MemberKey::Class(b)) {
                    self.out.placed.insert(b);
                }
            }
            for a in &k.args {
                self.expr(a);
            }
            self.annotations(&k.annotations);
        }
        for rc in &c.record_components {
            self.out.fields.insert(rc.field);
            self.ty(&rc.ty, 0);
            self.annotations(&rc.annotations);
        }
        for m in &c.members {
            match m {
                MemberAst::Field(f) if f.hidden.is_none() && self.shown(MemberKey::Field(f.id)) => {
                    self.field(f);
                }
                MemberAst::Method(x)
                    if x.hidden.is_none() && self.shown(MemberKey::Method(x.id)) =>
                {
                    self.method(x);
                }
                MemberAst::Synth(s) => {
                    for tp in &s.type_params {
                        for b in &tp.bounds {
                            self.ty(b, 0);
                        }
                    }
                    self.ty(&s.ret, 0);
                    for t in &s.throws {
                        self.ty(t, 0);
                    }
                    self.params(&s.params, &s.body);
                    self.body(&s.body);
                }
                MemberAst::Field(_) | MemberAst::Method(_) | MemberAst::Class(_) => {}
            }
        }
    }

    fn field(&mut self, f: &FieldAst) {
        self.ty(&f.ty, 0);
        self.annotations(&f.annotations);
        if let Some(init) = &f.init {
            self.expr(init);
        }
    }

    fn method(&mut self, m: &MethodAst) {
        self.ty(&m.ret, 0);
        for t in &m.throws {
            self.ty(t, 0);
        }
        for tp in &m.type_params {
            for b in &tp.bounds {
                self.ty(b, 0);
            }
        }
        self.annotations(&m.annotations);
        if let Some(v) = &m.default_value {
            self.element(v, 0);
        }
        self.params(&m.params, &m.body);
        if !m.has_no_body() {
            self.body(&m.body);
        }
    }

    fn body(&mut self, body: &Body) {
        for d in &body.locals {
            self.ty(&d.ty, 0);
        }
        let mut stmts: Vec<&Stmt> = Vec::new();
        let w = walk::for_each_stmt(&body.stmts, &mut |s| stmts.push(s));
        self.out.truncated |= w.truncated;
        for s in stmts {
            match s {
                Stmt::CtorCall { ctor: Some(m), .. } => self.method_ref(*m),
                Stmt::Switch { cases, .. } => {
                    // A case label names the constant alone (`case A:`), not its class.
                    for c in cases {
                        for l in &c.labels {
                            if let dexrs_ast::CaseLabel::Enum(f) = l {
                                self.out.fields.insert(*f);
                            }
                        }
                    }
                }
                Stmt::Try { catches, .. } => {
                    for c in catches {
                        for t in &c.types {
                            self.ty(t, 0);
                        }
                    }
                }
                Stmt::LocalClass(c) if self.shown(MemberKey::Class(*c)) => {
                    self.out.placed.insert(*c);
                }
                _ => {}
            }
        }
        let mut exprs: Vec<&Expr> = Vec::new();
        let w = walk::for_each_expr(&body.stmts, &mut |e| exprs.push(e));
        self.out.truncated |= w.truncated;
        for e in exprs {
            self.node(e);
        }
    }

    /// Every expression inside `e`, `e` included.
    fn expr(&mut self, e: &Expr) {
        let mut exprs: Vec<&Expr> = Vec::new();
        let w = walk::for_each_expr_in(e, &mut |x| exprs.push(x));
        self.out.truncated |= w.truncated;
        for x in exprs {
            self.node(x);
        }
    }

    /// The references of one expression node (not of its children).
    fn node(&mut self, e: &Expr) {
        self.ty(&e.ty, 0);
        match &e.kind {
            ExprKind::Field { field, .. } => self.field_ref(*field),
            ExprKind::Call {
                target: InvokeTarget::Method(m) | InvokeTarget::Polymorphic { method: m, .. },
                ..
            } => self.method_ref(*m),
            ExprKind::New { ty, ctor, body, .. } => {
                self.ty(ty, 0);
                if let Some(m) = ctor {
                    self.method_ref(*m);
                }
                if let Some(c) = body {
                    if self.shown(MemberKey::Class(*c)) {
                        self.out.placed.insert(*c);
                    }
                }
            }
            ExprKind::NewArray { ty, .. }
            | ExprKind::Cast { ty, .. }
            | ExprKind::InstanceOf { ty, .. }
            | ExprKind::ClassLit(ty) => self.ty(ty, 0),
            ExprKind::OuterThis(t) | ExprKind::OuterSuper(t) => {
                self.out.types.insert(*t);
            }
            ExprKind::MethodRef {
                qualifier, method, ..
            } => {
                if let Some(m) = method {
                    self.method_ref(*m);
                }
                match qualifier {
                    JRefQualifier::Type(t) => self.ty(t, 0),
                    JRefQualifier::IfaceSuper(t) => {
                        self.out.types.insert(*t);
                    }
                    JRefQualifier::Expr(_) | JRefQualifier::Super => {}
                }
            }
            // The class an extern call or field read prints against (`docs/DEOBF.md` §2.2),
            // as a call of a synthesised method names its class.
            ExprKind::SynthCall { class, .. }
            | ExprKind::ExternCall { class, .. }
            | ExprKind::ExternField { class, .. } => {
                self.out.types.insert(*class);
            }
            _ => {}
        }
    }

    fn ty(&mut self, t: &JType, depth: usize) {
        if depth > WALK_DEPTH {
            self.out.truncated = true;
            return;
        }
        match t {
            JType::Class { ty, args, outer } => {
                self.out.types.insert(*ty);
                for a in args {
                    match a {
                        JTypeArg::Type(x) | JTypeArg::Extends(x) | JTypeArg::Super(x) => {
                            self.ty(x, depth + 1);
                        }
                        JTypeArg::Any => {}
                    }
                }
                if let Some(o) = outer {
                    self.ty(o, depth + 1);
                }
            }
            JType::Array(c) => self.ty(c, depth + 1),
            JType::Wildcard(a) => {
                if let Some(x) = a.ty() {
                    self.ty(x, depth + 1);
                }
            }
            JType::Intersection(parts) => {
                for p in parts {
                    self.ty(p, depth + 1);
                }
            }
            JType::Prim(_) | JType::TypeVar { .. } | JType::Null => {}
        }
    }
}
