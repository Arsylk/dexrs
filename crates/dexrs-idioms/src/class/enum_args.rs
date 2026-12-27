//! The values an enum's `<clinit>` keeps in locals between its constants, read into the
//! constants' arguments, and those a constructor computes before its constructor call, read
//! into the call's (`docs/DECOMPILE.md` §8, enums and constructor prologue).
//!
//! d8 and R8 read the arguments of a constant into registers before its creation, in the
//! order the source evaluates them, and keep a value several constants share. The creation
//! with each such local replaced by its value is the source constant when evaluating it does
//! the same things in the same order as the statements did. Both orders are read as *traces*
//! ([`Atom`]): what evaluating an expression does that anything could observe, in Java's
//! evaluation order (JLS §15.7). A call, a creation, an access that may throw or that reads
//! a variable is an atom of its own; the first use of a static final field is the
//! initialisation of its class, and nothing when that runs no code or has run. A value whose
//! trace holds initialisations only reads the same every time, so it may be read any number
//! of times; any other must be read exactly once, which equal traces prove.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{Expr, ExprKind, JBinOp, JType, LocalId};
use dexrs_ir::InvokeTarget;
use dexrs_model::{ClassId, Prim, TypeId};

use super::util;
use crate::facts::UnitFacts;
use crate::walk;

/// Why a constant's arguments are left in the static initialiser.
pub(super) const ORDER: &str =
    "a constant's argument would be evaluated in another order than in the static initialiser";

/// Why an expression has no trace.
const NO_TRACE: &str = "a statement between the constants that no argument can hold";

/// The most nodes a value may grow to when the values it reads replace their locals.
const MAX_NODES: usize = 4096;

/// One observable step of evaluating an expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Atom {
    /// The initialisation of a class that may run code.
    Init(TypeId),
    /// The `n`-th other step of value `of` (a declaration's index, or the constant itself).
    Step { of: usize, n: u32 },
}

/// One local `<clinit>` declares before or between the constants.
#[derive(Clone, Debug)]
struct Decl {
    local: LocalId,
    /// The value as `<clinit>` writes it.
    raw: Expr,
    /// The value with the locals it reads replaced by theirs.
    value: Expr,
    /// Whether evaluating it again gives the same value and does nothing more.
    repeatable: bool,
    /// Whether a constant took it.
    taken: bool,
}

/// The locals declared so far, and the classes surely initialised.
#[derive(Clone, Debug)]
pub(super) struct Decls {
    list: Vec<Decl>,
    by_local: BTreeMap<LocalId, usize>,
    /// The first declaration no constant followed yet.
    fresh: usize,
    inited: BTreeSet<TypeId>,
    /// Per class: whether its initialisation runs no program code.
    free: BTreeMap<TypeId, bool>,
    /// The anonymous classes a value may create.
    bodies: BTreeSet<ClassId>,
}

impl Decls {
    /// No declarations, in the static initialiser of class `ty`.
    pub(super) fn new(ty: TypeId) -> Self {
        Self {
            list: Vec::new(),
            by_local: BTreeMap::new(),
            fresh: 0,
            inited: BTreeSet::from([ty]),
            free: BTreeMap::new(),
            bodies: BTreeSet::new(),
        }
    }

    /// Lets values create the anonymous classes `bodies`, whose code the caller read: none
    /// reads a local declared here.
    pub(super) fn with_bodies(mut self, bodies: BTreeSet<ClassId>) -> Self {
        self.bodies = bodies;
        self
    }

    /// Whether any local was declared.
    pub(super) fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Adds local `l` declared with `value`, and says whether it may be read again; fails
    /// when `value` holds code an argument cannot stand for.
    pub(super) fn declare(
        &mut self,
        facts: &UnitFacts<'_>,
        l: LocalId,
        value: &Expr,
    ) -> Result<bool, &'static str> {
        let mut atoms = Vec::new();
        self.trace(facts, value, usize::MAX, &mut 0, false, &mut atoms, 0)?;
        let full = self.substituted(value)?;
        // A value reading one that may be read once only is read once itself.
        let mut repeatable = atoms.iter().all(|a| matches!(a, Atom::Init(_)));
        walk::for_each_expr_in(value, &mut |x| {
            if let Some(d) = walk::as_local(x).and_then(|l| self.get(l)) {
                repeatable &= d.repeatable;
            }
        });
        self.by_local.insert(l, self.list.len());
        self.list.push(Decl {
            local: l,
            raw: value.clone(),
            value: full,
            repeatable,
            taken: false,
        });
        Ok(repeatable)
    }

    /// Makes local `l` unknown again: nothing reads it as its value.
    pub(super) fn forget(&mut self, l: LocalId) {
        self.by_local.remove(&l);
    }

    /// Adds local `l` holding the constant that `field_read` reads.
    pub(super) fn constant(&mut self, l: LocalId, field_read: Expr) {
        self.by_local.insert(l, self.list.len());
        self.list.push(Decl {
            local: l,
            raw: field_read.clone(),
            value: field_read,
            repeatable: true,
            taken: true,
        });
    }

    fn get(&self, l: LocalId) -> Option<&Decl> {
        self.by_local.get(&l).and_then(|i| self.list.get(*i))
    }

    /// `e` with every declared local it reads replaced by its value.
    fn substituted(&self, e: &Expr) -> Result<Expr, &'static str> {
        let mut map: BTreeMap<LocalId, Expr> = BTreeMap::new();
        let mut nodes = 0usize;
        let w = walk::for_each_expr_in(e, &mut |x| {
            nodes += 1;
            if let Some((l, d)) = walk::as_local(x).and_then(|l| Some((l, self.get(l)?))) {
                nodes = nodes.saturating_add(size(&d.value));
                map.entry(l).or_insert_with(|| d.value.clone());
            }
        });
        if w.truncated || nodes > MAX_NODES {
            return Err("code too deep to search");
        }
        let mut out = e.clone();
        if !util::subst_locals_expr(&mut out, &map) {
            return Err("code too deep to search");
        }
        Ok(out)
    }

    /// The creation `new` with the locals it reads replaced by their values, when evaluating
    /// it does what the declarations and `new` did, in their order. With `all`, every
    /// declaration since the last constant must be accounted for: none may have an effect
    /// this constant does not take. Without, only those `new` reads count, and the others
    /// stay where they are.
    pub(super) fn take(
        &mut self,
        facts: &UnitFacts<'_>,
        new: &Expr,
        all: bool,
    ) -> Result<Expr, &'static str> {
        let end = self.list.len();
        // As the substituted creation evaluates it, noting the declarations it reads.
        let mut after = Vec::new();
        self.trace(facts, new, end, &mut 0, true, &mut after, 0)?;
        let mut read: BTreeSet<usize> = BTreeSet::new();
        self.reads(new, &mut read, 0)?;
        if read
            .iter()
            .filter_map(|i| self.list.get(*i))
            .any(|d| d.taken && !d.repeatable)
        {
            return Err(ORDER);
        }
        // As the statements do.
        let mut before = Vec::new();
        for i in 0..end {
            if read.contains(&i) && !self.list.get(i).is_some_and(|d| d.taken)
                || all && i >= self.fresh
            {
                let raw = self.list.get(i).map(|d| d.raw.clone());
                if let Some(raw) = raw {
                    self.trace(facts, &raw, i, &mut 0, false, &mut before, 0)?;
                }
            }
        }
        self.trace(facts, new, end, &mut 0, false, &mut before, 0)?;
        let mut inited = self.inited.clone();
        if first_inits(&before, &mut inited) != first_inits(&after, &mut self.inited.clone()) {
            return Err(ORDER);
        }
        let out = self.substituted(new)?;
        self.inited = inited;
        self.fresh = end;
        for i in read {
            if let Some(d) = self.list.get_mut(i) {
                d.taken = true;
            }
        }
        Ok(out)
    }

    /// Whether the arguments `mapped` of the constructor a delegating one calls, computed
    /// from the arguments `args` it is given, do what evaluating `args` and then the
    /// delegation does: nothing but initialise classes, those of `args` first.
    pub(super) fn delegates_in_order(
        &mut self,
        facts: &UnitFacts<'_>,
        args: &[Expr],
        mapped: &[Expr],
    ) -> bool {
        let mut inits = |list: &[Expr]| {
            let mut atoms = Vec::new();
            for a in list {
                self.trace(facts, a, 0, &mut 0, false, &mut atoms, 0).ok()?;
            }
            let atoms = first_inits(&atoms, &mut self.inited.clone());
            atoms
                .iter()
                .all(|a| matches!(a, Atom::Init(_)))
                .then_some(atoms)
        };
        let (Some(before), Some(after)) = (inits(args), inits(mapped)) else {
            return false;
        };
        after.starts_with(&before)
    }

    /// Whether no declaration a constant left where it is does anything, so that `<clinit>`
    /// may drop them all.
    pub(super) fn settled(&mut self, facts: &UnitFacts<'_>) -> bool {
        let mut atoms = Vec::new();
        for i in 0..self.list.len() {
            let raw = self.list.get(i).filter(|d| !d.taken).map(|d| d.raw.clone());
            let Some(raw) = raw else {
                continue;
            };
            if self
                .trace(facts, &raw, i, &mut 0, false, &mut atoms, 0)
                .is_err()
            {
                return false;
            }
        }
        first_inits(&atoms, &mut self.inited.clone()).is_empty()
    }

    /// The value of every local that may be read again, and the locals that may not.
    pub(super) fn later(&self) -> (BTreeMap<LocalId, Expr>, BTreeSet<LocalId>) {
        let mut again = BTreeMap::new();
        let mut once = BTreeSet::new();
        for d in &self.list {
            if d.repeatable {
                again.insert(d.local, d.value.clone());
            } else {
                once.insert(d.local);
            }
        }
        (again, once)
    }

    /// The locals whose value a constant took.
    pub(super) fn taken(&self) -> BTreeSet<LocalId> {
        self.list
            .iter()
            .filter(|d| d.taken && !d.repeatable)
            .map(|d| d.local)
            .collect()
    }

    /// The declarations `e` reads, through the values of those it reads.
    fn reads(&self, e: &Expr, out: &mut BTreeSet<usize>, depth: usize) -> Result<(), &'static str> {
        if depth > walk::WALK_DEPTH {
            return Err("code too deep to search");
        }
        let mut next: Vec<usize> = Vec::new();
        let w = walk::for_each_expr_in(e, &mut |x| {
            if let Some(i) = walk::as_local(x).and_then(|l| self.by_local.get(&l)) {
                if out.insert(*i) {
                    next.push(*i);
                }
            }
        });
        if w.truncated {
            return Err("code too deep to search");
        }
        for i in next {
            if let Some(d) = self.list.get(i) {
                self.reads(&d.raw, out, depth + 1)?;
            }
        }
        Ok(())
    }

    /// Appends the trace of evaluating `e`, part of value `of` whose steps `n` counts; with
    /// `splice`, a declared local is evaluated where it is read instead of where it is
    /// declared.
    #[allow(clippy::too_many_arguments, reason = "the state of one recursive walk")]
    fn trace(
        &mut self,
        facts: &UnitFacts<'_>,
        e: &Expr,
        of: usize,
        n: &mut u32,
        splice: bool,
        out: &mut Vec<Atom>,
        depth: usize,
    ) -> Result<(), &'static str> {
        if depth > walk::WALK_DEPTH || out.len() > MAX_NODES {
            return Err("code too deep to search");
        }
        let d = depth + 1;
        let step = |out: &mut Vec<Atom>, n: &mut u32| {
            out.push(Atom::Step { of, n: *n });
            *n += 1;
        };
        match &e.kind {
            ExprKind::Lit(_) | ExprKind::ClassLit(_) => {}
            ExprKind::Local(l) => {
                if splice {
                    if let Some(i) = self.by_local.get(l).copied() {
                        let raw = self.list.get(i).map(|x| x.raw.clone());
                        if let Some(raw) = raw {
                            self.trace(facts, &raw, i, &mut 0, true, out, d)?;
                        }
                    }
                }
            }
            ExprKind::Field { obj: None, field } => {
                let class = util::field_class(facts, *field).ok_or(NO_TRACE)?;
                if !self.init_free(facts, class) {
                    out.push(Atom::Init(class));
                }
                if !never_written_again(facts, *field) {
                    step(out, n);
                }
            }
            ExprKind::Field { obj: Some(o), .. } | ExprKind::ArrayLength(o) => {
                self.trace(facts, o, of, n, splice, out, d)?;
                step(out, n);
            }
            ExprKind::ArrayIndex { arr, idx } => {
                self.trace(facts, arr, of, n, splice, out, d)?;
                self.trace(facts, idx, of, n, splice, out, d)?;
                step(out, n);
            }
            ExprKind::Call {
                recv, target, args, ..
            } => {
                for a in recv.iter().map(|r| &**r).chain(args) {
                    self.trace(facts, a, of, n, splice, out, d)?;
                }
                if !(recv.is_none() && boxes_literal(facts, target, args)) {
                    step(out, n);
                }
            }
            ExprKind::New {
                outer: None,
                ty,
                args,
                body,
                ..
            } if body.is_none_or(|b| self.bodies.contains(&b)) => {
                let class = ty.class_id().ok_or(NO_TRACE)?;
                if !self.init_free(facts, class) {
                    out.push(Atom::Init(class));
                }
                for a in args {
                    self.trace(facts, a, of, n, splice, out, d)?;
                }
                step(out, n);
            }
            ExprKind::ArrayLit(items) => {
                for a in items {
                    self.trace(facts, a, of, n, splice, out, d)?;
                }
                step(out, n);
            }
            ExprKind::NewArray { dims, init, .. } => {
                for a in dims.iter().chain(init.iter().flatten()) {
                    self.trace(facts, a, of, n, splice, out, d)?;
                }
                step(out, n);
            }
            ExprKind::Cast { ty, e: x } => {
                self.trace(facts, x, of, n, splice, out, d)?;
                // A reference cast may throw (one the printer needs does not: the DEX has
                // none there), and a boxing one may allocate.
                let quiet = ty.is_primitive() && x.ty.is_primitive()
                    || ty.is_reference() && (e.prov.is_none() || matches!(x.ty, JType::Null));
                if !quiet {
                    step(out, n);
                }
            }
            ExprKind::Unary { op, e: x } if !op.is_increment() && x.ty.is_primitive() => {
                self.trace(facts, x, of, n, splice, out, d)?;
            }
            ExprKind::Binary { op, l, r } if !matches!(op, JBinOp::CondAnd | JBinOp::CondOr) => {
                self.trace(facts, l, of, n, splice, out, d)?;
                self.trace(facts, r, of, n, splice, out, d)?;
                let traps = matches!(op, JBinOp::Div | JBinOp::Rem)
                    && !matches!(l.ty.prim(), Some(Prim::Float | Prim::Double));
                if traps || !l.ty.is_primitive() || !r.ty.is_primitive() {
                    step(out, n);
                }
            }
            _ => return Err(NO_TRACE),
        }
        Ok(())
    }

    /// Whether initialising class `ty` runs no code of the program: a class outside it, or
    /// one that, like its superclasses, has no static initialiser.
    fn init_free(&mut self, facts: &UnitFacts<'_>, ty: TypeId) -> bool {
        if let Some(r) = self.free.get(&ty) {
            return *r;
        }
        let mut cur = Some(ty);
        let mut free = true;
        for _ in 0..64 {
            let Some(def) = cur.and_then(|t| facts.program.class(t)) else {
                cur = None;
                break;
            };
            if def
                .methods
                .iter()
                .any(|m| util::method_name(facts, m.id) == Some("<clinit>"))
            {
                free = false;
                break;
            }
            cur = def.superclass;
        }
        free &= cur.is_none();
        self.free.insert(ty, free);
        free
    }
}

/// The number of nodes of `e`.
fn size(e: &Expr) -> usize {
    let mut n = 0usize;
    walk::for_each_expr_in(e, &mut |_| n += 1);
    n
}

/// `atoms` without the initialisations of classes `inited` holds, each of which joins it.
fn first_inits(atoms: &[Atom], inited: &mut BTreeSet<TypeId>) -> Vec<Atom> {
    atoms
        .iter()
        .filter(|a| match a {
            Atom::Init(t) => inited.insert(*t),
            Atom::Step { .. } => true,
        })
        .copied()
        .collect()
}

/// Whether static field `f` reads the same once its class is initialised: it is final, or
/// no code of the program writes it (R8's and aapt's resource classes).
fn never_written_again(facts: &UnitFacts<'_>, f: dexrs_model::FieldId) -> bool {
    let p = facts.program;
    let is_final = p
        .field_decl(f)
        .is_some_and(|d| d.access.is_static() && d.access.is_final());
    is_final
        || p.field_def(f).is_some()
            && p.has_xrefs()
            && p.xref_stats().is_some_and(|s| !s.truncated)
            && p.field_writes(f).next().is_none()
            && p.handle_refs_to_field(f).is_empty()
}

/// Whether a static call of `target` with `args` boxes a literal (`Integer.valueOf(0)`, which
/// javac compiles `0` in an `Object` slot to).
fn boxes_literal(facts: &UnitFacts<'_>, target: &InvokeTarget, args: &[Expr]) -> bool {
    let (InvokeTarget::Method(m), [a]) = (target, args) else {
        return false;
    };
    let known = facts.plan.known();
    let Some(prim) = util::method_class(facts, *m).and_then(|t| known.unbox(t)) else {
        return false;
    };
    let Some(box_ty) = known.box_of(prim) else {
        return false;
    };
    let desc = format!(
        "({}){}",
        char::from(prim.descriptor()),
        facts.symbols().type_desc(box_ty)
    );
    util::method_name(facts, *m) == Some("valueOf")
        && facts
            .symbols()
            .get_method(*m)
            .is_some_and(|s| facts.symbols().proto_descriptor(s.proto) == desc)
        && matches!(util::strip_repairs(a).kind, ExprKind::Lit(_))
}
