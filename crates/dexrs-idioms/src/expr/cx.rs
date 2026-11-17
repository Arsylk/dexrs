//! The per-method context the expression passes work in, and the drivers that run a rewrite
//! over every body (and every field initialiser and enum constant argument) of a unit.
//!
//! A pass never mutates the unit while it types code: the drivers type against the unit as
//! it was when the pass started, rewrite a copy of one body at a time, and write the changed
//! bodies back at the end. Locals a rewrite adds go to the context's working copy of the
//! local table, which the typing queries read, and are appended to the body with it.
//!
//! Every typing query spends the pass's fuel ([`Cx::typed`]); a query that finds the fuel
//! spent answers "not sure", which every pass treats as "cannot prove", and the drivers stop
//! visiting further bodies.

use std::cell::{Cell, RefCell};

use dexrs_ast::{
    ClassAst, Expr, FieldAst, JType, LocalDecl, LocalId, MemberAst, MethodAst, Stmt,
    SynthMethodAst, Tier, UnitAst,
};
use dexrs_ir::Fuel;
use dexrs_model::{Prim, Program, Subtype, Symbols, TypeId};

use crate::expr::overload::OverloadCache;
use crate::facts::UnitFacts;
use crate::index::UnitIndex;
use crate::scope::Scope;
use crate::typing::{Ctx, TypeMemo, Typed, Typer};
use crate::walk;

/// The work units one typing query may spend at most, so that one query cannot take the
/// whole budget of a pass.
const QUERY_CAP: u64 = 1 << 20;

/// What the code being rewritten belongs to.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Owner<'a> {
    /// A method body.
    Method(&'a MethodAst),
    /// A field's initialiser.
    Field(&'a FieldAst),
    /// An enum constant's arguments (the class is the enum).
    EnumConstant,
    /// The body of a synthesised method that holds code a pass moved out of a method
    /// (only the drivers that are asked to visit it, [`rewrite_code`]).
    Synth(&'a SynthMethodAst),
}

/// The context of one body (or initialiser) during one pass run: the unit as the pass
/// found it, the enclosing class and member, the working local table and the fuel.
pub(crate) struct Cx<'a> {
    /// The unit's facts.
    pub(crate) facts: &'a UnitFacts<'a>,
    /// The unit as the pass found it.
    pub(crate) unit: &'a UnitAst,
    /// The index of [`unit`](Self::unit).
    pub(crate) index: &'a UnitIndex<'a>,
    /// The enclosing class.
    pub(crate) class: &'a ClassAst,
    /// The member whose code this is.
    pub(crate) owner: Owner<'a>,
    /// The local table, with the locals the rewrite added appended.
    pub(crate) locals: Vec<LocalDecl>,
    /// How deep the code nested when the pass found it ([`walk::nesting`], up to
    /// [`walk::WALK_DEPTH`] + 1): a rewrite that adds `k` levels anywhere keeps the code
    /// within [`dexrs_ast::MAX_DEPTH`] when `body_depth + k` does.
    pub(crate) body_depth: usize,
    /// The overload sets and class method indexes of the pass run, shared by its bodies.
    pub(crate) overloads: &'a RefCell<OverloadCache>,
    fuel: &'a Cell<Fuel>,
    out: &'a Cell<bool>,
    /// The types the typing queries share while [`with_shared_types`](Self::with_shared_types)
    /// runs; `None` otherwise.
    shared_types: RefCell<Option<TypeMemo>>,
}

impl<'a> Cx<'a> {
    /// The program.
    pub(crate) fn program(&self) -> &'a Program<'a> {
        self.facts.program
    }

    /// The program's symbols.
    pub(crate) fn symbols(&self) -> &'a Symbols {
        self.facts.program.symbols()
    }

    /// The method whose body this is, `None` for an initialiser or a synthesised method.
    pub(crate) const fn method(&self) -> Option<&'a MethodAst> {
        match self.owner {
            Owner::Method(m) => Some(m),
            Owner::Field(_) | Owner::EnumConstant | Owner::Synth(_) => None,
        }
    }

    /// The type a `return` statement of the code must fit: the method's (or synthesised
    /// method's) result, `None` for an initialiser.
    pub(crate) const fn ret_type(&self) -> Option<&'a JType> {
        match self.owner {
            Owner::Method(m) => Some(&m.ret),
            Owner::Synth(s) => Some(&s.ret),
            Owner::Field(_) | Owner::EnumConstant => None,
        }
    }

    /// Whether the code is static: a static method's, a static field's initialiser, an
    /// enum constant's arguments or a static synthesised method's.
    pub(crate) const fn is_static_code(&self) -> bool {
        match self.owner {
            Owner::Method(m) => m.access.is_static(),
            Owner::Field(f) => f.access.is_static(),
            Owner::EnumConstant => true,
            Owner::Synth(s) => s.access.is_static(),
        }
    }

    /// Whether the code is the initialiser of a `final` field, which is a constant variable
    /// when the initialiser is a constant expression (JLS §4.12.4).
    pub(crate) const fn is_final_field_init(&self) -> bool {
        matches!(self.owner, Owner::Field(f) if f.access.is_final())
    }

    /// The scope of the code, over the working local table.
    pub(crate) fn scope(&self) -> Scope<'_> {
        let s = match self.owner {
            Owner::Method(m) => Scope::for_method(self.facts, self.unit, self.class, m),
            Owner::Field(f) => Scope::for_field(self.facts, self.unit, self.class, f),
            Owner::EnumConstant => Scope::new(self.facts, self.class.ty).with_unit(self.unit),
            Owner::Synth(m) => Scope::for_synth(self.facts, self.unit, self.class, m),
        };
        s.with_index(self.index).with_locals(&self.locals)
    }

    /// Spends `units` of the fuel; `false` (and the pass is out of fuel) when it ran out.
    pub(crate) fn charge(&self, units: u64) -> bool {
        let mut f = self.fuel.get();
        let ok = f.consume(units).is_ok();
        self.fuel.set(f);
        if !ok {
            self.out.set(true);
        }
        ok
    }

    /// Whether the pass ran out of fuel.
    pub(crate) fn out_of_fuel(&self) -> bool {
        self.out.get()
    }

    /// Runs `f` with a typing query over the code's scope, charging what it spent. Inside
    /// [`with_shared_types`](Self::with_shared_types) the query starts from the types the
    /// earlier ones decided and leaves its own for the next.
    pub(crate) fn with_typer<R>(&self, f: impl FnOnce(&Typer<'_, '_>) -> R) -> R {
        let scope = self.scope();
        let budget = self.fuel.get().remaining().min(QUERY_CAP);
        let t = Typer::new(&scope, budget);
        let seed = self.shared_types.borrow_mut().as_mut().map(std::mem::take);
        if let Some(m) = seed {
            t.seed(m);
        }
        let r = f(&t);
        let mut fuel = self.fuel.get();
        if t.settle(&mut fuel).is_err() {
            self.out.set(true);
        }
        self.fuel.set(fuel);
        if self.shared_types.borrow().is_some() {
            let m = t.into_memo();
            if let Some(slot) = self.shared_types.borrow_mut().as_mut() {
                *slot = m;
            }
        }
        r
    }

    /// Runs `f`, which must not change any code (nor drop an expression it typed), with
    /// one memo of types that its typing queries share: a node one query typed is not
    /// typed again by the next, so that a walk asking for the type of every node of a deep
    /// expression costs the expression's size once, not once per level. A nested call
    /// shares the outer one's memo.
    pub(crate) fn with_shared_types<R>(&self, f: impl FnOnce() -> R) -> R {
        let outer = self.shared_types.borrow().is_some();
        if !outer {
            *self.shared_types.borrow_mut() = Some(TypeMemo::new());
        }
        let r = f();
        if !outer {
            *self.shared_types.borrow_mut() = None;
        }
        r
    }

    /// The JLS type of `e` and whether the rules decided it.
    pub(crate) fn typed(&self, e: &Expr) -> Typed {
        if self.out_of_fuel() {
            return Typed::unsure(e.ty.clone());
        }
        self.with_typer(|t| t.ty(e))
    }

    /// The JLS type of `e` when the rules decide it.
    pub(crate) fn sure_type(&self, e: &Expr) -> Option<JType> {
        let t = self.typed(e);
        t.sure.then_some(t.ty)
    }

    /// Whether `s` is a subtype of `t` (generics included).
    pub(crate) fn subtype(&self, s: &JType, t: &JType) -> Subtype {
        if self.out_of_fuel() {
            return Subtype::Unknown;
        }
        self.with_typer(|ty| ty.subtype(s, t))
    }

    /// Whether `e` converts to `target` in an assignment (`assign`) or invocation context.
    pub(crate) fn compatible(&self, e: &Expr, target: &JType, assign: bool) -> Subtype {
        if self.out_of_fuel() {
            return Subtype::Unknown;
        }
        let ctx = if assign { Ctx::Assign } else { Ctx::Invoke };
        self.with_typer(|t| t.compatible(e, target, ctx))
    }

    /// The erasure of `t`.
    pub(crate) fn erasure(&self, t: &JType) -> JType {
        self.with_typer(|ty| ty.erasure(t))
    }

    /// The primitive `t` unboxes to (itself for a primitive).
    pub(crate) fn unboxed(&self, t: &JType) -> Option<Prim> {
        match t {
            JType::Prim(p) if *p != Prim::Void => Some(*p),
            JType::Class { ty, .. } => self.facts.plan.known().unbox(*ty),
            _ => None,
        }
    }

    /// The box class of `p`.
    pub(crate) fn box_of(&self, p: Prim) -> Option<TypeId> {
        self.facts.plan.known().box_of(p)
    }

    /// Whether `t` is `java.lang.String`.
    pub(crate) fn is_string(&self, t: &JType) -> bool {
        matches!(t, JType::Class { ty, .. } if Some(*ty) == self.facts.plan.known().string)
    }

    /// The `java.lang.String` type, when the program knows it.
    pub(crate) fn string_type(&self) -> Option<JType> {
        self.facts.plan.known().string.map(JType::class)
    }

    /// The declared type of local `l` in the working table.
    pub(crate) fn local_type(&self, l: LocalId) -> Option<&JType> {
        self.locals.get(l.index()).map(|d| &d.ty)
    }

    /// Appends a fresh variable of type `ty` to the working table.
    pub(crate) fn add_local(&mut self, decl: LocalDecl) -> Option<LocalId> {
        let id = LocalId::from_index(self.locals.len())?;
        self.locals.push(decl);
        Some(id)
    }
}

/// Whether a pass rewrites the body of `m`: a tier 1 or 2 method with a body.
pub(crate) fn rewritable(m: &MethodAst) -> bool {
    matches!(m.tier, Tier::Expression | Tier::Statement) && !m.has_no_body()
}

/// Whether a rewrite that took code nesting `before` levels deep to `after` levels may be
/// kept: it stays within [`dexrs_ast::MAX_DEPTH`], or makes code that already nested deeper
/// no deeper. A rewrite that would push verifiable code past the limit is dropped, so that no
/// pass turns a printable body into one that fails `dexrs_ast::verify` (and, with the
/// passes' own bounds, no body grows deep enough to strain the recursive clone, hash and drop
/// of the tree).
pub(crate) const fn fits_depth(before: usize, after: usize) -> bool {
    after <= dexrs_ast::MAX_DEPTH || after <= before
}

/// A changed body: class and member positions, the new statements and local table.
type Change = (usize, usize, Vec<Stmt>, Vec<LocalDecl>);

/// Runs `f` over a copy of the body of every rewritable method of `unit` that `pick`
/// accepts, and writes back the bodies `f` reports changed. Stops visiting when the fuel
/// runs out (the bodies already rewritten are kept). Returns whether something changed.
pub(crate) fn rewrite_methods(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    fuel: &mut Fuel,
    pick: impl Fn(&MethodAst) -> bool,
    f: impl FnMut(&mut Cx<'_>, &mut Vec<Stmt>) -> bool,
) -> bool {
    rewrite_code(unit, facts, fuel, pick, |_| false, f)
}

/// [`rewrite_methods`], visiting as well, in member order, the non-empty body of every
/// synthesised method that `synths` accepts (with [`Owner::Synth`]: its own local table, and
/// `return` typed by its result).
pub(crate) fn rewrite_code(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    fuel: &mut Fuel,
    pick: impl Fn(&MethodAst) -> bool,
    synths: impl Fn(&SynthMethodAst) -> bool,
    mut f: impl FnMut(&mut Cx<'_>, &mut Vec<Stmt>) -> bool,
) -> bool {
    let fuel_cell = Cell::new(*fuel);
    let out = Cell::new(false);
    let overloads = RefCell::new(OverloadCache::default());
    let mut changes: Vec<Change> = Vec::new();
    {
        let shared: &UnitAst = unit;
        let index = UnitIndex::new(shared);
        'classes: for (ci, class) in shared.classes.iter().enumerate() {
            for (mi, member) in class.members.iter().enumerate() {
                let (owner, body) = match member {
                    MemberAst::Method(m) if rewritable(m) && pick(m) => (Owner::Method(m), &m.body),
                    MemberAst::Synth(s) if !s.body.stmts.is_empty() && synths(s) => {
                        (Owner::Synth(s), &s.body)
                    }
                    _ => continue,
                };
                let mut cx = Cx {
                    facts,
                    unit: shared,
                    index: &index,
                    class,
                    owner,
                    locals: body.locals.clone(),
                    body_depth: walk::nesting(&body.stmts, walk::WALK_DEPTH),
                    overloads: &overloads,
                    fuel: &fuel_cell,
                    out: &out,
                    shared_types: RefCell::new(None),
                };
                // Copying the body and measuring its nesting before and after is work
                // beyond the driver's one visit.
                let size = walk::node_count(&body.stmts) as u64;
                if !cx.charge(size.saturating_mul(3).saturating_add(1)) {
                    break 'classes;
                }
                let mut stmts = body.stmts.clone();
                if f(&mut cx, &mut stmts)
                    && fits_depth(cx.body_depth, walk::nesting(&stmts, walk::WALK_DEPTH))
                {
                    changes.push((ci, mi, stmts, cx.locals));
                }
                if out.get() {
                    break 'classes;
                }
            }
        }
    }
    let changed = !changes.is_empty();
    for (ci, mi, stmts, locals) in changes {
        let body = match unit.classes.get_mut(ci).and_then(|c| c.members.get_mut(mi)) {
            Some(MemberAst::Method(m)) => &mut m.body,
            Some(MemberAst::Synth(s)) => &mut s.body,
            _ => continue,
        };
        body.stmts = stmts;
        body.locals = locals;
    }
    *fuel = fuel_cell.get();
    if out.get() {
        let _ = fuel.consume(fuel.remaining().saturating_add(1));
    }
    changed
}

/// Where an initialiser expression lives.
#[derive(Clone, Copy, Debug)]
enum InitSlot {
    /// The initialiser of the field at this member position.
    Field(usize),
    /// Argument `arg` of enum constant `constant`.
    EnumArg { constant: usize, arg: usize },
}

/// Runs `f` over a copy of every field initialiser and enum constant argument of `unit`,
/// with the type the expression must fit (the field's type; for an enum constant's argument
/// the parameter's type when one constructor of the enum, not hidden, takes as many
/// arguments, else `None`), and writes back the changed ones.
pub(crate) fn rewrite_inits(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    fuel: &mut Fuel,
    mut f: impl FnMut(&mut Cx<'_>, &mut Expr, Option<&JType>) -> bool,
) -> bool {
    let fuel_cell = Cell::new(*fuel);
    let out = Cell::new(false);
    let overloads = RefCell::new(OverloadCache::default());
    let mut changes: Vec<(usize, InitSlot, Expr, Vec<LocalDecl>)> = Vec::new();
    {
        let shared: &UnitAst = unit;
        let index = UnitIndex::new(shared);
        'classes: for (ci, class) in shared.classes.iter().enumerate() {
            for (mi, member) in class.members.iter().enumerate() {
                let MemberAst::Field(fd) = member else {
                    continue;
                };
                let Some(init) = &fd.init else {
                    continue;
                };
                let mut cx = Cx {
                    facts,
                    unit: shared,
                    index: &index,
                    class,
                    owner: Owner::Field(fd),
                    locals: fd.locals.clone(),
                    body_depth: walk::expr_nesting_of(init, walk::WALK_DEPTH),
                    overloads: &overloads,
                    fuel: &fuel_cell,
                    out: &out,
                    shared_types: RefCell::new(None),
                };
                let mut e = init.clone();
                if f(&mut cx, &mut e, Some(&fd.ty))
                    && fits_depth(cx.body_depth, walk::expr_nesting_of(&e, walk::WALK_DEPTH))
                {
                    changes.push((ci, InitSlot::Field(mi), e, cx.locals));
                }
                if out.get() {
                    break 'classes;
                }
            }
            for (ki, k) in class.enum_constants.iter().enumerate() {
                // The constructor the constant calls, when the arity names one: its
                // parameters' types are the slots of the arguments.
                let mut same_arity = class.methods().filter(|m| {
                    m.kind == dexrs_ast::MethodKind::Constructor
                        && m.hidden.is_none()
                        && m.params.len() == k.args.len()
                });
                let ctor = match (same_arity.next(), same_arity.next()) {
                    (Some(m), None) => Some(m),
                    _ => None,
                };
                for (ai, a) in k.args.iter().enumerate() {
                    let target: Option<JType> = ctor.and_then(|m| {
                        let p = m.params.get(ai)?;
                        m.body.local(p.local).map(|d| d.ty.clone())
                    });
                    let mut cx = Cx {
                        facts,
                        unit: shared,
                        index: &index,
                        class,
                        owner: Owner::EnumConstant,
                        locals: k.locals.clone(),
                        body_depth: walk::expr_nesting_of(a, walk::WALK_DEPTH),
                        overloads: &overloads,
                        fuel: &fuel_cell,
                        out: &out,
                        shared_types: RefCell::new(None),
                    };
                    let mut e = a.clone();
                    if f(&mut cx, &mut e, target.as_ref())
                        && fits_depth(cx.body_depth, walk::expr_nesting_of(&e, walk::WALK_DEPTH))
                    {
                        changes.push((
                            ci,
                            InitSlot::EnumArg {
                                constant: ki,
                                arg: ai,
                            },
                            e,
                            cx.locals,
                        ));
                    }
                    if out.get() {
                        break 'classes;
                    }
                }
            }
        }
    }
    let changed = !changes.is_empty();
    for (ci, slot, e, locals) in changes {
        let Some(class) = unit.classes.get_mut(ci) else {
            continue;
        };
        match slot {
            InitSlot::Field(mi) => {
                if let Some(MemberAst::Field(fd)) = class.members.get_mut(mi) {
                    fd.init = Some(e);
                    fd.locals = locals;
                }
            }
            InitSlot::EnumArg { constant, arg } => {
                if let Some(k) = class.enum_constants.get_mut(constant) {
                    if let Some(a) = k.args.get_mut(arg) {
                        *a = e;
                    }
                    k.locals = locals;
                }
            }
        }
    }
    *fuel = fuel_cell.get();
    if out.get() {
        let _ = fuel.consume(fuel.remaining().saturating_add(1));
    }
    changed
}
