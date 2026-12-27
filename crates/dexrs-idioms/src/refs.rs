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
    JType, JTypeArg, JvmAnnotation, KInit, KType, KTypeArg, KTypeParam, MemberAst, MemberKey,
    MethodAst, PropRef, RefTarget, Stmt, UnitAst, WhenCond,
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
                    if let Some(kf) = &x.kotlin {
                        for p in &kf.params {
                            if let Some(d) = &p.default {
                                placed_in_expr(d, &mut queue);
                            }
                        }
                    }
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
        for k in c.enum_constants_in_order() {
            if let Some(b) = k.body() {
                queue.push(b);
            }
            for a in k.args() {
                placed_in_expr(a, &mut queue);
            }
        }
        if let Some(kd) = &c.kotlin {
            if let Some(comp) = kd.companion {
                if by_id.get(&comp).is_some_and(|k| k.hidden.is_none()) {
                    queue.push(comp);
                }
            }
            if let Some(primary) = &kd.primary {
                for p in &primary.params {
                    if let Some(d) = &p.default {
                        placed_in_expr(d, &mut queue);
                    }
                }
                if let Some(deleg) = &primary.delegation {
                    for e in deleg {
                        placed_in_expr(e, &mut queue);
                    }
                }
            }
            for prop in &kd.properties {
                if let Some(e) = &prop.init {
                    placed_in_expr(e, &mut queue);
                }
                if let Some(e) = &prop.delegate {
                    placed_in_expr(e, &mut queue);
                }
                if let Some(b) = &prop.get_body {
                    placed_in_body(b, &mut queue);
                }
                if let Some(b) = &prop.set_body {
                    placed_in_body(b, &mut queue);
                }
            }
            for init in &kd.init_order {
                if let KInit::Block(stmts) = init {
                    placed_in_stmts(stmts, 0, &mut queue);
                }
            }
        }
    }
    out.into_iter().collect()
}

fn placed_in_body(body: &Body, out: &mut Vec<ClassId>) {
    placed_in_stmts(&body.stmts, 0, out);
}

fn placed_in_stmts(stmts: &[Stmt], depth: usize, out: &mut Vec<ClassId>) {
    if depth > WALK_DEPTH {
        return;
    }
    for s in stmts {
        if let Stmt::LocalClass(c) = s {
            out.push(*c);
        }
        walk::stmt_parts(s, &mut |p| match p {
            walk::Part::Stmts(list) => placed_in_stmts(list, depth + 1, out),
            walk::Part::Expr(e) => placed_in_expr_at(e, depth + 1, out),
        });
    }
}

fn placed_in_expr(e: &Expr, out: &mut Vec<ClassId>) {
    placed_in_expr_at(e, 0, out);
}

fn placed_in_expr_at(e: &Expr, depth: usize, out: &mut Vec<ClassId>) {
    if depth > WALK_DEPTH {
        return;
    }
    if let ExprKind::New { body: Some(c), .. } = &e.kind {
        out.push(*c);
    }
    walk::expr_parts(e, &mut |p| match p {
        walk::Part::Expr(x) => placed_in_expr_at(x, depth + 1, out),
        walk::Part::Stmts(list) => placed_in_stmts(list, depth + 1, out),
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

/// Precomputed per-class and per-method reference index for answering repeated
/// `only_named_in(id, method)` placement queries in O(classes + methods) graph BFS
/// instead of O(|locals| * |unit|) full-AST walks.
#[derive(Debug)]
pub struct PlacementIndex {
    top: ClassId,
    top_visible: bool,
    classes: BTreeMap<ClassId, ClassNode>,
}

#[derive(Debug, Default)]
struct ClassNode {
    /// Target types referenced in this class outside its non-hidden methods.
    base_types: BTreeSet<TypeId>,
    /// Target classes placed in this class outside its non-hidden methods.
    placed_classes: Vec<ClassId>,
    /// Whether walking this class outside its non-hidden methods truncated.
    base_truncated: bool,
    /// Visible member classes (`MemberAst::Class(k)` with `k.hidden.is_none()`).
    member_classes: Vec<ClassId>,
    /// Other classes reached from this class outside its non-hidden methods
    /// (fields, synths, enum constants, kotlin companion/properties/init).
    other_edges: Vec<ClassId>,
    /// Per non-hidden method: `(method_id, target_types, placed_classes, truncated, edges)`.
    methods: Vec<MethodNode>,
}

#[derive(Debug)]
struct MethodNode {
    id: MethodId,
    types: BTreeSet<TypeId>,
    placed_classes: Vec<ClassId>,
    truncated: bool,
    edges: Vec<ClassId>,
}

impl PlacementIndex {
    /// Builds a placement index for `unit` focusing on references to `targets`.
    #[must_use]
    pub fn build(unit: &UnitAst, symbols: &Symbols, targets: &[ClassId]) -> Self {
        let by_id = classes_by_id(unit);
        let target_ids: BTreeSet<ClassId> = targets.iter().copied().collect();
        let target_tys: BTreeSet<TypeId> = targets
            .iter()
            .filter_map(|id| by_id.get(id).map(|c| c.ty))
            .collect();
        let top_visible = by_id.get(&unit.top).is_some_and(|c| c.hidden.is_none());
        let mut classes = BTreeMap::new();
        for (&cid, &c) in &by_id {
            let mut node = ClassNode::default();
            // Collect base (non-method) refs using the exact `Collector` logic.
            let mut r = Collector {
                symbols,
                skip: None,
                out: PrintedRefs::default(),
            };
            r.class_without_methods(c);
            node.base_truncated = r.out.truncated;
            for t in r.out.types {
                if target_tys.contains(&t) {
                    node.base_types.insert(t);
                }
            }
            for placed in r.out.placed {
                if target_ids.contains(&placed) {
                    node.placed_classes.push(placed);
                }
            }
            // Collect edges and per-method refs.
            for m in &c.members {
                match m {
                    MemberAst::Class(inner) => {
                        if by_id.get(inner).is_some_and(|k| k.hidden.is_none()) {
                            node.member_classes.push(*inner);
                        }
                    }
                    MemberAst::Method(x) if x.hidden.is_none() => {
                        let mut mr = Collector {
                            symbols,
                            skip: None,
                            out: PrintedRefs::default(),
                        };
                        mr.method(x);
                        let mut edges = Vec::new();
                        placed_in_body(&x.body, &mut edges);
                        if let Some(kf) = &x.kotlin {
                            for p in &kf.params {
                                if let Some(d) = &p.default {
                                    placed_in_expr(d, &mut edges);
                                }
                            }
                        }
                        let types: BTreeSet<TypeId> = mr
                            .out
                            .types
                            .into_iter()
                            .filter(|t| target_tys.contains(t))
                            .collect();
                        let placed_classes: Vec<ClassId> = mr
                            .out
                            .placed
                            .into_iter()
                            .filter(|p| target_ids.contains(p))
                            .collect();
                        node.methods.push(MethodNode {
                            id: x.id,
                            types,
                            placed_classes,
                            truncated: mr.out.truncated,
                            edges,
                        });
                    }
                    MemberAst::Synth(s) => placed_in_body(&s.body, &mut node.other_edges),
                    MemberAst::Field(f) if f.hidden.is_none() => {
                        if let Some(init) = &f.init {
                            placed_in_expr(init, &mut node.other_edges);
                        }
                    }
                    MemberAst::Method(_) | MemberAst::Field(_) => {}
                }
            }
            for k in c.enum_constants_in_order() {
                if let Some(b) = k.body() {
                    node.other_edges.push(b);
                }
                for a in k.args() {
                    placed_in_expr(a, &mut node.other_edges);
                }
            }
            if let Some(kd) = &c.kotlin {
                if let Some(comp) = kd.companion {
                    if by_id.get(&comp).is_some_and(|k| k.hidden.is_none()) {
                        node.other_edges.push(comp);
                    }
                }
                if let Some(primary) = &kd.primary {
                    for p in &primary.params {
                        if let Some(d) = &p.default {
                            placed_in_expr(d, &mut node.other_edges);
                        }
                    }
                    if let Some(deleg) = &primary.delegation {
                        for e in deleg {
                            placed_in_expr(e, &mut node.other_edges);
                        }
                    }
                }
                for prop in &kd.properties {
                    if let Some(e) = &prop.init {
                        placed_in_expr(e, &mut node.other_edges);
                    }
                    if let Some(e) = &prop.delegate {
                        placed_in_expr(e, &mut node.other_edges);
                    }
                    if let Some(b) = &prop.get_body {
                        placed_in_body(b, &mut node.other_edges);
                    }
                    if let Some(b) = &prop.set_body {
                        placed_in_body(b, &mut node.other_edges);
                    }
                }
                for init in &kd.init_order {
                    if let KInit::Block(stmts) = init {
                        placed_in_stmts(stmts, 0, &mut node.other_edges);
                    }
                }
            }
            classes.insert(cid, node);
        }
        Self {
            top: unit.top,
            top_visible,
            classes,
        }
    }

    /// Returns whether no printed code reachable from `top` (with class `id` and method `m`
    /// hidden) refers to `id` (`id_ty`), and no reached part was truncated.
    /// Equivalent to hiding `m` and calling `printed_refs_without(unit, symbols, Class(id))`.
    #[must_use]
    pub fn only_named_in(&self, id: ClassId, id_ty: TypeId, m: MethodId) -> bool {
        let mut visited: BTreeSet<ClassId> = BTreeSet::new();
        let mut queue: Vec<ClassId> = Vec::new();
        if self.top_visible {
            queue.push(self.top);
        }
        while let Some(cid) = queue.pop() {
            if cid == id || !visited.insert(cid) {
                continue;
            }
            let Some(node) = self.classes.get(&cid) else {
                continue;
            };
            if node.base_truncated
                || node.base_types.contains(&id_ty)
                || node.placed_classes.contains(&id)
            {
                return false;
            }
            queue.extend(node.member_classes.iter().copied());
            queue.extend(node.other_edges.iter().copied());
            for mn in &node.methods {
                if mn.id == m {
                    continue;
                }
                if mn.truncated || mn.types.contains(&id_ty) || mn.placed_classes.contains(&id) {
                    return false;
                }
                queue.extend(mn.edges.iter().copied());
            }
        }
        true
    }

    /// Updates the index after moving `id` from `MemberAst::Class(id)` into `Stmt::LocalClass(id)`
    /// inside method `m`.
    pub fn move_to_local(&mut self, id: ClassId, m: MethodId) {
        for node in self.classes.values_mut() {
            node.member_classes.retain(|&k| k != id);
            for mn in &mut node.methods {
                if mn.id == m {
                    mn.edges.push(id);
                    if !mn.placed_classes.contains(&id) {
                        mn.placed_classes.push(id);
                    }
                }
            }
        }
    }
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
        self.class_without_methods(c);
        for m in &c.members {
            if let MemberAst::Method(x) = m {
                if x.hidden.is_none() && self.shown(MemberKey::Method(x.id)) {
                    self.method(x);
                }
            }
        }
    }

    fn class_without_methods(&mut self, c: &ClassAst) {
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
        for k in c.enum_constants_in_order() {
            self.out.fields.extend(k.field());
            if let Some(b) = k.body() {
                if self.shown(MemberKey::Class(b)) {
                    self.out.placed.insert(b);
                }
            }
            for a in k.args() {
                self.expr(a);
            }
            self.annotations(k.annotations());
        }
        for rc in &c.record_components {
            self.out.fields.insert(rc.field);
            self.ty(&rc.ty, 0);
            self.annotations(&rc.annotations);
        }
        if let Some(kd) = &c.kotlin {
            self.jvm_annotations(&kd.modifiers.jvm);
            self.ktype_params(&kd.type_params);
            for s in &kd.supertypes {
                self.ktype(s, 0);
            }
            for d in &kd.locals {
                self.ty(&d.ty, 0);
                if let Some(kl) = &d.kotlin {
                    self.ktype(&kl.ty, 0);
                }
            }
            if let Some(primary) = &kd.primary {
                for p in &primary.params {
                    self.ktype(&p.ty, 0);
                    if let Some(def) = &p.default {
                        self.expr(def);
                    }
                }
                if let Some(deleg) = &primary.delegation {
                    for e in deleg {
                        self.expr(e);
                    }
                }
            }
            for prop in &kd.properties {
                self.ktype(&prop.ty, 0);
                self.annotations(&prop.annotations);
                self.jvm_annotations(&prop.modifiers.jvm);
                if let Some(e) = &prop.init {
                    self.expr(e);
                }
                if let Some(e) = &prop.delegate {
                    self.expr(e);
                }
                if let Some(b) = &prop.get_body {
                    self.body(b);
                }
                if let Some(b) = &prop.set_body {
                    self.body(b);
                }
            }
            for init in &kd.init_order {
                if let KInit::Block(stmts) = init {
                    self.stmts(stmts);
                }
            }
        }
        for m in &c.members {
            match m {
                MemberAst::Field(f) if f.hidden.is_none() && self.shown(MemberKey::Field(f.id)) => {
                    self.field(f);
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
        if let Some(kf) = &m.kotlin {
            self.jvm_annotations(&kf.modifiers.jvm);
            self.ktype_params(&kf.type_params);
            if let Some(r) = &kf.receiver {
                self.ktype(r, 0);
            }
            for p in &kf.params {
                self.ktype(&p.ty, 0);
                if let Some(def) = &p.default {
                    self.expr(def);
                }
            }
            self.ktype(&kf.ret, 0);
        }
        self.params(&m.params, &m.body);
        if !m.has_no_body() {
            self.body(&m.body);
        }
    }

    fn body(&mut self, body: &Body) {
        for d in &body.locals {
            self.ty(&d.ty, 0);
            if let Some(kl) = &d.kotlin {
                self.ktype(&kl.ty, 0);
            }
        }
        self.stmts(&body.stmts);
    }

    fn stmts(&mut self, list: &[Stmt]) {
        self.walk_stmts(list, 0);
    }

    fn walk_stmts(&mut self, list: &[Stmt], depth: usize) {
        if depth > WALK_DEPTH {
            self.out.truncated = true;
            return;
        }
        for s in list {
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
            walk::stmt_parts(s, &mut |p| match p {
                walk::Part::Stmts(inner) => self.walk_stmts(inner, depth + 1),
                walk::Part::Expr(e) => self.walk_expr(e, depth + 1),
            });
        }
    }

    /// Every expression and nested statement inside `e`, `e` included.
    fn expr(&mut self, e: &Expr) {
        self.walk_expr(e, 0);
    }

    fn walk_expr(&mut self, e: &Expr, depth: usize) {
        if depth > WALK_DEPTH {
            self.out.truncated = true;
            return;
        }
        self.node(e);
        walk::expr_parts(e, &mut |p| match p {
            walk::Part::Expr(x) => self.walk_expr(x, depth + 1),
            walk::Part::Stmts(inner) => self.walk_stmts(inner, depth + 1),
        });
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
            | ExprKind::ExternField { class, .. }
            | ExprKind::ObjectRef(class) => {
                self.out.types.insert(*class);
            }
            ExprKind::KCall(kc) => self.method_ref(kc.target),
            ExprKind::SafeCast { ty, .. } => self.ktype(ty, 0),
            ExprKind::When(wx) => {
                for arm in &wx.arms {
                    for cond in &arm.conds {
                        if let WhenCond::Is { ty, .. } = cond {
                            self.ktype(ty, 0);
                        }
                    }
                }
            }
            ExprKind::TryExpr { catches, .. } => {
                for c in catches {
                    self.ty(&c.ty, 0);
                }
            }
            ExprKind::KLambda(kl) => {
                if let Some(r) = &kl.receiver {
                    self.ktype(r, 0);
                }
                if let Some(sam) = kl.sam_ctor {
                    self.out.types.insert(sam);
                }
            }
            ExprKind::CallableRef { target, .. } => match target {
                RefTarget::Method(m) | RefTarget::Ctor(m) => self.method_ref(*m),
                RefTarget::Property(prop) => self.prop_ref(prop),
            },
            ExprKind::PropertyRead { prop, .. } => self.prop_ref(prop),
            _ => {}
        }
    }

    fn prop_ref(&mut self, prop: &PropRef) {
        if let PropRef::JavaGetter { get, set } = prop {
            self.method_ref(*get);
            if let Some(s) = set {
                self.method_ref(*s);
            }
        }
    }

    fn jvm_annotations(&mut self, list: &[JvmAnnotation]) {
        for a in list {
            if let JvmAnnotation::Throws(ts) = a {
                for t in ts {
                    self.out.types.insert(*t);
                }
            }
        }
    }

    fn ktype_params(&mut self, list: &[KTypeParam]) {
        for tp in list {
            for b in &tp.bounds {
                self.ktype(b, 0);
            }
        }
    }

    fn ktype(&mut self, t: &KType, depth: usize) {
        if depth > WALK_DEPTH {
            self.out.truncated = true;
            return;
        }
        self.ty(&t.ty, depth);
        for a in &t.args {
            match a {
                KTypeArg::Type(x) | KTypeArg::In(x) | KTypeArg::Out(x) => {
                    self.ktype(x, depth + 1);
                }
                KTypeArg::Star => {}
            }
        }
        if let Some(ft) = &t.fun_type {
            if let Some(r) = &ft.receiver {
                self.ktype(r, depth + 1);
            }
            for p in &ft.params {
                self.ktype(p, depth + 1);
            }
            self.ktype(&ft.ret, depth + 1);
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

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::{
        ClassAst, KBlock, KCall, KClassKind, KInit, KLambda, KModifiers, KParam, KType,
        KotlinClassDecl, KotlinFunDecl, LambdaOrigin, MemberAst, MethodAst, PropertyAst, UnitAst,
        WhenArm, WhenExpr, WhenOrigin,
    };
    use dexrs_ir::InvokeKind;
    use dexrs_model::{ClassId, MethodId, Symbols, TypeId};

    #[test]
    fn printed_refs_and_classes_cover_kotlin_ast_nodes() {
        let top_id = ClassId(0);
        let placed_anon = ClassId(1);
        let placed_local = ClassId(2);
        let top_ty = TypeId(0);
        let obj_ty = TypeId(10);
        let cast_ty = TypeId(11);
        let is_ty = TypeId(12);
        let sam_ty = TypeId(13);
        let super_ty = TypeId(14);
        let throws_ty = TypeId(15);
        let prop_ty = TypeId(16);
        let ret_ty = TypeId(17);

        let kcall_m = MethodId(100);
        let ref_m = MethodId(101);
        let getter_m = MethodId(102);

        let anon_expr = Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(obj_ty),
                ctor: None,
                args: vec![],
                body: Some(placed_anon),
            },
            JType::class(obj_ty),
        );

        let mut body = Body::new();
        body.stmts = vec![
            Stmt::Expr(Expr::synth(
                ExprKind::KCall(Box::new(KCall {
                    recv: None,
                    target: kcall_m,
                    kind: InvokeKind::Static,
                    args: vec![],
                    suspend: false,
                    composable: false,
                    default: None,
                })),
                JType::VOID,
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::ObjectRef(obj_ty),
                JType::class(obj_ty),
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::SafeCast {
                    e: Box::new(Expr::lit(dexrs_ast::Literal::Null, JType::Null)),
                    ty: Box::new(KType::not_null(JType::class(cast_ty))),
                },
                JType::class(cast_ty),
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::When(Box::new(WhenExpr {
                    subject: None,
                    arms: vec![WhenArm {
                        conds: vec![WhenCond::Is {
                            ty: KType::not_null(JType::class(is_ty)),
                            negated: false,
                        }],
                        body: KBlock {
                            stmts: vec![],
                            value: None,
                        },
                    }],
                    else_: None,
                    origin: WhenOrigin::Chain,
                    exhaustive: None,
                })),
                JType::VOID,
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::KLambda(Box::new(KLambda {
                    params: vec![],
                    body: KBlock {
                        stmts: vec![],
                        value: None,
                    },
                    suspend: false,
                    composable: false,
                    receiver: None,
                    sam_ctor: Some(sam_ty),
                    origin: LambdaOrigin::Impl(kcall_m),
                })),
                JType::Null,
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::CallableRef {
                    recv: None,
                    target: RefTarget::Method(ref_m),
                    origin: None,
                },
                JType::Null,
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::PropertyRead {
                    recv: None,
                    prop: PropRef::JavaGetter {
                        get: getter_m,
                        set: None,
                    },
                },
                JType::INT,
            )),
        ];

        let mut method = MethodAst::new(
            MethodId(1),
            dexrs_ast::MethodKind::Instance,
            dexrs_model::AccessFlags::PUBLIC,
            JType::VOID,
        );
        method.body = body;
        method.kotlin = Some(Box::new(KotlinFunDecl {
            name: "f".into(),
            modifiers: KModifiers {
                visibility: dexrs_ast::KVisibility::Public,
                modality: dexrs_ast::Modality::Final,
                flags: dexrs_ast::KFlags::default(),
                jvm: vec![JvmAnnotation::Throws(vec![throws_ty])],
            },
            type_params: vec![],
            receiver: None,
            receiver_local: None,
            params: vec![KParam {
                local: dexrs_ast::LocalId(0),
                name: "x".into(),
                ty: KType::not_null(JType::INT),
                default: None,
                vararg: false,
            }],
            ret: KType::not_null(JType::class(ret_ty)),
        }));

        let mut top = ClassAst::new(top_id, top_ty, dexrs_model::AccessFlags::PUBLIC);
        top.members.push(MemberAst::Method(method));
        top.kotlin = Some(Box::new(KotlinClassDecl {
            kind: KClassKind::Class,
            modifiers: KModifiers {
                visibility: dexrs_ast::KVisibility::Public,
                modality: dexrs_ast::Modality::Final,
                flags: dexrs_ast::KFlags::default(),
                jvm: vec![],
            },
            type_params: vec![],
            supertypes: vec![KType::not_null(JType::class(super_ty))],
            primary: None,
            properties: vec![PropertyAst {
                name: "p".into(),
                ty: KType::not_null(JType::class(prop_ty)),
                mutable: false,
                field: None,
                getter: None,
                setter: None,
                setter_access: None,
                lateinit: false,
                constant: false,
                jvm_field: false,
                init: Some(anon_expr),
                delegate: None,
                get_body: None,
                set_body: None,
                annotations: vec![],
                modifiers: KModifiers {
                    visibility: dexrs_ast::KVisibility::Public,
                    modality: dexrs_ast::Modality::Final,
                    flags: dexrs_ast::KFlags::default(),
                    jvm: vec![],
                },
            }],
            init_order: vec![KInit::Block(vec![Stmt::LocalClass(placed_local)])],
            companion: None,
            locals: vec![],
        }));

        let mut anon_cls = ClassAst::new(placed_anon, TypeId(20), dexrs_model::AccessFlags::PUBLIC);
        anon_cls.hidden = Some(dexrs_ast::HiddenReason::new(dexrs_ast::HideKind::Anonymous));
        let mut local_cls =
            ClassAst::new(placed_local, TypeId(21), dexrs_model::AccessFlags::PUBLIC);
        local_cls.hidden = Some(dexrs_ast::HiddenReason::new(dexrs_ast::HideKind::Anonymous));

        let unit = UnitAst::new(top_id, vec![top, anon_cls, local_cls]);

        let placed = printed_classes(&unit);
        assert!(placed.contains(&top_id));
        assert!(placed.contains(&placed_anon));
        assert!(placed.contains(&placed_local));

        let symbols = Symbols::default();
        let refs = printed_refs(&unit, &symbols);
        assert!(refs.methods.contains(&kcall_m));
        assert!(refs.methods.contains(&ref_m));
        assert!(refs.methods.contains(&getter_m));
        for t in [
            obj_ty, cast_ty, is_ty, sam_ty, super_ty, throws_ty, prop_ty, ret_ty,
        ] {
            assert!(refs.types.contains(&t), "missing type {t:?}");
        }
        assert!(refs.placed.contains(&placed_anon));
        assert!(refs.placed.contains(&placed_local));
    }

    #[test]
    fn placement_index_tracks_placed_class_whose_new_ty_is_a_supertype() {
        let top_id = ClassId(0);
        let anon_id = ClassId(1);
        let top_ty = TypeId(0);
        let anon_ty = TypeId(10);
        let super_ty = TypeId(20);
        let m1_id = MethodId(1);
        let m2_id = MethodId(2);

        // `new SuperType() { /* anon_id */ }` — `New.ty` and `e.ty` name `super_ty`,
        // never `anon_ty`, so only `placed` (not `types`) detects the reference to `anon_id`.
        let place_anon = || {
            Expr::synth(
                ExprKind::New {
                    outer: None,
                    ty: JType::class(super_ty),
                    ctor: None,
                    args: vec![],
                    body: Some(anon_id),
                },
                JType::class(super_ty),
            )
        };

        let m1 = MethodAst::new(
            m1_id,
            dexrs_ast::MethodKind::Instance,
            dexrs_model::AccessFlags::PUBLIC,
            JType::VOID,
        );
        let mut m2 = MethodAst::new(
            m2_id,
            dexrs_ast::MethodKind::Instance,
            dexrs_model::AccessFlags::PUBLIC,
            JType::VOID,
        );
        m2.body.stmts.push(Stmt::Expr(place_anon()));

        let mut top = ClassAst::new(top_id, top_ty, dexrs_model::AccessFlags::PUBLIC);
        top.members
            .extend([MemberAst::Method(m1), MemberAst::Method(m2)]);
        let anon = ClassAst::new(anon_id, anon_ty, dexrs_model::AccessFlags::FINAL);
        let unit = UnitAst::new(top_id, vec![top, anon]);

        let symbols = Symbols::default();
        let refs = printed_refs(&unit, &symbols);
        assert!(refs.refers_to(&unit, MemberKey::Class(anon_id)));
        assert!(!refs.types.contains(&anon_ty));

        let pi = PlacementIndex::build(&unit, &symbols, &[anon_id]);
        // `m2` places `anon_id`, so `anon_id` is NOT only named in `m1`.
        assert!(!pi.only_named_in(anon_id, anon_ty, m1_id));
        // Excluding `m2`, nothing else names or places `anon_id`.
        assert!(pi.only_named_in(anon_id, anon_ty, m2_id));

        // Now also place `anon_id` in a field initialiser (`ClassNode::placed_classes`).
        let mut unit_field = unit;
        let mut field = FieldAst::new(
            FieldId(1),
            dexrs_model::AccessFlags::PRIVATE,
            JType::class(super_ty),
        );
        field.init = Some(place_anon());
        unit_field.classes[0].members.push(MemberAst::Field(field));
        let pi_field = PlacementIndex::build(&unit_field, &symbols, &[anon_id]);
        assert!(!pi_field.only_named_in(anon_id, anon_ty, m2_id));
    }
}
