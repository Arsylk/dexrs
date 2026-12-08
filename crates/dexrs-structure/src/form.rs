//! Step 5 and 6 of `docs/STRUCTURE.md` §2: expressions and variables.
//!
//! The region tree is walked list by list. Each instruction becomes an expression; a
//! value used once, later in the same list, is held back (pending) and inlined into its
//! use when the effect-order rule of §1 allows it ([`consume_plan`]), and otherwise
//! becomes an assignment to its variable. Constants print as literals at each use, typed
//! by that use; the repairs type inference recorded are applied at their use sites. Phis
//! become variables assigned on their incoming edges by parallel copies, sequentialised
//! with a temporary per cycle. A phi joined by two arms that only assign it becomes a
//! conditional expression.

use std::collections::{BTreeSet, HashMap};

use dexrs_ast::{
    Body, Case, CaseLabel, CatchClause, CtorKind, Expr, ExprKind, JBinOp, JString, JType, JUnOp,
    LabelId, Literal, LocalDecl, LocalId, NameHint, Provenance, Stmt,
};
use dexrs_ir::{
    BinOp, BlockId, CmpOp, Cond as IrCond, ConstValue, Def, ElemKind, FieldTarget, InstId,
    InvokeKind, InvokeTarget, Op, Terminator, UnOp, ValueId,
};
use dexrs_model::{Prim, Subtype, TypeId};
use dexrs_types::{Conversion, Type, UseAt, UseSite};

use crate::cx::{Cx, PhiCopy, Special, UseRef, op_effectful};

/// The name of the class-initialisation helper finish declares (`docs/STRUCTURE.md` §2
/// step 5).
pub(crate) const CLASS_INIT_HELPER: &str = "dexrs$init";
use crate::error::{Error, Result};
use crate::items::{Cond, Item, SCase, SClause};
use crate::wait::Waiting;

/// The deepest expression the former builds before it stores a value in a variable.
const EXPR_DEPTH: usize = 48;

/// A definition waiting for its single use: its expression and that expression's depth.
#[derive(Clone, Debug)]
struct Pending {
    expr: PExpr,
    depth: usize,
}

#[derive(Clone, Debug)]
enum PExpr {
    Expr(Expr),
    /// A `Compare` whose only use is an `If` against zero: it prints as one Java
    /// comparison there.
    Cmp {
        op: CmpOp,
        l: Expr,
        r: Expr,
        prov: Option<Provenance>,
    },
}

/// One statement list being formed.
struct List {
    /// Distinguishes the lists of one method.
    id: u64,
    pending: Waiting<Pending>,
    out: Vec<Stmt>,
}

pub(crate) struct Former<'c, 'a, 'p> {
    pub cx: &'c mut Cx<'a, 'p>,
    pub body: Body,
    var_of: HashMap<ValueId, LocalId>,
    /// The number of parameter locals at the start of the local table.
    pub params: usize,
    /// Exception values read outside their catch clause.
    pub escaping: BTreeSet<ValueId>,
    /// Their copy variables.
    escape_var: HashMap<ValueId, LocalId>,
    /// The exception values of the catch clauses being formed, innermost last.
    active: Vec<ValueId>,
    /// The lists made so far.
    lists: u64,
    /// For each object a fused `NewInstance` allocates: the list it lies in and the
    /// definitions of that list waiting before it, which must not move into the `new`
    /// (Java allocates before it evaluates the arguments).
    allocs: HashMap<ValueId, (u64, u64)>,
    /// The variable of each group of values that share one (`coalesce`).
    group_var: HashMap<u32, LocalId>,
    /// The variable of each local copy that has a group of its own.
    copy_var: HashMap<usize, LocalId>,
    /// The values read through their variables while the arms of an `if` are formed,
    /// innermost `if` last.
    read_log: Vec<Vec<ValueId>>,
    /// Where each value is used, built when a variable without a debug type is declared
    /// (`crate::view`).
    uses: Option<crate::view::UseIndex>,
}

impl<'c, 'a, 'p> Former<'c, 'a, 'p> {
    pub fn new(cx: &'c mut Cx<'a, 'p>) -> Result<Self> {
        let mut f = Self {
            cx,
            body: Body::new(),
            var_of: HashMap::new(),
            params: 0,
            escaping: BTreeSet::new(),
            escape_var: HashMap::new(),
            active: Vec::new(),
            lists: 0,
            allocs: HashMap::new(),
            group_var: HashMap::new(),
            copy_var: HashMap::new(),
            read_log: Vec::new(),
            uses: None,
        };
        let params = f.cx.ir.params.clone();
        for v in params {
            if Some(v) == f.cx.this {
                continue;
            }
            let ty = f.jtype(v);
            let mut decl = LocalDecl::param(ty);
            decl.name_hint = f.name_hint(v);
            let group = f.cx.vars.of_value(v);
            match group.and_then(|g| f.cx.vars.group(g)) {
                Some(g) => decl.values.extend(g.values.iter().copied()),
                None => decl.values.push(v),
            }
            let id = f.add_local(decl)?;
            f.var_of.insert(v, id);
            if let Some(g) = group {
                f.group_var.insert(g, id);
            }
            f.params += 1;
        }
        Ok(f)
    }

    fn add_local(&mut self, decl: LocalDecl) -> Result<LocalId> {
        self.body.add_local(decl).ok_or(Error::Malformed {
            what: "too many locals",
            block: None,
        })
    }

    fn name_hint(&self, v: ValueId) -> Option<NameHint> {
        let l = self.cx.table.owner(v)?;
        match self.cx.ir.local(l)?.name {
            dexrs_ir::VarName::Named(s) => Some(NameHint::Dex(s)),
            _ => None,
        }
    }

    fn jtype(&self, v: ValueId) -> JType {
        self.cx.conv.jtype(self.cx.ty(v))
    }

    /// The variable of value `v`, created on first use: its group's when it shares one.
    pub fn var(&mut self, v: ValueId) -> Result<LocalId> {
        if let Some(&l) = self.var_of.get(&v) {
            return Ok(l);
        }
        if let Some(g) = self.cx.vars.of_value(v) {
            let l = self.group_local(g)?;
            self.var_of.insert(v, l);
            return Ok(l);
        }
        let ty = match self.view(&[v])? {
            Some(t) => t,
            None => self.jtype(v),
        };
        let mut decl = LocalDecl::var(ty);
        decl.values.push(v);
        decl.name_hint = self.name_hint(v);
        let l = self.add_local(decl)?;
        self.var_of.insert(v, l);
        Ok(l)
    }

    /// The interface a variable of `values` is declared with when its uses all name one
    /// and nothing gives it a debug type (`crate::view`).
    fn view(&mut self, values: &[ValueId]) -> Result<Option<JType>> {
        // Only a variable of class values can take an interface type, and only in a
        // method that calls an interface method: the index of uses is built for those.
        if !values
            .iter()
            .any(|&v| matches!(self.cx.ty(v), dexrs_types::Type::Class { .. }))
        {
            return Ok(None);
        }
        if self.uses.is_none() {
            self.uses = Some(crate::view::UseIndex::new(self.cx)?);
        }
        match &self.uses {
            Some(index) if index.has_interface_calls() => {
                crate::view::interface_view(self.cx, index, values)
            }
            _ => Ok(None),
        }
    }

    /// The variable of group `g`, created on first use.
    fn group_local(&mut self, g: u32) -> Result<LocalId> {
        if let Some(&l) = self.group_var.get(&g) {
            return Ok(l);
        }
        let group = self.cx.vars.group(g).cloned().ok_or(Error::Malformed {
            what: "a variable group outside the method",
            block: None,
        })?;
        let ty = match self.view(&group.values)? {
            Some(t) => t,
            None => group.ty,
        };
        let mut decl = LocalDecl::var(ty);
        decl.values = group.values;
        decl.name_hint = group.name.map(NameHint::Dex);
        let l = self.add_local(decl)?;
        self.group_var.insert(g, l);
        Ok(l)
    }

    /// Whether storing to the variable of `v` may overwrite what a waiting definition
    /// reads: the variable holds other values too.
    fn shared(&self, v: ValueId) -> bool {
        self.cx.vars.of_value(v).is_some()
    }

    /// The variable of local copy `k` (`docs/TYPES.md` §3.1a).
    fn copy_local(&mut self, k: usize) -> Result<LocalId> {
        if let Some(g) = self.cx.vars.of_copy(k) {
            return self.group_local(g);
        }
        if let Some(&l) = self.copy_var.get(&k) {
            return Ok(l);
        }
        let c = self
            .cx
            .table
            .copies()
            .get(k)
            .cloned()
            .ok_or(Error::Malformed {
                what: "a local copy outside the method",
                block: None,
            })?;
        let ty = match &c.ty {
            Some(t) => self.cx.conv.jtype(t),
            None => self.jtype(c.value),
        };
        let mut decl = LocalDecl::var(ty);
        decl.name_hint = match self.cx.ir.local(c.local).map(|r| r.name) {
            Some(dexrs_ir::VarName::Named(s)) => Some(NameHint::Dex(s)),
            _ => None,
        };
        let l = self.add_local(decl)?;
        self.copy_var.insert(k, l);
        Ok(l)
    }

    fn prov(&self, at: dexrs_model::CodeUnit) -> Provenance {
        Provenance {
            method: self.cx.info.id,
            at,
        }
    }

    /// Forms the whole method.
    pub fn method(&mut self, items: &[Item]) -> Result<Vec<Stmt>> {
        let mut out = Vec::new();
        if let Some(i) = self.cx.ledger.hoisted_ctor {
            // The `super()` the merged classes' constructors each call, once, first.
            let op = self.cx.inst(i)?.op;
            let this = matches!(self.cx.special(i), Special::CtorCall { this: true });
            self.cx.ledger.ctor_calls += 1;
            out.push(Stmt::CtorCall {
                kind: if this {
                    CtorKind::This
                } else {
                    CtorKind::Super
                },
                outer: None,
                ctor: op_method(&op),
                args: Vec::new(),
                implicit: false,
            });
        }
        out.extend(self.list(items)?);
        Ok(out)
    }

    fn new_list(&mut self) -> List {
        self.lists += 1;
        List {
            id: self.lists,
            pending: Waiting::default(),
            out: Vec::new(),
        }
    }

    fn list(&mut self, items: &[Item]) -> Result<Vec<Stmt>> {
        let mut l = self.new_list();
        for it in items {
            self.cx.charge(1)?;
            self.item(&mut l, it)?;
            self.cx.settle()?;
        }
        self.flush_all(&mut l)?;
        Ok(l.out)
    }

    // ---- pending definitions ----

    /// Emits the pending definitions in slots `idx`, every effectful one below slot
    /// `below`, and every effectful one before the last effectful one of `idx` (none of
    /// which may be overtaken), as statements in definition order.
    fn flush_slots(&mut self, l: &mut List, idx: &[usize], below: Option<usize>) -> Result<()> {
        let mut set: BTreeSet<usize> = idx
            .iter()
            .copied()
            .filter(|&k| l.pending.get(k).is_some())
            .collect();
        let max_eff = set
            .iter()
            .copied()
            .filter(|&k| l.pending.get(k).is_some_and(|p| p.effectful))
            .max();
        let bound = below.unwrap_or(0).max(max_eff.unwrap_or(0));
        if bound > 0 {
            set.extend(l.pending.effectful_below(bound));
        }
        self.cx.charge(set.len() as u64)?;
        for k in set {
            if let Some(p) = l.pending.take(k) {
                let e = self.pexpr(l, p.data.expr)?;
                self.store(l, p.value, e)?;
            }
        }
        Ok(())
    }

    fn flush_all(&mut self, l: &mut List) -> Result<()> {
        if l.pending.is_empty() {
            return Ok(());
        }
        let all = l.pending.all();
        self.flush_slots(l, &all, None)
    }

    fn flush_effectful(&mut self, l: &mut List) -> Result<()> {
        if l.pending.is_empty() {
            return Ok(());
        }
        self.flush_slots(l, &[], Some(usize::MAX))
    }

    /// `var(v) = e;`, or `e;` for a value nothing reads.
    fn store(&mut self, l: &mut List, v: ValueId, e: Expr) -> Result<()> {
        if self.cx.val(v).uses == 0 && !self.cx.val(v).must_var {
            l.out.push(Stmt::Expr(e));
            return Ok(());
        }
        let var = self.var(v)?;
        let ty = e.ty.clone();
        l.out.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::local(var, self.local_ty(var))),
                op: None,
                value: Box::new(e),
            },
            ty,
        )));
        Ok(())
    }

    /// The declared type of local `l`, copied: the copy counts towards the budget (a
    /// read of a variable carries its type).
    fn local_ty(&self, l: LocalId) -> JType {
        let ty = self.body.local(l).map_or(JType::INT, |d| d.ty.clone());
        let work = &self.cx.conv.work;
        work.set(work.get() + crate::jtype::nodes(&ty));
        ty
    }

    /// The value of a pending expression. A comparison folded for an `If` that is
    /// needed as a value reads its operands twice: an operand with an effect is stored
    /// in a variable first (in `l`), so it is evaluated once.
    fn pexpr(&mut self, l: &mut List, p: PExpr) -> Result<Expr> {
        match p {
            PExpr::Expr(e) => Ok(e),
            PExpr::Cmp {
                op,
                l: a,
                r: b,
                prov,
            } => {
                let a = self.once(l, a)?;
                let b = self.once(l, b)?;
                Ok(Self::compare_value(op, &a, &b, prov))
            }
        }
    }

    /// `e` itself when evaluating it has no effect; otherwise a new variable assigned `e`
    /// in `l`, read in its place.
    fn once(&mut self, l: &mut List, e: Expr) -> Result<Expr> {
        if !has_effect(&e) {
            return Ok(e);
        }
        let ty = e.ty.clone();
        let tmp = self.add_local(LocalDecl::var(ty.clone()))?;
        self.assign_local(l, tmp, e);
        Ok(Expr::local(tmp, ty))
    }

    /// Whether `v` may wait for its use instead of becoming a variable.
    fn inlinable(&self, v: ValueId, def: InstId) -> bool {
        let info = self.cx.val(v);
        if info.uses != 1 || info.must_var || self.shared(v) {
            return false;
        }
        if self.cx.tier == dexrs_ast::Tier::Expression {
            return true;
        }
        // Tier 2: only `new` expressions and the arguments of `super(..)`/`this(..)`.
        matches!(self.cx.special(def), Special::NewInit(_))
            || info
                .user
                .is_some_and(|u| matches!(u, UseRef::Inst(i) if matches!(self.cx.special(i), Special::CtorCall { .. })))
    }

    /// Records the definition of `v` by `e`: pending when it can wait for its use, an
    /// assignment otherwise.
    fn define(
        &mut self,
        l: &mut List,
        v: ValueId,
        def: InstId,
        e: PExpr,
        effectful: bool,
        depth: usize,
    ) -> Result<()> {
        if self.inlinable(v, def) && depth <= EXPR_DEPTH {
            l.pending.push(v, effectful, Pending { expr: e, depth });
            return Ok(());
        }
        if effectful {
            self.flush_effectful(l)?;
        }
        let e = self.pexpr(l, e)?;
        if self.shared(v) {
            // The variable holds other values: whatever waits may read it.
            self.flush_all(l)?;
        }
        self.store(l, v, e)
    }

    /// Forms the operands of one user: decides which pending definitions it inlines,
    /// emits the definitions that must come first, and returns the operand expressions
    /// in order with their depth and whether any inlined one has an effect.
    fn user(
        &mut self,
        l: &mut List,
        ops: &[(ValueId, UseSite)],
        user_effectful: bool,
        mode: Mode,
    ) -> Result<(Vec<Operand>, bool, usize)> {
        self.user_after(l, ops, user_effectful, mode, None, None)
    }

    /// The position of value `v` among the operands of the instruction or terminator
    /// `u`, in Java's evaluation order.
    fn operand_position(&self, u: UseRef, v: ValueId) -> Option<usize> {
        match u {
            UseRef::Inst(i) => {
                let inst = self.cx.ir.inst(i)?;
                self.cx.ir.uses_of(inst).position(|x| x == v)
            }
            UseRef::Term(b) => self
                .cx
                .ir
                .block(b)?
                .term
                .uses()
                .into_iter()
                .flatten()
                .position(|x| x == v),
            UseRef::Phi(_) | UseRef::Copy(_) => None,
        }
    }

    /// The effectful definitions waiting below slot `bound` that need not become
    /// statements before the definition of `keep`, which waits too: their one use is the
    /// same as `keep`'s and reads them before it (`super(new A(), new B(new C()))`:
    /// `new A()` waits while `new B(..)` takes `new C()`).
    fn exempt_slots(&self, l: &List, bound: usize, keep: ValueId) -> BTreeSet<usize> {
        let mut out = BTreeSet::new();
        let Some(user) = self.cx.val(keep).user else {
            return out;
        };
        let Some(at) = self.operand_position(user, keep) else {
            return out;
        };
        for k in l.pending.effectful_below(bound) {
            let Some(p) = l.pending.get(k) else { continue };
            let info = self.cx.val(p.value);
            if info.uses == 1
                && info.user == Some(user)
                && self.operand_position(user, p.value).is_some_and(|x| x < at)
            {
                out.insert(k);
            }
        }
        out
    }

    /// [`Self::user`] for a user that must not take an effectful definition waiting in
    /// `l` from before definition number `after` (the arguments of a `new` computed
    /// before its allocation): those become statements first.
    fn user_after(
        &mut self,
        l: &mut List,
        ops: &[(ValueId, UseSite)],
        user_effectful: bool,
        mode: Mode,
        after: Option<u64>,
        keep: Option<ValueId>,
    ) -> Result<(Vec<Operand>, bool, usize)> {
        let vals: Vec<ValueId> = ops.iter().map(|o| o.0).collect();
        self.cx.charge(vals.len() as u64)?;
        let plan = l.pending.plan(&vals, user_effectful);
        let mut consume = plan.consume;
        let mut flush: Vec<usize> = Vec::new();
        if mode != Mode::Inline {
            // Keep only what the mode allows; the rest of the operands become variables.
            consume.retain(|&k| {
                let ok = mode == Mode::Pure && l.pending.get(k).is_some_and(|p| !p.effectful);
                if !ok {
                    flush.push(k);
                }
                ok
            });
        }
        if let Some(after) = after {
            consume.retain(|&k| {
                let ok = l
                    .pending
                    .get(k)
                    .is_none_or(|p| !p.effectful || p.seq >= after);
                if !ok {
                    flush.push(k);
                }
                ok
            });
        }
        // Operands that are pending but not consumed must be stored before the user.
        let consumed: BTreeSet<usize> = consume.iter().copied().collect();
        for &k in &plan.operands {
            if !consumed.contains(&k) {
                flush.push(k);
            }
        }
        // Take the consumed definitions out first; flushing then emits the rest.
        self.cx.charge(consume.len() as u64)?;
        let mut taken: HashMap<ValueId, Pending> = HashMap::new();
        let mut any_eff = false;
        for &k in &consume {
            if let Some(p) = l.pending.take(k) {
                any_eff |= p.effectful;
                taken.insert(p.value, p.data);
            }
        }
        let below = match (plan.flush_below, keep) {
            (Some(bound), Some(k)) => {
                let exempt = self.exempt_slots(l, bound, k);
                self.cx.charge(exempt.len() as u64 + 1)?;
                if exempt.is_empty() {
                    Some(bound)
                } else {
                    flush.extend(
                        l.pending
                            .effectful_below(bound)
                            .into_iter()
                            .filter(|k| !exempt.contains(k)),
                    );
                    None
                }
            }
            (b, _) => b,
        };
        self.flush_slots(l, &flush, below)?;
        let mut depth = 0;
        let mut out = Vec::with_capacity(ops.len());
        for &(v, site) in ops {
            if let Some(p) = taken.remove(&v) {
                depth = depth.max(p.depth);
                out.push(Operand::Pending(Box::new(p.expr), site));
            } else {
                out.push(Operand::Value(v, site));
            }
        }
        Ok((out, any_eff, depth))
    }

    /// The expression of an operand at its use site, with the repair recorded there.
    fn operand(&mut self, o: Operand) -> Result<Expr> {
        let (e, site) = self.operand_expr(o)?;
        Ok(self.repair(e, site))
    }

    /// The expression of an operand and its use site, without the repair recorded there.
    fn operand_expr(&mut self, o: Operand) -> Result<(Expr, UseSite)> {
        Ok(match o {
            Operand::Pending(p, site) => match *p {
                PExpr::Expr(e) => (e, site),
                // Only the `If` the comparison was folded for consumes it; any other user
                // reads it as a value, with operands that have no effect.
                PExpr::Cmp { op, l, r, prov } => {
                    if has_effect(&l) || has_effect(&r) {
                        return Err(Error::Malformed {
                            what: "a folded comparison with effects used as a value",
                            block: None,
                        });
                    }
                    (Self::compare_value(op, &l, &r, prov), site)
                }
            },
            Operand::Value(v, site) => (self.value_expr(v, site)?, site),
        })
    }

    fn operands(&mut self, ops: Vec<Operand>) -> Result<Vec<Expr>> {
        ops.into_iter().map(|o| self.operand(o)).collect()
    }

    /// The expression that reads value `v` at `site`: a literal for a constant, `this`,
    /// or its variable.
    fn value_expr(&mut self, v: ValueId, site: UseSite) -> Result<Expr> {
        let value = self.cx.ir.value(v).ok_or(Error::Malformed {
            what: "a value id outside the method",
            block: None,
        })?;
        if let Def::Inst(i) = value.def {
            let inst = self.cx.inst(i)?;
            if self.cx.vars.is_const_var(v) {
                let l = self.var(v)?;
                return Ok(Expr::local(l, self.local_ty(l)));
            }
            if let Op::Const { value: cv, .. } = inst.op {
                let ty = self
                    .cx
                    .table
                    .const_use(site)
                    .cloned()
                    .unwrap_or_else(|| self.cx.ty(v).clone());
                self.cx.ledger.head(i);
                let mut e = self.literal(cv, &ty)?;
                e.prov = Some(self.prov(inst.at));
                return Ok(e);
            }
            if self.cx.special(i) == Special::Transparent {
                // An unprinted erasure cast reads its operand's variable when it has one.
                if let Some(&l) = self.var_of.get(&v) {
                    return Ok(Expr::local(l, self.local_ty(l)));
                }
            }
        }
        if Some(v) == self.cx.this {
            return Ok(Expr::synth(ExprKind::This, self.jtype(v)));
        }
        if self.escaping.contains(&v) && !self.active.contains(&v) {
            let l = self.escape_var(v)?;
            return Ok(Expr::local(l, self.local_ty(l)));
        }
        if let Some(log) = self.read_log.last_mut() {
            log.push(v);
        }
        let l = self.var(v)?;
        Ok(Expr::local(l, self.local_ty(l)))
    }

    fn escape_var(&mut self, v: ValueId) -> Result<LocalId> {
        if let Some(&l) = self.escape_var.get(&v) {
            return Ok(l);
        }
        let mut decl = LocalDecl::var(self.jtype(v));
        decl.name_hint = self.name_hint(v);
        let l = self.add_local(decl)?;
        self.escape_var.insert(v, l);
        Ok(l)
    }

    fn literal(&self, cv: ConstValue, ty: &Type) -> Result<Expr> {
        let jt = self.cx.conv.jtype(ty);
        Ok(match cv {
            ConstValue::I32(x) => {
                let lit = match ty {
                    Type::Prim(Prim::Boolean) => Some(Literal::Bool(x != 0)),
                    Type::Prim(Prim::Byte) => i8::try_from(x).ok().map(Literal::Byte),
                    Type::Prim(Prim::Short) => i16::try_from(x).ok().map(Literal::Short),
                    Type::Prim(Prim::Char) => u16::try_from(x).ok().map(Literal::Char),
                    Type::Prim(Prim::Float) => Some(Literal::Float(x as u32)),
                    Type::Prim(Prim::Int) => Some(Literal::Int(x)),
                    Type::Null | Type::Class { .. } | Type::Array(_) | Type::TypeVar(_)
                        if x == 0 =>
                    {
                        Some(Literal::Null)
                    }
                    _ => None,
                };
                match lit {
                    Some(lit) => Expr::lit(lit, jt),
                    None if jt.is_primitive() && !matches!(ty, Type::Prim(Prim::Boolean)) => {
                        // A value that does not fit its use: an int with a cast.
                        Expr::synth(
                            ExprKind::Cast {
                                ty: jt.clone(),
                                e: Box::new(Expr::lit(Literal::Int(x), JType::INT)),
                            },
                            jt,
                        )
                    }
                    None => Expr::lit(Literal::Int(x), JType::INT),
                }
            }
            ConstValue::I64(x) => match ty {
                Type::Prim(Prim::Double) => Expr::lit(Literal::Double(x as u64), JType::DOUBLE),
                _ => Expr::lit(Literal::Long(x), JType::LONG),
            },
            ConstValue::String(s) => {
                let sym = self.cx.symbols();
                let js = sym
                    .get_string_mutf8(s)
                    .and_then(JString::from_mutf8)
                    .unwrap_or_else(|| JString::from(sym.get_string(s).unwrap_or("")));
                Expr::lit(Literal::Str(js), jt)
            }
            // A string the deobfuscation stage folded: its UTF-16 code units, lone
            // surrogates kept (`docs/DEOBF.md` §2.2).
            ConstValue::Text(t) => {
                let units = self.cx.ir.text(t).ok_or(Error::Malformed {
                    what: "a text outside the method",
                    block: None,
                })?;
                Expr::lit(Literal::Str(JString::from_utf16(units.to_vec())), jt)
            }
            ConstValue::Class(t) => Expr::synth(ExprKind::ClassLit(self.named(t)?), jt),
            ConstValue::MethodHandle(h) => Expr::synth(ExprKind::MethodHandleConst(h), jt),
            ConstValue::MethodType(p) => Expr::synth(ExprKind::MethodTypeConst(p), jt),
        })
    }

    /// The literal of a constant read through a variable of source type `jt`.
    fn literal_as(&self, cv: ConstValue, jt: &JType) -> Result<Expr> {
        let ty = match jt {
            JType::Prim(p) => Type::Prim(*p),
            _ => Type::Null,
        };
        let mut e = self.literal(cv, &ty)?;
        if !jt.is_primitive() {
            e.ty = jt.clone();
        }
        Ok(e)
    }

    /// The source type of a type the code tests, casts to, allocates or names: never a
    /// stand-in (`docs/STRUCTURE.md` §1, the output is never wrong).
    fn named(&self, t: dexrs_model::TypeId) -> Result<JType> {
        self.cx
            .conv
            .named_type_id(t)
            .ok_or(Error::UnnamedType { ty: t })
    }

    /// Applies the repair recorded at `site` (`docs/TYPES.md` §4).
    fn repair(&self, e: Expr, site: UseSite) -> Expr {
        let Some(r) = self.cx.table.repair_at(site) else {
            return e;
        };
        match &r.conversion {
            Conversion::Cast(t) => {
                let ty = self.cx.conv.jtype(t);
                Expr::synth(
                    ExprKind::Cast {
                        ty: ty.clone(),
                        e: Box::new(e),
                    },
                    ty,
                )
            }
            Conversion::BoolToInt => bool_to_int(e),
            Conversion::BoolToNarrow(p) => {
                let i = bool_to_int(e);
                Expr::synth(
                    ExprKind::Cast {
                        ty: JType::Prim(*p),
                        e: Box::new(i),
                    },
                    JType::Prim(*p),
                )
            }
            Conversion::IntToBool => Expr::synth(
                ExprKind::Binary {
                    op: JBinOp::Ne,
                    l: Box::new(e),
                    r: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                },
                JType::BOOLEAN,
            ),
            Conversion::Narrow(p) => Expr::synth(
                ExprKind::Cast {
                    ty: JType::Prim(*p),
                    e: Box::new(e),
                },
                JType::Prim(*p),
            ),
        }
    }

    // ---- items ----

    fn item(&mut self, l: &mut List, it: &Item) -> Result<()> {
        match it {
            Item::Block(b) => self.block(l, *b),
            Item::EntryCopies(b) => {
                let copies = self.cx.exception_copies(*b)?;
                self.copies(l, &copies)
            }
            Item::Copies(e) => {
                let mut copies = self.cx.edge_copies(*e)?;
                self.cx.ledger.copy(e.from, e.idx);
                copies.retain(|c| !self.held_by_local_copy(e.from, c));
                self.copies(l, &copies)
            }
            Item::If { cond, then, else_ } => self.if_item(l, cond, then, else_),
            Item::Switch {
                block,
                label,
                cases,
            } => self.switch(l, *block, *label, cases),
            Item::Loop { label, body } => {
                self.flush_all(l)?;
                let body = self.list(body)?;
                l.out.push(Stmt::While {
                    cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
                    body,
                    label: Some(LabelId(*label)),
                });
                Ok(())
            }
            Item::Labeled { label, body } => {
                self.flush_all(l)?;
                let body = self.list(body)?;
                l.out.push(Stmt::Labeled {
                    label: LabelId(*label),
                    stmt: Box::new(Stmt::Nested(body)),
                });
                Ok(())
            }
            Item::Try {
                body,
                clauses,
                finally,
                null_guard,
            } => self.try_item(l, body, clauses, finally.as_deref(), *null_guard),
            Item::Sync { enter, lock, body } => {
                let site = UseSite {
                    at: UseAt::Inst(*enter),
                    slot: 0,
                };
                let (ops, _, _) = self.user(l, &[(*lock, site)], true, Mode::Inline)?;
                let mut es = self.operands(ops)?;
                self.flush_all(l)?;
                let lock = es.pop().ok_or(Error::Malformed {
                    what: "a synchronized statement without a lock",
                    block: None,
                })?;
                let body = self.list(body)?;
                l.out.push(Stmt::Synchronized { lock, body });
                Ok(())
            }
            Item::Break(x) => {
                self.flush_all(l)?;
                l.out.push(Stmt::Break(Some(LabelId(*x))));
                Ok(())
            }
            Item::Continue(x) => {
                self.flush_all(l)?;
                l.out.push(Stmt::Continue(Some(LabelId(*x))));
                Ok(())
            }
            Item::Return(b) => self.ret(l, *b),
            Item::Throw(b) => self.throw(l, *b),
        }
    }

    fn block(&mut self, l: &mut List, b: BlockId) -> Result<()> {
        self.cx.ledger.occur(b);
        let insts: Vec<InstId> = self.cx.block(b)?.insts.clone();
        let copies = self.cx.vars.copy_at.get(&b).cloned().unwrap_or_default();
        let mut next = 0;
        // A `synchronized` statement inside the block (`monitor-enter` and `monitor-exit`
        // with nothing that can throw between them): its body's statements.
        let mut sync: Option<(Expr, InstId, List)> = None;
        for (k, i) in insts.into_iter().enumerate() {
            while let Some(&(at, c)) = copies.get(next).filter(|&&(at, _)| at <= k) {
                let _ = at;
                match &mut sync {
                    Some((_, _, inner)) => self.local_copy(inner, c)?,
                    None => self.local_copy(l, c)?,
                }
                next += 1;
            }
            self.cx.charge(1)?;
            if let Some(&exit) = self.cx.inline_sync.get(&i) {
                let Op::MonitorEnter { obj } = self.cx.inst(i)?.op else {
                    return Err(Error::Malformed {
                        what: "a synchronized statement without its monitor-enter",
                        block: Some(b),
                    });
                };
                let site = UseSite {
                    at: UseAt::Inst(i),
                    slot: 0,
                };
                let (ops, _, _) = self.user(l, &[(obj, site)], true, Mode::Inline)?;
                let lock = self.operands(ops)?.pop().ok_or(Error::Malformed {
                    what: "a synchronized statement without a lock",
                    block: Some(b),
                })?;
                self.flush_all(l)?;
                sync = Some((lock, exit, self.new_list()));
                continue;
            }
            if sync.as_ref().is_some_and(|s| s.1 == i) {
                if let Some((lock, _, mut inner)) = sync.take() {
                    self.flush_all(&mut inner)?;
                    l.out.push(Stmt::Synchronized {
                        lock,
                        body: inner.out,
                    });
                }
                continue;
            }
            match &mut sync {
                Some((_, _, inner)) => self.inst(inner, i)?,
                None => self.inst(l, i)?,
            }
            self.cx.settle()?;
        }
        if sync.is_some() {
            return Err(Error::Malformed {
                what: "a synchronized statement without its monitor-exit",
                block: Some(b),
            });
        }
        for &(_, c) in copies.get(next..).unwrap_or(&[]) {
            self.local_copy(l, c)?;
        }
        Ok(())
    }

    /// The local copy `k` (`docs/TYPES.md` §3.1a): the local's variable takes the value it
    /// binds, at the point it binds it.
    /// Whether phi copy `c` on an edge out of block `b` assigns its variable the value a
    /// local copy of `b` (`docs/TYPES.md` §3.1a) assigned it last, nothing of `b` after
    /// that copy writing the variable: `int last = start; .. last = start;` before a loop
    /// whose phi `last` starts from `start`. The copy is left out; it would only repeat
    /// the assignment (and hide a `for` loop's initialiser from the idioms).
    fn held_by_local_copy(&self, from: BlockId, pc: &PhiCopy) -> bool {
        let vars = &self.cx.vars;
        let Some(group) = vars.of_value(pc.dst) else {
            return false;
        };
        if vars.of_value(pc.src) == Some(group) {
            return false;
        }
        let ir = self.cx.ir;
        let konst = ir
            .value(pc.src)
            .and_then(|v| v.def.inst())
            .and_then(|i| ir.inst(i))
            .is_some_and(|i| matches!(i.op, Op::Const { .. }));
        if konst {
            return false;
        }
        let Some(list) = vars.copy_at.get(&from) else {
            return false;
        };
        let Some(&(at, which)) = list
            .iter()
            .rev()
            .find(|&&(_, which)| vars.of_copy(which) == Some(group))
        else {
            return false;
        };
        let Some(copy) = self.cx.table.copies().get(which) else {
            return false;
        };
        // The local copy prints (`Self::local_copy`): a name of its own, another variable
        // than its value's.
        let name = |l: dexrs_ir::LocalRangeId| match ir.local(l).map(|r| r.name) {
            Some(dexrs_ir::VarName::Named(id)) => Some(id),
            _ => None,
        };
        let own = name(copy.local);
        if copy.value != pc.src
            || own.is_none()
            || self.cx.table.owner(copy.value).and_then(name) == own
            || vars.of_value(copy.value) == Some(group)
        {
            return false;
        }
        // Nothing of the block writes the variable after the local copy.
        ir.block(from).is_some_and(|blk| {
            blk.insts.iter().skip(at).all(|&i| {
                ir.inst(i)
                    .and_then(|x| x.op.dst())
                    .is_none_or(|d| vars.of_value(d) != Some(group))
            })
        })
    }

    fn local_copy(&mut self, l: &mut List, k: usize) -> Result<()> {
        let Some(c) = self.cx.table.copies().get(k).cloned() else {
            return Ok(());
        };
        // A range of the owner's own name is the owner's variable under that name (d8
        // splits a parameter's range at handlers): nothing to copy.
        let name = |l: dexrs_ir::LocalRangeId| match self.cx.ir.local(l).map(|r| r.name) {
            Some(dexrs_ir::VarName::Named(s)) => Some(s),
            _ => None,
        };
        let own = name(c.local);
        // A range without a name shows nothing; one of the owner's own name is the
        // owner's variable under that name (d8 splits a parameter's range at handlers).
        if own.is_none() || self.cx.table.owner(c.value).and_then(name) == own {
            return Ok(());
        }
        if self
            .cx
            .vars
            .of_copy(k)
            .is_some_and(|g| self.cx.vars.of_value(c.value) == Some(g))
        {
            return Ok(());
        }
        self.cx.charge(1)?;
        let var = self.copy_local(k)?;
        let ty = self.local_ty(var);
        let konst = match self.cx.ir.value(c.value).map(|v| v.def) {
            Some(Def::Inst(i)) => match self.cx.inst(i)?.op {
                Op::Const { value, .. } if !self.cx.vars.is_const_var(c.value) => Some(value),
                _ => None,
            },
            _ => None,
        };
        let e = if let Some(cv) = konst {
            // A literal of its own: the constant's uses are counted without it.
            self.literal_as(cv, &ty)?
        } else {
            let site = UseSite {
                at: UseAt::Inst(InstId(u32::MAX)),
                slot: k as u32,
            };
            let (ops, _, _) = self.user(l, &[(c.value, site)], false, Mode::Inline)?;
            let mut es = self.operands(ops)?;
            es.pop().ok_or(Error::Malformed {
                what: "a local copy without its value",
                block: None,
            })?
        };
        // A statement: what waits with an effect comes first, and so does whatever may
        // read the variable it assigns.
        self.flush_effectful(l)?;
        if self.cx.vars.of_copy(k).is_some() {
            self.flush_all(l)?;
        }
        let e = if assignable(&e.ty, &ty, self.cx.program) {
            e
        } else {
            Expr::synth(
                ExprKind::Cast {
                    ty: ty.clone(),
                    e: Box::new(e),
                },
                ty,
            )
        };
        self.assign_local(l, var, e);
        Ok(())
    }

    fn sites(i: InstId, vals: &[ValueId]) -> Vec<(ValueId, UseSite)> {
        vals.iter()
            .enumerate()
            .map(|(k, &v)| {
                (
                    v,
                    UseSite {
                        at: UseAt::Inst(i),
                        slot: k as u32,
                    },
                )
            })
            .collect()
    }

    fn inst(&mut self, l: &mut List, i: InstId) -> Result<()> {
        let inst = *self.cx.inst(i)?;
        if self.cx.removed(i) && self.cx.special(i) != Special::Transparent {
            if let Op::NewInstance { dst, .. } = inst.op {
                // The allocation's place: what waits from before it stays out of the
                // `new` formed at the <init>.
                self.allocs.insert(dst, (l.id, l.pending.next_seq()));
            }
            return Ok(());
        }
        let op = inst.op;
        match op {
            Op::Const { dst, value } if self.cx.vars.is_const_var(dst) => {
                let var = self.var(dst)?;
                let ty = self.local_ty(var);
                let mut e = self.literal_as(value, &ty)?;
                e.prov = Some(self.prov(inst.at));
                self.cx.ledger.head(i);
                self.flush_all(l)?;
                self.assign_local(l, var, e);
                return Ok(());
            }
            Op::Phi { .. } | Op::Exception { .. } | Op::Const { .. } => return Ok(()),
            _ => {}
        }
        let prov = Some(self.prov(inst.at));
        let all: Vec<ValueId> = self.cx.ir.uses_of(&inst).collect();
        let effectful = op_effectful(self.cx.ir, &op);
        match self.cx.special(i) {
            Special::Transparent => {
                let Op::CheckCast { dst, .. } = op else {
                    return Ok(());
                };
                let ops = Self::sites(i, &all);
                let (ops, eff, depth) = self.user(l, &ops, false, Mode::Inline)?;
                let mut es = self.operands(ops)?;
                let e = es.pop().ok_or(Error::Malformed {
                    what: "a cast without an operand",
                    block: Some(inst.block),
                })?;
                let mut e = e;
                e.ty = self.jtype(dst);
                return self.define(l, dst, i, PExpr::Expr(e), eff, depth);
            }
            Special::NewInit(v) => {
                let ops = Self::sites(i, &all);
                let ops: Vec<_> = ops.into_iter().skip(1).collect();
                let waits = self.inlinable(v, i);
                let after = self
                    .allocs
                    .get(&v)
                    .filter(|&&(list, _)| list == l.id)
                    .map(|&(_, seq)| seq);
                let keep = waits.then_some(v);
                let (ops, _, depth) =
                    self.user_after(l, &ops, !waits, Mode::Inline, after, keep)?;
                let args = self.operands(ops)?;
                let (ty, ctor) = self.new_target(v, &op)?;
                self.cx.ledger.head(i);
                let e = Expr::new(
                    ExprKind::New {
                        outer: None,
                        ty,
                        ctor,
                        args,
                        body: None,
                    },
                    self.jtype(v),
                    prov,
                );
                return self.define(l, v, i, PExpr::Expr(e), true, depth + 1);
            }
            Special::ClassInit => return self.class_init(l, i, &op, prov),
            Special::CtorCall { this } => {
                let ops = Self::sites(i, &all);
                let ops: Vec<_> = ops.into_iter().skip(1).collect();
                let (ops, _, _) = self.user(l, &ops, true, Mode::Inline)?;
                let args = self.operands(ops)?;
                self.flush_effectful(l)?;
                self.cx.ledger.ctor_calls += 1;
                l.out.push(Stmt::CtorCall {
                    kind: if this {
                        CtorKind::This
                    } else {
                        CtorKind::Super
                    },
                    outer: None,
                    ctor: op_method(&op),
                    args,
                    implicit: false,
                });
                return Ok(());
            }
            Special::None => {}
        }
        match op {
            Op::MonitorEnter { obj } | Op::MonitorExit { obj } => {
                let ops = Self::sites(i, &[obj]);
                let (ops, _, _) = self.user(l, &ops, true, Mode::Inline)?;
                let mut es = self.operands(ops)?;
                self.flush_effectful(l)?;
                let obj = es.pop().ok_or(Error::Malformed {
                    what: "a monitor operation without an object",
                    block: Some(inst.block),
                })?;
                self.cx.ledger.monitors += 1;
                l.out.push(Stmt::Monitor {
                    enter: matches!(op, Op::MonitorEnter { .. }),
                    obj,
                });
                return Ok(());
            }
            Op::FillArrayData { array, data } => return self.fill(l, i, array, data, prov),
            Op::Compare {
                dst,
                op: cmp,
                lhs,
                rhs,
            } => {
                let as_cond = self.compare_feeds_if(dst);
                let ops = Self::sites(i, &[lhs, rhs]);
                let mode = if as_cond {
                    Mode::Inline
                } else {
                    Mode::NoInline
                };
                let (ops, eff, depth) = self.user(l, &ops, false, mode)?;
                let mut es = self.operands(ops)?;
                let r = es
                    .pop()
                    .unwrap_or_else(|| Expr::lit(Literal::Int(0), JType::INT));
                let lft = es
                    .pop()
                    .unwrap_or_else(|| Expr::lit(Literal::Int(0), JType::INT));
                self.cx.ledger.head(i);
                let pe = if as_cond {
                    PExpr::Cmp {
                        op: cmp,
                        l: lft,
                        r,
                        prov,
                    }
                } else {
                    PExpr::Expr(Self::compare_value(cmp, &lft, &r, prov))
                };
                return self.define(l, dst, i, pe, eff, depth + 2);
            }
            _ => {}
        }
        let ops = Self::sites(i, &all);
        // A definition that waits for its use moves its effect there, after whatever is
        // still pending; one that is stored now must come after them.
        let waits = op.dst().is_some_and(|v| self.inlinable(v, i));
        let keep = op.dst().filter(|_| waits);
        let (ops, eff, depth) =
            self.user_after(l, &ops, effectful && !waits, Mode::Inline, None, keep)?;
        let es = self.operands(ops)?;
        self.cx.ledger.head(i);
        let any_eff = eff || effectful;
        if let Some(dst) = op.dst() {
            let ty = self.jtype(dst);
            let e = self.value_op(i, &op, es, ty, prov)?;
            self.define(l, dst, i, PExpr::Expr(e), any_eff, depth + 1)
        } else {
            let e = self.effect_op(&op, es, prov)?;
            self.flush_effectful(l)?;
            l.out.push(Stmt::Expr(e));
            Ok(())
        }
    }

    /// `dexrs$init(X.class);` for a `NewInstance` of `X` with no `<init>` whose value
    /// nothing reads ([`Special::ClassInit`]): a call of the class-initialisation helper
    /// that finish declares in the class whose code holds it (`docs/STRUCTURE.md` §2
    /// step 5). The call carries the allocation's provenance, so it stands for the
    /// instruction; the class literal is synthesised. Like the allocation it is an effect,
    /// placed after whatever effect waits before it.
    fn class_init(
        &mut self,
        l: &mut List,
        i: InstId,
        op: &Op,
        prov: Option<Provenance>,
    ) -> Result<()> {
        let Op::NewInstance { ty, .. } = *op else {
            return Err(Error::Malformed {
                what: "a class initialisation that is no allocation",
                block: None,
            });
        };
        let class = self.named(ty)?;
        let Some(class_ty) = self.cx.symbols().lookup_type("Ljava/lang/Class;") else {
            return Err(Error::Uninitialised {
                inst: i,
                why: "a NewInstance without its <init>",
            });
        };
        let literal = Expr::synth(
            ExprKind::ClassLit(class.clone()),
            JType::Class {
                ty: class_ty,
                args: vec![dexrs_ast::JTypeArg::Type(class)],
                outer: None,
            },
        );
        self.flush_effectful(l)?;
        self.cx.ledger.head(i);
        l.out.push(Stmt::Expr(Expr::new(
            ExprKind::SynthCall {
                class: self.cx.info.class,
                name: CLASS_INIT_HELPER.into(),
                recv: None,
                type_args: Vec::new(),
                args: vec![literal],
            },
            JType::VOID,
            prov,
        )));
        Ok(())
    }

    fn compare_feeds_if(&self, v: ValueId) -> bool {
        let info = self.cx.val(v);
        if info.uses != 1 || self.cx.tier != dexrs_ast::Tier::Expression || self.shared(v) {
            return false;
        }
        match info.user {
            Some(UseRef::Term(b)) => self.cx.ir.block(b).is_some_and(
                |blk| matches!(blk.term, Terminator::If { lhs, rhs: None, .. } if lhs == v),
            ),
            _ => false,
        }
    }

    fn new_target(&self, v: ValueId, op: &Op) -> Result<(JType, Option<dexrs_model::MethodId>)> {
        let ctor = op_method(op);
        let class = match self.cx.ir.value(v).map(|x| x.def) {
            Some(Def::Inst(n)) => match self.cx.inst(n)?.op {
                Op::NewInstance { ty, .. } => Some(ty),
                _ => None,
            },
            _ => None,
        };
        let ty = class.map_or_else(|| self.jtype(v), JType::class);
        Ok((ty, ctor))
    }

    /// The expression of a value-producing operation.
    fn value_op(
        &mut self,
        i: InstId,
        op: &Op,
        mut es: Vec<Expr>,
        ty: JType,
        prov: Option<Provenance>,
    ) -> Result<Expr> {
        let bad = Error::Malformed {
            what: "an instruction with too few operands",
            block: None,
        };
        let kind = match *op {
            Op::Unary { op: u, .. } => {
                let e = es.pop().ok_or(bad)?;
                unary(u, e)
            }
            Op::Binary { op: b, .. } => {
                let r = es.pop().ok_or(bad.clone())?;
                let lft = es.pop().ok_or(bad)?;
                binary(b, lft, r)
            }
            Op::InstanceOf { ty: t, .. } => ExprKind::InstanceOf {
                e: Box::new(es.pop().ok_or(bad)?),
                ty: self.named(t)?,
            },
            Op::CheckCast { ty: t, .. } => {
                let target = match self.cx.table.erasure_cast(i) {
                    Some(c) if c.printed => self.cx.conv.jtype(&c.ty),
                    _ => self.named(t)?,
                };
                ExprKind::Cast {
                    ty: target,
                    e: Box::new(es.pop().ok_or(bad)?),
                }
            }
            Op::ArrayLength { .. } => ExprKind::ArrayLength(Box::new(es.pop().ok_or(bad)?)),
            Op::NewInstance { ty: t, .. } => {
                // Fusion failed only for objects used before their <init>, which the
                // setup rejects; print the allocation as a raw `new` without arguments.
                ExprKind::New {
                    outer: None,
                    ty: JType::class(t),
                    ctor: None,
                    args: Vec::new(),
                    body: None,
                }
            }
            Op::NewArray { ty: t, .. } => ExprKind::NewArray {
                ty: self.named(t)?,
                dims: vec![es.pop().ok_or(bad)?],
                init: None,
            },
            Op::FilledNewArray { ty: t, .. } => ExprKind::NewArray {
                ty: self.named(t)?,
                dims: Vec::new(),
                init: Some(es),
            },
            Op::ArrayGet { .. } => {
                let idx = es.pop().ok_or(bad.clone())?;
                let arr = es.pop().ok_or(bad)?;
                ExprKind::ArrayIndex {
                    arr: Box::new(arr),
                    idx: Box::new(idx),
                }
            }
            Op::InstanceGet { field, .. } => ExprKind::Field {
                obj: Some(Box::new(es.pop().ok_or(bad)?)),
                field,
            },
            Op::StaticGet {
                field: FieldTarget::Field(field),
                ..
            } => ExprKind::Field { obj: None, field },
            // A framework static field without a `FieldId` (`docs/DEOBF.md` §2.2).
            Op::StaticGet {
                field: FieldTarget::Extern(x),
                ..
            } => {
                let e = self.cx.ir.extern_field(x).ok_or(Error::Malformed {
                    what: "an extern field outside the method",
                    block: None,
                })?;
                ExprKind::ExternField {
                    class: e.class,
                    name: e.name.clone(),
                    descriptor: e.descriptor.clone(),
                }
            }
            Op::Invoke { kind, target, .. } => self.call(kind, target, es)?,
            _ => {
                return Err(Error::Malformed {
                    what: "an operation without a value form",
                    block: None,
                });
            }
        };
        Ok(Expr::new(kind, ty, prov))
    }

    /// The statement expression of an operation without a result.
    fn effect_op(&mut self, op: &Op, mut es: Vec<Expr>, prov: Option<Provenance>) -> Result<Expr> {
        let bad = Error::Malformed {
            what: "an instruction with too few operands",
            block: None,
        };
        let assign = |target: Expr, value: Expr| {
            let ty = target.ty.clone();
            Expr::new(
                ExprKind::Assign {
                    target: Box::new(target),
                    op: None,
                    value: Box::new(value),
                },
                ty,
                prov,
            )
        };
        Ok(match *op {
            Op::ArrayPut { kind, .. } => {
                let value = es.pop().ok_or(bad.clone())?;
                let idx = es.pop().ok_or(bad.clone())?;
                let arr = es.pop().ok_or(bad)?;
                let ety = arr
                    .ty
                    .component()
                    .cloned()
                    .unwrap_or_else(|| elem_type(kind, &value.ty));
                assign(
                    Expr::synth(
                        ExprKind::ArrayIndex {
                            arr: Box::new(arr),
                            idx: Box::new(idx),
                        },
                        ety,
                    ),
                    value,
                )
            }
            Op::InstancePut { field, .. } => {
                let value = es.pop().ok_or(bad.clone())?;
                let obj = es.pop().ok_or(bad)?;
                let fty = self.field_type(field);
                assign(
                    Expr::synth(
                        ExprKind::Field {
                            obj: Some(Box::new(obj)),
                            field,
                        },
                        fty,
                    ),
                    value,
                )
            }
            Op::StaticPut { field, .. } => {
                let value = es.pop().ok_or(bad)?;
                let fty = self.field_type(field);
                assign(
                    Expr::synth(ExprKind::Field { obj: None, field }, fty),
                    value,
                )
            }
            Op::Invoke { kind, target, .. } => {
                let ty = self.return_type(target);
                Expr::new(self.call(kind, target, es)?, ty, prov)
            }
            Op::FilledNewArray { ty, .. } => {
                let t = self.named(ty)?;
                Expr::new(
                    ExprKind::NewArray {
                        ty: t.clone(),
                        dims: Vec::new(),
                        init: Some(es),
                    },
                    t,
                    prov,
                )
            }
            _ => {
                return Err(Error::Malformed {
                    what: "an operation without a statement form",
                    block: None,
                });
            }
        })
    }

    fn field_type(&self, f: dexrs_model::FieldId) -> JType {
        self.cx
            .symbols()
            .get_field(f)
            .map_or(JType::INT, |s| self.cx.conv.of_type_id(s.ty))
    }

    fn return_type(&self, target: InvokeTarget) -> JType {
        let s = self.cx.symbols();
        match target {
            InvokeTarget::Method(m) => s
                .get_method(m)
                .and_then(|m| s.get_proto(m.proto))
                .map_or(JType::VOID, |p| self.cx.conv.of_type_id(p.ret)),
            InvokeTarget::Polymorphic { proto, .. } => s
                .get_proto(proto)
                .map_or(JType::VOID, |p| self.cx.conv.of_type_id(p.ret)),
            InvokeTarget::CallSite(_) => JType::VOID,
            // The descriptor's result, which the program need not intern: a primitive array
            // needs no id; a class the program does not intern is an `Object` here (an
            // array of them an `Object` array), the erasure the call's value is used by.
            InvokeTarget::Extern(x) => {
                let ret = self
                    .cx
                    .ir
                    .extern_method(x)
                    .and_then(|e| e.descriptor_parts().map(|(_, r)| r.to_owned()));
                match ret.as_deref() {
                    None => JType::VOID,
                    Some(r) => self.cx.conv.of_descriptor_text(r),
                }
            }
        }
    }

    /// The expression of an invoke: a call (an [`ExprKind::ExternCall`] for an `Extern`
    /// target, `docs/DEOBF.md` §2.2) or the raw call site of an `invoke-custom`.
    fn call(&self, kind: InvokeKind, target: InvokeTarget, mut es: Vec<Expr>) -> Result<ExprKind> {
        if let InvokeTarget::CallSite(site) = target {
            return Ok(ExprKind::CallSite { site, args: es });
        }
        let recv = match kind {
            InvokeKind::Static | InvokeKind::Custom => None,
            _ => {
                let recv = if es.is_empty() {
                    None
                } else {
                    Some(es.remove(0))
                };
                // `super.m()` is an invoke-super on `this`. On any other object (Kotlin's
                // `DefaultImpls` bridges call it from a static method) Java has no form:
                // the call keeps its real receiver, which `dexrs_ast::verify` rejects.
                match recv {
                    Some(r) if kind == InvokeKind::Super && matches!(r.kind, ExprKind::This) => {
                        Some(Expr::synth(ExprKind::Super, r.ty))
                    }
                    other => other,
                }
            }
        };
        if let InvokeTarget::Extern(x) = target {
            let e = self.cx.ir.extern_method(x).ok_or(Error::Malformed {
                what: "an extern outside the method",
                block: None,
            })?;
            return Ok(ExprKind::ExternCall {
                class: e.class,
                name: e.name.clone(),
                descriptor: e.descriptor.clone(),
                kind,
                recv: recv.map(Box::new),
                args: es,
                type_args: Vec::new(),
            });
        }
        Ok(ExprKind::Call {
            recv: recv.map(Box::new),
            target,
            kind,
            type_args: Vec::new(),
            args: es,
        })
    }

    /// `arr[k] = element;` for each element of a `fill-array-data` payload.
    fn fill(
        &mut self,
        l: &mut List,
        i: InstId,
        array: ValueId,
        data: dexrs_ir::ArrayDataId,
        prov: Option<Provenance>,
    ) -> Result<()> {
        self.flush_all(l)?;
        let payload = self.cx.ir.array_data_at(data).cloned().unwrap_or_default();
        let arr_ty = self.jtype(array);
        let elem = arr_ty.component().cloned().unwrap_or(JType::INT);
        let n = payload.len();
        let site = UseSite {
            at: UseAt::Inst(i),
            slot: 0,
        };
        for k in 0..n {
            self.cx.charge(1)?;
            let raw = payload.value(k).unwrap_or(0);
            let width = payload.element_width;
            let lit = element_literal(raw, width, &elem).ok_or(Error::Malformed {
                what: "a fill-array-data payload whose width does not match the array's element type",
                block: self.cx.ir.inst(i).map(|x| x.block),
            })?;
            let arr = self.value_expr(array, site)?;
            let idx = Expr::lit(Literal::Int(k as i32), JType::INT);
            l.out.push(Stmt::Expr(Expr::new(
                ExprKind::Assign {
                    target: Box::new(Expr::synth(
                        ExprKind::ArrayIndex {
                            arr: Box::new(arr),
                            idx: Box::new(idx),
                        },
                        elem.clone(),
                    )),
                    op: None,
                    value: Box::new(Expr::lit(lit, elem.clone())),
                },
                elem.clone(),
                prov,
            )));
        }
        self.cx.ledger.heads_n(i, n as u32);
        Ok(())
    }

    fn compare_value(op: CmpOp, l: &Expr, r: &Expr, prov: Option<Provenance>) -> Expr {
        let int = |x: i32| Expr::lit(Literal::Int(x), JType::INT);
        let bin = |o: JBinOp, a: &Expr, b: &Expr| {
            Expr::synth(
                ExprKind::Binary {
                    op: o,
                    l: Box::new(a.clone()),
                    r: Box::new(b.clone()),
                },
                JType::BOOLEAN,
            )
        };
        let cond = |c: Expr, t: Expr, e: Expr| {
            Expr::synth(
                ExprKind::Cond {
                    c: Box::new(c),
                    t: Box::new(t),
                    e: Box::new(e),
                },
                JType::INT,
            )
        };
        // The second copies of the operands carry no provenance: each instruction is
        // counted once.
        let l2 = strip_prov(l.clone());
        let r2 = strip_prov(r.clone());
        let mut e = match op {
            CmpOp::CmplFloat | CmpOp::CmplDouble => cond(
                bin(JBinOp::Gt, l, r),
                int(1),
                cond(bin(JBinOp::Eq, &l2, &r2), int(0), int(-1)),
            ),
            CmpOp::CmpgFloat | CmpOp::CmpgDouble | CmpOp::CmpLong => cond(
                bin(JBinOp::Lt, l, r),
                int(-1),
                cond(bin(JBinOp::Eq, &l2, &r2), int(0), int(1)),
            ),
        };
        e.prov = prov;
        e
    }

    // ---- control items ----

    #[allow(
        clippy::many_single_char_names,
        reason = "condition, then, else, expressions"
    )]
    fn if_item(&mut self, l: &mut List, cond: &Cond, then: &[Item], else_: &[Item]) -> Result<()> {
        let c = self.condition(l, cond)?;
        // The arms are formed first: what they read of this list's waiting definitions
        // becomes a statement before the `if`. A conditional expression leaves the rest
        // waiting (the effect-order rule then applies to it as to any definition); an `if`
        // statement takes their effects first.
        self.read_log.push(Vec::new());
        let t = self.list(then);
        let e = self.list(else_);
        let log = self.read_log.pop().unwrap_or_default();
        let (t, e) = (t?, e?);
        let need: Vec<usize> = log.iter().filter_map(|&v| l.pending.slot(v)).collect();
        self.cx.charge(log.len() as u64)?;
        if let Some(parent) = self.read_log.last_mut() {
            parent.extend(log);
        }
        self.flush_slots(l, &need, None)?;
        let tern = self.ternary(&t, &e);
        if tern.is_none() {
            self.flush_all(l)?;
        }
        if let Some((phi, var, te, ee)) = tern {
            let eff = has_effect(&c) || has_effect(&te) || has_effect(&ee);
            let depth = expr_depth(&c).max(expr_depth(&te)).max(expr_depth(&ee)) + 1;
            let ty = self.local_ty(var);
            let e = Expr::synth(
                ExprKind::Cond {
                    c: Box::new(c),
                    t: Box::new(te),
                    e: Box::new(ee),
                },
                ty,
            );
            let Some(phi) = phi else {
                self.flush_all(l)?;
                self.assign_local(l, var, e);
                return Ok(());
            };
            let def = match self.cx.ir.value(phi).map(|v| v.def) {
                Some(Def::Phi(i) | Def::Inst(i)) => i,
                _ => InstId(u32::MAX),
            };
            if self.inlinable(phi, def) && self.phi_preds(phi) == 2 && depth <= EXPR_DEPTH {
                l.pending.push(
                    phi,
                    eff,
                    Pending {
                        expr: PExpr::Expr(e),
                        depth,
                    },
                );
            } else {
                if eff {
                    self.flush_effectful(l)?;
                }
                self.flush_all(l)?;
                self.store(l, phi, e)?;
            }
            return Ok(());
        }
        l.out.push(Stmt::If {
            cond: c,
            then: t,
            else_: e,
        });
        Ok(())
    }

    fn phi_preds(&self, phi: ValueId) -> usize {
        if let Some(&n) = self.cx.shared_inits.get(&phi) {
            return n as usize;
        }
        match self.cx.ir.value(phi).map(|v| v.def) {
            Some(Def::Phi(i)) => self
                .cx
                .ir
                .inst(i)
                .and_then(|inst| self.cx.ir.block(inst.block))
                .map_or(0, |b| b.preds.len()),
            _ => 0,
        }
    }

    /// Two arms that each only assign one variable, a phi's or one several values share:
    /// `(phi, var, then, else)`, the phi when the variable holds that phi alone.
    fn ternary(&self, t: &[Stmt], e: &[Stmt]) -> Option<(Option<ValueId>, LocalId, Expr, Expr)> {
        let one = |s: &[Stmt]| -> Option<(LocalId, Expr)> {
            let [
                Stmt::Expr(Expr {
                    kind:
                        ExprKind::Assign {
                            target,
                            op: None,
                            value,
                        },
                    ..
                }),
            ] = s
            else {
                return None;
            };
            let ExprKind::Local(v) = target.kind else {
                return None;
            };
            Some((v, (**value).clone()))
        };
        let (a, te) = one(t)?;
        let (b, ee) = one(e)?;
        if a != b {
            return None;
        }
        let decl = self.body.local(a)?;
        let single = match decl.values.as_slice() {
            [phi] => (matches!(self.cx.ir.value(*phi).map(|v| v.def), Some(Def::Phi(_)))
                || self.cx.shared_inits.contains_key(phi))
            .then_some(*phi),
            _ => None,
        };
        // A variable several values share is assigned the conditional as it stands.
        if single.is_none() && decl.values.len() < 2 && decl.role == dexrs_ast::LocalRole::Var {
            return None;
        }
        Some((single, a, te, ee))
    }

    /// The expression of a branch condition.
    fn condition(&mut self, l: &mut List, cond: &Cond) -> Result<Expr> {
        let mut blocks = Vec::new();
        cond.blocks(&mut blocks);
        if blocks.len() > 1 {
            // Values the absorbed blocks read from this list must be stored first: those
            // blocks are evaluated conditionally.
            let mut need: Vec<usize> = Vec::new();
            for &(b, absorbed) in &blocks {
                if !absorbed {
                    continue;
                }
                for v in self.reads_of(b)? {
                    if let Some(k) = l.pending.slot(v) {
                        need.push(k);
                    }
                }
            }
            self.flush_slots(l, &need, None)?;
        }
        self.cond_expr(l, cond, blocks.len() > 1)
    }

    /// The values block `b` reads that it does not define.
    fn reads_of(&self, b: BlockId) -> Result<Vec<ValueId>> {
        let mut defined = BTreeSet::new();
        let mut out = Vec::new();
        for (_, inst) in self.cx.ir.insts_of(b) {
            for u in self.cx.ir.uses_of(inst) {
                if !defined.contains(&u) {
                    out.push(u);
                }
            }
            if let Some(d) = inst.op.dst() {
                defined.insert(d);
            }
        }
        for u in self.cx.block(b)?.term.uses().into_iter().flatten() {
            if !defined.contains(&u) {
                out.push(u);
            }
        }
        Ok(out)
    }

    #[allow(clippy::many_single_char_names, reason = "terms of a condition")]
    fn cond_expr(&mut self, l: &mut List, cond: &Cond, compound: bool) -> Result<Expr> {
        match cond {
            Cond::Term {
                block,
                negate: neg,
                absorbed,
            } => {
                let e = if *absorbed {
                    let mut own = self.new_list();
                    self.block(&mut own, *block)?;
                    if !own.out.is_empty() {
                        return Err(Error::Incomplete {
                            what: format!("{block}: an absorbed condition block left statements"),
                        });
                    }
                    let e = self.if_term(&mut own, *block, false)?;
                    if !own.pending.is_empty() || !own.out.is_empty() {
                        return Err(Error::Incomplete {
                            what: format!("{block}: an absorbed condition block left values"),
                        });
                    }
                    self.cx.ledger.absorbed.push(*block);
                    e
                } else {
                    self.if_term(l, *block, compound)?
                };
                Ok(if *neg { negate(e) } else { e })
            }
            Cond::And(a, b) => {
                let x = self.cond_expr(l, a, compound)?;
                let y = self.cond_expr(l, b, compound)?;
                Ok(and(x, y))
            }
            Cond::Not(a) => {
                let x = self.cond_expr(l, a, compound)?;
                Ok(negate(x))
            }
        }
    }

    /// The comparison of block `b`'s `If`.
    fn if_term(&mut self, l: &mut List, b: BlockId, compound: bool) -> Result<Expr> {
        let blk = self.cx.block(b)?;
        let Terminator::If { cond, lhs, rhs, .. } = blk.term else {
            return Err(Error::Malformed {
                what: "a condition on a block without an If",
                block: Some(b),
            });
        };
        let site = |slot| UseSite {
            at: UseAt::Term(b),
            slot,
        };
        let prov = blk.term_at.map(|at| self.prov(at));
        let mut ops = vec![(lhs, site(0))];
        if let Some(r) = rhs {
            ops.push((r, site(1)));
        }
        let (ops, _, _) = self.user(l, &ops, compound, Mode::Inline)?;
        let mut it = ops.into_iter();
        let lhs_op = it.next();
        let rhs_op = it.next();
        // A float, double or long comparison folded into the test.
        if let (Some(Operand::Pending(p, _)), None) = (&lhs_op, &rhs_op) {
            if let PExpr::Cmp {
                op,
                l: a,
                r: c,
                prov: cp,
            } = &**p
            {
                let mut e = cmp_cond(*op, cond, a, c);
                e.prov = *cp;
                return Ok(e);
            }
        }
        let _ = prov;
        let lhs_ty = self.operand_type(lhs, site(0));
        let le = match lhs_op {
            Some(o) => self.operand(o)?,
            None => {
                return Err(Error::Malformed {
                    what: "an If without operands",
                    block: Some(b),
                });
            }
        };
        let re = match rhs_op {
            Some(o) => Some(self.operand(o)?),
            None => None,
        };
        Ok(test(cond, le, re, &lhs_ty))
    }

    /// The type a use site reads: the constant's use type or the value's type, after a
    /// repair's conversion.
    fn operand_type(&self, v: ValueId, site: UseSite) -> Type {
        if let Some(r) = self.cx.table.repair_at(site) {
            match &r.conversion {
                Conversion::Cast(t) => return t.clone(),
                Conversion::BoolToInt => return Type::Prim(Prim::Int),
                Conversion::BoolToNarrow(p) | Conversion::Narrow(p) => return Type::Prim(*p),
                Conversion::IntToBool => return Type::Prim(Prim::Boolean),
            }
        }
        self.cx
            .table
            .const_use(site)
            .cloned()
            .unwrap_or_else(|| self.cx.ty(v).clone())
    }

    fn switch(&mut self, l: &mut List, b: BlockId, label: u32, cases: &[SCase]) -> Result<()> {
        let blk = self.cx.block(b)?;
        let Terminator::Switch { key, .. } = blk.term else {
            return Err(Error::Malformed {
                what: "a switch item on a block without a switch",
                block: Some(b),
            });
        };
        let site = UseSite {
            at: UseAt::Term(b),
            slot: 0,
        };
        let key_ty = self.operand_type(key, site);
        let (ops, _, _) = self.user(l, &[(key, site)], false, Mode::Inline)?;
        let mut es = self.operands(ops)?;
        self.flush_all(l)?;
        let mut subject = es.pop().ok_or(Error::Malformed {
            what: "a switch without a key",
            block: Some(b),
        })?;
        let fits = |k: i32| match key_ty {
            Type::Prim(Prim::Byte) => i8::try_from(k).is_ok(),
            Type::Prim(Prim::Short) => i16::try_from(k).is_ok(),
            Type::Prim(Prim::Char) => u16::try_from(k).is_ok(),
            _ => true,
        };
        let char_keys = matches!(key_ty, Type::Prim(Prim::Char));
        let all_fit = cases.iter().all(|c| c.keys.iter().all(|&k| fits(k)));
        if !all_fit
            || !matches!(
                key_ty,
                Type::Prim(Prim::Int | Prim::Byte | Prim::Short | Prim::Char)
            )
        {
            subject = Expr::synth(
                ExprKind::Cast {
                    ty: JType::INT,
                    e: Box::new(subject),
                },
                JType::INT,
            );
        }
        let mut out_cases = Vec::new();
        for c in cases {
            let body = self.list(&c.body)?;
            let labels = c
                .keys
                .iter()
                .map(|&k| {
                    CaseLabel::Lit(match u16::try_from(k) {
                        Ok(ch) if char_keys && all_fit => Literal::Char(ch),
                        _ => Literal::Int(k),
                    })
                })
                .collect();
            out_cases.push(Case {
                labels,
                is_default: c.is_default,
                body,
            });
        }
        l.out.push(Stmt::Labeled {
            label: LabelId(label),
            stmt: Box::new(Stmt::Switch {
                subject,
                cases: out_cases,
            }),
        });
        Ok(())
    }

    fn try_item(
        &mut self,
        l: &mut List,
        body: &[Item],
        clauses: &[SClause],
        finally: Option<&[Item]>,
        null_guard: Option<(InstId, ValueId)>,
    ) -> Result<()> {
        let mut body = if let (
            Some((g_enter, g_lock)),
            [
                Item::Sync {
                    enter,
                    lock,
                    body: sync_body,
                },
            ],
        ) = (null_guard, body)
        {
            if *enter == g_enter && *lock == g_lock {
                let site = UseSite {
                    at: UseAt::Inst(*enter),
                    slot: 0,
                };
                let (ops, _, _) = self.user(l, &[(*lock, site)], true, Mode::Inline)?;
                let mut es = self.operands(ops)?;
                self.flush_all(l)?;
                let lock_expr = es.pop().ok_or(Error::Malformed {
                    what: "a synchronized statement without a lock",
                    block: None,
                })?;
                let lock_read = if matches!(lock_expr.kind, ExprKind::Local(_) | ExprKind::This) {
                    lock_expr
                } else {
                    let ty = if matches!(lock_expr.ty, JType::Null) {
                        self.cx.conv.object_type()
                    } else {
                        lock_expr.ty.clone()
                    };
                    // An assignment, which finish turns into the declaration.
                    let tmp = self.add_local(LocalDecl::var(ty.clone()))?;
                    l.out.push(Stmt::Expr(Expr::synth(
                        ExprKind::Assign {
                            target: Box::new(Expr::local(tmp, ty.clone())),
                            op: None,
                            value: Box::new(lock_expr),
                        },
                        ty.clone(),
                    )));
                    Expr::local(tmp, ty)
                };
                l.out.push(Stmt::If {
                    cond: Expr::synth(
                        ExprKind::Binary {
                            op: JBinOp::Eq,
                            l: Box::new(lock_read.clone()),
                            r: Box::new(Expr::lit(Literal::Null, JType::Null)),
                        },
                        JType::BOOLEAN,
                    ),
                    then: vec![Stmt::Throw(Expr::lit(Literal::Null, JType::Null))],
                    else_: Vec::new(),
                });
                let sync_stmts = self.list(sync_body)?;
                vec![Stmt::Synchronized {
                    lock: lock_read,
                    body: sync_stmts,
                }]
            } else {
                self.flush_all(l)?;
                self.list(body)?
            }
        } else {
            self.flush_all(l)?;
            self.list(body)?
        };
        let mut catches = Vec::new();
        for c in clauses {
            let ex = self.cx.exception_value(c.handler).ok_or(Error::Malformed {
                what: "a handler without an Exception",
                block: Some(c.handler),
            })?;
            let param = self.var(ex)?;
            let mut types = Vec::new();
            for t in &c.types {
                match t {
                    Some(t) => types.push(JType::class(*t)),
                    None => match self.cx.throwable {
                        Some(th) => types.push(JType::class(th)),
                        None => {
                            return Err(Error::Malformed {
                                what: "a catch-all without java.lang.Throwable interned",
                                block: Some(c.handler),
                            });
                        }
                    },
                }
            }
            self.active.push(ex);
            let stmts = self.list(&c.body);
            self.active.pop();
            let mut stmts = stmts?;
            if self.escaping.contains(&ex) {
                // Reads outside the clause go through a copy; the parameter itself stays
                // the clause's (`docs/STRUCTURE.md` §2 step 1).
                let copy = self.escape_var(ex)?;
                let ty = self.local_ty(copy);
                let read = Expr::local(param, self.local_ty(param));
                stmts.insert(
                    0,
                    Stmt::Expr(Expr::synth(
                        ExprKind::Assign {
                            target: Box::new(Expr::local(copy, ty.clone())),
                            op: None,
                            value: Box::new(read),
                        },
                        ty,
                    )),
                );
            }
            catches.push(CatchClause {
                types,
                param,
                body: stmts,
            });
        }
        let finally = match finally {
            Some(f) => Some(self.list(f)?),
            None => None,
        };
        // `try { try { B } catch (..) { C } } finally { F }` is
        // `try { B } catch (..) { C } finally { F }` (JLS §14.20.2).
        if finally.is_some() && catches.is_empty() {
            if let [
                Stmt::Try {
                    resources,
                    catches: inner,
                    finally: None,
                    ..
                },
            ] = body.as_mut_slice()
            {
                if resources.is_empty() && !inner.is_empty() {
                    catches = std::mem::take(inner);
                    if let Some(Stmt::Try { body: b, .. }) = body.pop() {
                        body = b;
                    }
                }
            }
        }
        l.out.push(Stmt::Try {
            resources: Vec::new(),
            body,
            catches,
            finally,
        });
        Ok(())
    }

    fn ret(&mut self, l: &mut List, b: BlockId) -> Result<()> {
        let blk = self.cx.block(b)?;
        let Terminator::Return(v) = blk.term else {
            return Ok(());
        };
        if let Some(v) = v {
            let site = UseSite {
                at: UseAt::Term(b),
                slot: 0,
            };
            let (ops, _, _) = self.user(l, &[(v, site)], true, Mode::Inline)?;
            let mut es = self.operands(ops)?;
            self.flush_all(l)?;
            l.out.push(Stmt::Return(es.pop()));
        } else {
            self.flush_all(l)?;
            l.out.push(Stmt::Return(None));
        }
        Ok(())
    }

    fn throw(&mut self, l: &mut List, b: BlockId) -> Result<()> {
        let blk = self.cx.block(b)?;
        let Terminator::Throw(v) = blk.term else {
            return Ok(());
        };
        let site = UseSite {
            at: UseAt::Term(b),
            slot: 0,
        };
        let (mut ops, _, _) = self.user(l, &[(v, site)], true, Mode::Inline)?;
        let operand = ops.pop().ok_or(Error::Malformed {
            what: "a throw without a value",
            block: Some(b),
        })?;
        let thrown = self.throw_operand(operand, v)?;
        self.flush_all(l)?;
        l.out.push(Stmt::Throw(thrown));
        Ok(())
    }

    /// The operand of a `throw`. javac checks what a `throw` raises by its operand's static
    /// type (JLS §11.2.2), so a cast the types repair to the use type `Throwable` would make
    /// an unchecked exception a checked `Throwable` (a debug local of a wider type, such as
    /// R8's stale `Object` one, binds the value). Where the types repair the operand with a
    /// cast, the expression is thrown as it is when its own static type is a subclass of
    /// `Throwable` (an allocation, a cast, a variable declared so), and is otherwise cast to
    /// the value's own class ([`Self::thrown_class`]); without a class of its own the repair
    /// stays. A catch parameter keeps the cast to its caught class: `check_types` reads its
    /// type from its variable, which the types may have widened.
    fn throw_operand(&mut self, operand: Operand, v: ValueId) -> Result<Expr> {
        let (mut thrown, site) = self.operand_expr(operand)?;
        let cast = matches!(
            self.cx.table.repair_at(site).map(|r| &r.conversion),
            Some(Conversion::Cast(_))
        );
        let Some(throwable) = self.cx.throwable.filter(|_| cast) else {
            return Ok(self.repair(thrown, site));
        };
        let static_class = match &thrown.kind {
            ExprKind::New {
                ty: JType::Class { ty, .. },
                ..
            }
            | ExprKind::Cast {
                ty: JType::Class { ty, .. },
                ..
            } => Some(*ty),
            ExprKind::Local(local) => match self.local_ty(*local) {
                JType::Class { ty, .. } => Some(ty),
                _ => None,
            },
            _ => None,
        };
        if let Some(class) =
            static_class.filter(|&c| self.cx.program.is_subtype(c, throwable) == Subtype::Yes)
        {
            if matches!(thrown.kind, ExprKind::New { .. } | ExprKind::Cast { .. }) {
                thrown.ty = JType::class(class);
            }
            return Ok(thrown);
        }
        let Some(own) = self.thrown_class(v)? else {
            return Ok(self.repair(thrown, site));
        };
        let ty = JType::class(own);
        Ok(Expr::synth(
            ExprKind::Cast {
                ty: ty.clone(),
                e: Box::new(thrown),
            },
            ty,
        ))
    }

    /// The class of the thrown value `v` as its definitions give it: the class allocated,
    /// a cast's target, a call's or a field's declared class, a handler's caught class
    /// (`Throwable` for a catch-all), and for a phi the nearest common superclass of its
    /// arguments' classes. `None` when a definition gives no class, or the class is not
    /// one the program proves a subclass of `Throwable`.
    fn thrown_class(&mut self, v: ValueId) -> Result<Option<TypeId>> {
        let Some(throwable) = self.cx.throwable else {
            return Ok(None);
        };
        let ir = self.cx.ir;
        let symbols = self.cx.symbols();
        let mut seen: BTreeSet<ValueId> = BTreeSet::from([v]);
        let mut work = vec![v];
        let mut acc: Option<TypeId> = None;
        while let Some(x) = work.pop() {
            self.cx.charge(1)?;
            let Some(i) = ir.value(x).and_then(|d| d.def.inst()) else {
                return Ok(None);
            };
            let op = self.cx.inst(i)?.op;
            let class = match op {
                Op::Phi { args, .. } => {
                    for &a in ir.operands_of(args) {
                        if seen.insert(a) {
                            work.push(a);
                        }
                    }
                    continue;
                }
                Op::NewInstance { ty, .. } | Op::CheckCast { ty, .. } => Some(ty),
                Op::Invoke {
                    target: InvokeTarget::Method(m),
                    dst: Some(_),
                    ..
                } => symbols
                    .get_method(m)
                    .and_then(|sym| symbols.get_proto(sym.proto))
                    .map(|pr| pr.ret),
                Op::InstanceGet { field, .. }
                | Op::StaticGet {
                    field: FieldTarget::Field(field),
                    ..
                } => symbols.get_field(field).map(|f| f.ty),
                Op::StaticGet {
                    field: FieldTarget::Extern(x),
                    ..
                } => self
                    .cx
                    .ir
                    .extern_field(x)
                    .and_then(|e| symbols.lookup_type(&e.descriptor)),
                Op::Exception { .. } => self.caught_class(self.cx.inst(i)?.block, throwable)?,
                _ => None,
            };
            let Some(c) = class.filter(|&c| symbols.is_class(c)) else {
                return Ok(None);
            };
            acc = match acc {
                None => Some(c),
                Some(a) => self.common_superclass(a, c)?,
            };
            if acc.is_none() {
                return Ok(None);
            }
        }
        Ok(acc.filter(|&c| self.cx.program.is_subtype(c, throwable) == Subtype::Yes))
    }

    /// The class handler block `h` catches: its catch edges' one type, `Throwable` when
    /// one of them catches everything, the nearest common superclass when they differ.
    fn caught_class(&mut self, h: BlockId, throwable: TypeId) -> Result<Option<TypeId>> {
        let mut acc: Option<TypeId> = None;
        let preds = &self.cx.block(h)?.preds;
        self.cx.charge(preds.len() as u64 + 1)?;
        for p in preds {
            let dexrs_ir::EdgeKind::Catch(t) = p.edge else {
                continue;
            };
            let c = t.unwrap_or(throwable);
            acc = match acc {
                None => Some(c),
                Some(a) if a == c => Some(a),
                Some(a) => self.common_superclass(a, c)?,
            };
            if acc.is_none() {
                return Ok(None);
            }
        }
        Ok(acc)
    }

    /// The nearest class that is `a` or a superclass of it and also `b` or a superclass
    /// of `b`; `None` when the program does not know both chains to a common class.
    fn common_superclass(&mut self, a: TypeId, b: TypeId) -> Result<Option<TypeId>> {
        if a == b {
            return Ok(Some(a));
        }
        let program = self.cx.program;
        let mut above_a: BTreeSet<TypeId> = BTreeSet::from([a]);
        for s in program.superclass_chain(a) {
            self.cx.charge(1)?;
            above_a.insert(s);
        }
        if above_a.contains(&b) {
            return Ok(Some(b));
        }
        for s in program.superclass_chain(b) {
            self.cx.charge(1)?;
            if above_a.contains(&s) {
                return Ok(Some(s));
            }
        }
        Ok(None)
    }

    /// A parallel copy: the phis' variables take the sources at once. Sources read
    /// before any variable they read is written; a cycle goes through a temporary.
    fn copies(&mut self, l: &mut List, copies: &[PhiCopy]) -> Result<()> {
        let copies: Vec<PhiCopy> = copies
            .iter()
            .copied()
            .filter(|c| !self.cx.vars.same(c.src, c.dst))
            .collect();
        if copies.is_empty() {
            return Ok(());
        }
        let ops: Vec<(ValueId, UseSite)> = copies
            .iter()
            .map(|c| {
                (
                    c.src,
                    UseSite {
                        at: UseAt::Inst(c.phi),
                        slot: c.slot,
                    },
                )
            })
            .collect();
        let mode = if copies.len() == 1 {
            Mode::Inline
        } else {
            Mode::Pure
        };
        let (ops, _, _) = self.user(l, &ops, false, mode)?;
        let srcs = self.operands(ops)?;
        // Everything still pending reads values the copies may overwrite: store it first.
        self.flush_all(l)?;
        let mut work: Vec<(LocalId, Expr)> = Vec::new();
        for (c, e) in copies.iter().zip(srcs) {
            let dst = self.var(c.dst)?;
            work.push((dst, e));
        }
        while !work.is_empty() {
            self.cx.charge(work.len() as u64)?;
            let ready = (0..work.len()).find(|&k| {
                let Some((d, _)) = work.get(k) else {
                    return false;
                };
                !work
                    .iter()
                    .enumerate()
                    .any(|(j, (_, e))| j != k && reads(e, *d))
            });
            if let Some(k) = ready {
                let (d, e) = work.remove(k);
                self.assign_local(l, d, e);
            } else {
                // A cycle: save the first destination and read the copy instead.
                let Some(&(d, _)) = work.first() else { break };
                let ty = self.local_ty(d);
                let tmp = self.add_local(LocalDecl::var(ty.clone()))?;
                self.assign_local(l, tmp, Expr::local(d, ty));
                for (_, e) in &mut work {
                    replace_local(e, d, tmp);
                }
            }
        }
        Ok(())
    }

    fn assign_local(&mut self, l: &mut List, d: LocalId, e: Expr) {
        let ty = self.local_ty(d);
        l.out.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::local(d, ty.clone())),
                op: None,
                value: Box::new(e),
            },
            ty,
        )));
    }
}

/// How a user may take its pending operands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// By the effect-order rule.
    Inline,
    /// Only pure ones (the order of the user's parts may change).
    Pure,
    /// None (the user reads its operands twice).
    NoInline,
}

enum Operand {
    Pending(Box<PExpr>, UseSite),
    Value(ValueId, UseSite),
}

/// Whether a value of source type `from` may be assigned to a variable of type `to`
/// without a cast: the same type, a primitive Java widens without a conversion, the null
/// type, or a class the program proves a subtype.
fn assignable(from: &JType, to: &JType, program: &dexrs_model::Program<'_>) -> bool {
    if from == to {
        return true;
    }
    match (from, to) {
        (JType::Prim(a), JType::Prim(b)) => matches!(
            (a, b),
            (Prim::Byte, Prim::Short | Prim::Int) | (Prim::Short | Prim::Char, Prim::Int)
        ),
        (JType::Null, t) => !t.is_primitive(),
        (JType::Class { ty: a, .. }, JType::Class { ty: b, .. }) => {
            program.is_subtype(*a, *b) == dexrs_model::Subtype::Yes
        }
        (JType::Array(_), JType::Class { ty, .. }) => program
            .symbols()
            .lookup_type("Ljava/lang/Object;")
            .is_some_and(|o| o == *ty),
        _ => false,
    }
}

fn op_method(op: &Op) -> Option<dexrs_model::MethodId> {
    match *op {
        Op::Invoke { target, .. } => target.method(),
        _ => None,
    }
}

fn strip_prov(mut e: Expr) -> Expr {
    strip_all(&mut e);
    e
}

fn strip_all(e: &mut Expr) {
    e.prov = None;
    e.for_each_child_mut(strip_all);
}

fn bool_to_int(e: Expr) -> Expr {
    Expr::synth(
        ExprKind::Cond {
            c: Box::new(e),
            t: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
            e: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
        },
        JType::INT,
    )
}

fn unary(u: UnOp, e: Expr) -> ExprKind {
    match u {
        UnOp::NegInt | UnOp::NegLong | UnOp::NegFloat | UnOp::NegDouble => ExprKind::Unary {
            op: JUnOp::Neg,
            e: Box::new(e),
        },
        UnOp::NotInt | UnOp::NotLong => ExprKind::Unary {
            op: JUnOp::BitNot,
            e: Box::new(e),
        },
        conv => ExprKind::Cast {
            ty: JType::Prim(conv.result()),
            e: Box::new(e),
        },
    }
}

fn binary(b: BinOp, l: Expr, r: Expr) -> ExprKind {
    let op = match b {
        BinOp::Add => JBinOp::Add,
        BinOp::Sub => JBinOp::Sub,
        BinOp::Mul => JBinOp::Mul,
        BinOp::Div => JBinOp::Div,
        BinOp::Rem => JBinOp::Rem,
        BinOp::And => JBinOp::And,
        BinOp::Or => JBinOp::Or,
        BinOp::Xor => JBinOp::Xor,
        BinOp::Shl => JBinOp::Shl,
        BinOp::Shr => JBinOp::Shr,
        BinOp::Ushr => JBinOp::Ushr,
    };
    ExprKind::Binary {
        op,
        l: Box::new(l),
        r: Box::new(r),
    }
}

fn elem_type(kind: ElemKind, value: &JType) -> JType {
    match kind {
        ElemKind::Boolean => JType::BOOLEAN,
        ElemKind::Byte => JType::BYTE,
        ElemKind::Char => JType::CHAR,
        ElemKind::Short => JType::SHORT,
        _ => value.clone(),
    }
}

/// The literal of one `fill-array-data` element: the payload's raw bits read as the
/// array's element type. The payload width must be that type's width (the verifier
/// requires it); otherwise, or when the element type is unknown, the bits have no single
/// meaning (four bytes are an `int` or a `float`, eight a `long` or a `double`) and the
/// method is not structured.
pub(crate) fn element_literal(raw: u64, width: u16, elem: &JType) -> Option<Literal> {
    let p = elem.prim()?;
    let expected = match p {
        Prim::Boolean | Prim::Byte => 1,
        Prim::Char | Prim::Short => 2,
        Prim::Int | Prim::Float => 4,
        Prim::Long | Prim::Double => 8,
        Prim::Void => return None,
    };
    if width != expected {
        return None;
    }
    Some(match p {
        Prim::Boolean => Literal::Bool(raw != 0),
        Prim::Byte => Literal::Byte(raw as u8 as i8),
        Prim::Char => Literal::Char(raw as u16),
        Prim::Short => Literal::Short(raw as u16 as i16),
        Prim::Int => Literal::Int(raw as u32 as i32),
        Prim::Float => Literal::Float(raw as u32),
        Prim::Long => Literal::Long(raw as i64),
        Prim::Double | Prim::Void => Literal::Double(raw),
    })
}

fn jcmp(c: IrCond) -> JBinOp {
    match c {
        IrCond::Eq => JBinOp::Eq,
        IrCond::Ne => JBinOp::Ne,
        IrCond::Lt => JBinOp::Lt,
        IrCond::Ge => JBinOp::Ge,
        IrCond::Gt => JBinOp::Gt,
        IrCond::Le => JBinOp::Le,
    }
}

fn binop(op: JBinOp, l: Expr, r: Expr, ty: JType) -> Expr {
    Expr::synth(
        ExprKind::Binary {
            op,
            l: Box::new(l),
            r: Box::new(r),
        },
        ty,
    )
}

/// The Java comparison a `Compare` against zero means, keeping NaN's result
/// (`docs/STRUCTURE.md` §2 step 5).
fn cmp_cond(op: CmpOp, c: IrCond, a: &Expr, b: &Expr) -> Expr {
    let cmp = |o: JBinOp| binop(o, a.clone(), b.clone(), JType::BOOLEAN);
    let not = |e: Expr| {
        Expr::synth(
            ExprKind::Unary {
                op: JUnOp::Not,
                e: Box::new(e),
            },
            JType::BOOLEAN,
        )
    };
    match op {
        CmpOp::CmpLong => cmp(jcmp(c)),
        CmpOp::CmpgFloat | CmpOp::CmpgDouble => match c {
            IrCond::Lt => cmp(JBinOp::Lt),
            IrCond::Le => cmp(JBinOp::Le),
            IrCond::Eq => cmp(JBinOp::Eq),
            IrCond::Ne => cmp(JBinOp::Ne),
            IrCond::Gt => not(cmp(JBinOp::Le)),
            IrCond::Ge => not(cmp(JBinOp::Lt)),
        },
        CmpOp::CmplFloat | CmpOp::CmplDouble => match c {
            IrCond::Gt => cmp(JBinOp::Gt),
            IrCond::Ge => cmp(JBinOp::Ge),
            IrCond::Eq => cmp(JBinOp::Eq),
            IrCond::Ne => cmp(JBinOp::Ne),
            IrCond::Lt => not(cmp(JBinOp::Ge)),
            IrCond::Le => not(cmp(JBinOp::Gt)),
        },
    }
}

/// The test of an `If` on operands of type `ty`.
fn test(c: IrCond, l: Expr, r: Option<Expr>, ty: &Type) -> Expr {
    let op = jcmp(c);
    match (ty, r) {
        (Type::Prim(Prim::Boolean), None) => match c {
            IrCond::Ne => l,
            IrCond::Eq => Expr::synth(
                ExprKind::Unary {
                    op: JUnOp::Not,
                    e: Box::new(l),
                },
                JType::BOOLEAN,
            ),
            _ => binop(
                op,
                bool_to_int(l),
                Expr::lit(Literal::Int(0), JType::INT),
                JType::BOOLEAN,
            ),
        },
        (t, None) if t.is_reference() || matches!(t, Type::Null) => {
            binop(op, l, Expr::lit(Literal::Null, JType::Null), JType::BOOLEAN)
        }
        (_, None) => binop(
            op,
            l,
            Expr::lit(Literal::Int(0), JType::INT),
            JType::BOOLEAN,
        ),
        (Type::Prim(Prim::Boolean), Some(r)) if !matches!(c, IrCond::Eq | IrCond::Ne) => {
            binop(op, bool_to_int(l), bool_to_int(r), JType::BOOLEAN)
        }
        (_, Some(r)) => binop(op, l, r, JType::BOOLEAN),
    }
}

fn is_float(e: &Expr) -> bool {
    matches!(e.ty, JType::Prim(Prim::Float | Prim::Double))
}

/// The negation of a condition. Integer and reference comparisons flip their operator;
/// a float or double comparison is wrapped in `!(..)`, which keeps NaN's result.
pub(crate) fn negate(e: Expr) -> Expr {
    let Expr { kind, ty, prov } = e;
    match kind {
        ExprKind::Unary { op: JUnOp::Not, e } if prov.is_none() || e.prov.is_none() => {
            let mut inner = *e;
            inner.prov = inner.prov.or(prov);
            inner
        }
        ExprKind::Lit(Literal::Bool(b)) if prov.is_none() => Expr::lit(Literal::Bool(!b), ty),
        ExprKind::Binary { op, l, r } if op.is_comparison() && !is_float(&l) && !is_float(&r) => {
            let flipped = match op {
                JBinOp::Eq => JBinOp::Ne,
                JBinOp::Ne => JBinOp::Eq,
                JBinOp::Lt => JBinOp::Ge,
                JBinOp::Ge => JBinOp::Lt,
                JBinOp::Gt => JBinOp::Le,
                _ => JBinOp::Gt,
            };
            Expr::new(ExprKind::Binary { op: flipped, l, r }, ty, prov)
        }
        ExprKind::Binary {
            op: JBinOp::CondAnd,
            l,
            r,
        } => Expr::new(
            ExprKind::Binary {
                op: JBinOp::CondOr,
                l: Box::new(negate(*l)),
                r: Box::new(negate(*r)),
            },
            ty,
            prov,
        ),
        ExprKind::Binary {
            op: JBinOp::CondOr,
            l,
            r,
        } => Expr::new(
            ExprKind::Binary {
                op: JBinOp::CondAnd,
                l: Box::new(negate(*l)),
                r: Box::new(negate(*r)),
            },
            ty,
            prov,
        ),
        kind => Expr::synth(
            ExprKind::Unary {
                op: JUnOp::Not,
                e: Box::new(Expr::new(kind, ty, prov)),
            },
            JType::BOOLEAN,
        ),
    }
}

fn and(a: Expr, b: Expr) -> Expr {
    binop(JBinOp::CondAnd, a, b, JType::BOOLEAN)
}

/// Whether an expression reads local `l`.
fn reads(e: &Expr, l: LocalId) -> bool {
    if matches!(e.kind, ExprKind::Local(x) if x == l) {
        return true;
    }
    let mut found = false;
    e.for_each_child(|c| found |= reads(c, l));
    found
}

fn replace_local(e: &mut Expr, from: LocalId, to: LocalId) {
    if let ExprKind::Local(x) = &mut e.kind {
        if *x == from {
            *x = to;
        }
    }
    e.for_each_child_mut(|c| replace_local(c, from, to));
}

/// Whether evaluating the expression can have an effect (a call, an allocation, a field
/// or array access, a cast, a division: anything that can throw or write).
pub(crate) fn has_effect(e: &Expr) -> bool {
    let own = match &e.kind {
        // Every call, whatever names its target: an `Extern` call (`docs/DEOBF.md` §2.2)
        // and a synthesised helper call run code as a call by id does.
        ExprKind::Call { .. }
        | ExprKind::ExternCall { .. }
        | ExprKind::SynthCall { .. }
        | ExprKind::New { .. }
        | ExprKind::NewArray { .. }
        | ExprKind::Field { .. }
        | ExprKind::ArrayIndex { .. }
        | ExprKind::ArrayLength(_)
        | ExprKind::Assign { .. }
        | ExprKind::Cast { .. }
        | ExprKind::InstanceOf { .. }
        | ExprKind::CallSite { .. } => true,
        ExprKind::Binary { op, r, .. } => {
            matches!(op, JBinOp::Div | JBinOp::Rem) && !is_nonzero_literal(r)
        }
        _ => false,
    };
    if own {
        return true;
    }
    let mut found = false;
    e.for_each_child(|c| found |= has_effect(c));
    found
}

pub(crate) fn expr_depth(e: &Expr) -> usize {
    let mut d = 0;
    e.for_each_child(|c| d = d.max(expr_depth(c)));
    d + 1
}

fn is_nonzero_literal(e: &Expr) -> bool {
    match e.kind {
        ExprKind::Lit(Literal::Int(x)) => x != 0,
        ExprKind::Lit(Literal::Long(x)) => x != 0,
        ExprKind::Lit(Literal::Byte(x)) => x != 0,
        ExprKind::Lit(Literal::Short(x)) => x != 0,
        ExprKind::Lit(Literal::Char(x)) => x != 0,
        _ => false,
    }
}
