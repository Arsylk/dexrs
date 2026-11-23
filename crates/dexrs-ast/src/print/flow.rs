//! Whether statements can complete normally (JLS §14.22), and the constant expressions
//! (JLS §15.29) the rules depend on.
//!
//! The printer computes the same [`Flow`] while it prints, with the combinators here, and
//! drops every statement that follows one that cannot complete normally, so that javac
//! never sees an unreachable statement. [`can_complete_normally`] runs the rules on its own.

use std::collections::HashMap;

use crate::expr::{Expr, ExprKind, JBinOp, JUnOp, LocalId};
use crate::literal::Literal;
use crate::stmt::{Case, LabelId, Stmt};
use crate::ty::JType;

/// What a statement does to control flow, as far as JLS §14.22 cares.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flow {
    /// Whether it can complete normally.
    pub completes: bool,
    /// The reachable `break`s in it that leave it: `None` for an unlabeled one.
    pub breaks: Vec<Option<LabelId>>,
    /// The reachable `continue`s in it that leave it.
    pub continues: Vec<Option<LabelId>>,
}

impl Flow {
    /// A statement that completes normally and leaves by no jump.
    pub(crate) const fn normal() -> Self {
        Self {
            completes: true,
            breaks: Vec::new(),
            continues: Vec::new(),
        }
    }

    /// A statement that cannot complete normally and jumps nowhere (`return`, `throw`).
    pub(crate) const fn abrupt() -> Self {
        Self {
            completes: false,
            breaks: Vec::new(),
            continues: Vec::new(),
        }
    }

    /// `break label`.
    pub(crate) fn brk(label: Option<LabelId>) -> Self {
        Self {
            completes: false,
            breaks: vec![label],
            continues: Vec::new(),
        }
    }

    /// `continue label`.
    pub(crate) fn cont(label: Option<LabelId>) -> Self {
        Self {
            completes: false,
            breaks: Vec::new(),
            continues: vec![label],
        }
    }

    /// Adds the jumps of `other` to this flow (keeping `completes`).
    pub(crate) fn absorb_jumps(&mut self, other: Self) {
        for b in other.breaks {
            if !self.breaks.contains(&b) {
                self.breaks.push(b);
            }
        }
        for c in other.continues {
            if !self.continues.contains(&c) {
                self.continues.push(c);
            }
        }
    }

    /// The flow of `self` followed by `next` (which is reachable only if `self` completes).
    pub(crate) fn then(mut self, next: Self) -> Self {
        self.completes = next.completes;
        self.absorb_jumps(next);
        self
    }

    /// The flow of `if (c) then else else_`.
    pub(crate) fn if_else(then: Self, else_: Self) -> Self {
        let mut f = Self {
            completes: then.completes || else_.completes,
            breaks: Vec::new(),
            continues: Vec::new(),
        };
        f.absorb_jumps(then);
        f.absorb_jumps(else_);
        f
    }

    /// Removes and reports the breaks that target a loop or switch with `labels` (its own
    /// labels; an unlabeled break targets it too).
    fn take_breaks(&mut self, labels: &[LabelId]) -> bool {
        let before = self.breaks.len();
        self.breaks
            .retain(|b| b.is_some_and(|l| !labels.contains(&l)));
        self.breaks.len() != before
    }

    /// Removes and reports the continues that target a loop with `labels`.
    fn take_continues(&mut self, labels: &[LabelId]) -> bool {
        let before = self.continues.len();
        self.continues
            .retain(|c| c.is_some_and(|l| !labels.contains(&l)));
        self.continues.len() != before
    }

    /// The flow of a `while` or `for` loop whose body flows as `body`. `infinite` is true
    /// when the condition is absent or the constant `true`.
    pub(crate) fn while_loop(mut body: Self, labels: &[LabelId], infinite: bool) -> Self {
        let broken = body.take_breaks(labels);
        body.take_continues(labels);
        body.completes = !infinite || broken;
        body
    }

    /// The flow of a `do` loop whose body flows as `body`; `infinite` when the condition is
    /// the constant `true`.
    pub(crate) fn do_loop(mut body: Self, labels: &[LabelId], infinite: bool) -> Self {
        let broken = body.take_breaks(labels);
        let continued = body.take_continues(labels);
        body.completes = ((body.completes || continued) && !infinite) || broken;
        body
    }

    /// The flow of an enhanced `for`.
    pub(crate) fn for_each(mut body: Self, labels: &[LabelId]) -> Self {
        body.take_breaks(labels);
        body.take_continues(labels);
        body.completes = true;
        body
    }

    /// The flow of a switch statement whose groups flow as `groups` (one per case, in
    /// order). Java 17 rules for a switch with statement groups.
    pub(crate) fn switch(groups: Vec<Self>, cases: &[Case], labels: &[LabelId]) -> Self {
        let has_default = cases.iter().any(|c| c.is_default);
        let last_completes = match (cases.last(), groups.last()) {
            (Some(c), Some(g)) => c.body.is_empty() || g.completes,
            _ => true,
        };
        let mut f = Self::normal();
        for g in groups {
            f.absorb_jumps(g);
        }
        let broken = f.take_breaks(labels);
        f.completes = last_completes || broken || !has_default;
        f
    }

    /// The flow of a `try` statement.
    pub(crate) fn try_stmt(body: Self, catches: Vec<Self>, finally: Option<Self>) -> Self {
        let mut f = Self {
            completes: body.completes || catches.iter().any(|c| c.completes),
            breaks: Vec::new(),
            continues: Vec::new(),
        };
        let finally_completes = finally.as_ref().is_none_or(|x| x.completes);
        if finally_completes {
            f.absorb_jumps(body);
            for c in catches {
                f.absorb_jumps(c);
            }
        }
        if let Some(fin) = finally {
            f.completes &= fin.completes;
            f.absorb_jumps(fin);
        }
        f
    }

    /// The flow of `label: stmt` for a statement that is not a loop (a loop takes its
    /// labels itself).
    pub(crate) fn labeled(mut inner: Self, label: LabelId) -> Self {
        let before = inner.breaks.len();
        inner.breaks.retain(|b| *b != Some(label));
        if inner.breaks.len() != before {
            inner.completes = true;
        }
        inner
    }
}

/// A compile-time constant value (JLS §15.29), for the conditions of loops.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ConstVal {
    Bool(bool),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
}

/// The `final` locals with constant initialisers seen so far (constant variables).
#[derive(Debug, Default)]
pub(crate) struct ConstLocals(HashMap<LocalId, ConstVal>);

impl ConstLocals {
    /// Records `local` as a constant variable when it is `final`, primitive and its
    /// initialiser is constant.
    pub(crate) fn declare(&mut self, local: LocalId, ty: &JType, is_final: bool, init: &Expr) {
        if is_final && ty.is_primitive() {
            if let Some(v) = self.eval(init, 0) {
                self.0.insert(local, v);
            }
        }
    }

    /// Whether `e` is the constant `true`.
    pub(crate) fn is_true(&self, e: &Expr) -> bool {
        self.eval(e, 0) == Some(ConstVal::Bool(true))
    }

    /// The constant value of `e`, `None` when it is not a constant expression or is one
    /// whose value this evaluator does not compute (strings, division by zero).
    pub(crate) fn eval(&self, e: &Expr, depth: usize) -> Option<ConstVal> {
        if depth > crate::MAX_DEPTH {
            return None;
        }
        let d = depth + 1;
        match &e.kind {
            ExprKind::Lit(l) => lit_value(l),
            ExprKind::Local(id) => self.0.get(id).copied(),
            ExprKind::Unary { op, e } => unary(*op, self.eval(e, d)?),
            ExprKind::Binary { op, l, r } => {
                let lv = self.eval(l, d)?;
                let rv = self.eval(r, d)?;
                binary(*op, lv, rv)
            }
            ExprKind::Cond { c, t, e } => {
                let cv = self.eval(c, d)?;
                let tv = self.eval(t, d)?;
                let ev = self.eval(e, d)?;
                match cv {
                    ConstVal::Bool(true) => Some(tv),
                    ConstVal::Bool(false) => Some(ev),
                    _ => None,
                }
            }
            ExprKind::Cast { ty, e } => cast(ty, self.eval(e, d)?),
            _ => None,
        }
    }
}

fn lit_value(l: &Literal) -> Option<ConstVal> {
    Some(match l {
        Literal::Bool(b) => ConstVal::Bool(*b),
        Literal::Byte(v) => ConstVal::Int(i32::from(*v)),
        Literal::Short(v) => ConstVal::Int(i32::from(*v)),
        Literal::Char(v) => ConstVal::Int(i32::from(*v)),
        Literal::Int(v) => ConstVal::Int(*v),
        Literal::Long(v) => ConstVal::Long(*v),
        Literal::Float(b) => ConstVal::Float(f32::from_bits(*b)),
        Literal::Double(b) => ConstVal::Double(f64::from_bits(*b)),
        Literal::Null | Literal::Str(_) => return None,
    })
}

fn unary(op: JUnOp, v: ConstVal) -> Option<ConstVal> {
    use ConstVal::{Bool, Double, Float, Int, Long};
    Some(match (op, v) {
        (JUnOp::Not, Bool(b)) => Bool(!b),
        (JUnOp::Plus, v @ (Int(_) | Long(_) | Float(_) | Double(_))) => v,
        (JUnOp::Neg, Int(x)) => Int(x.wrapping_neg()),
        (JUnOp::Neg, Long(x)) => Long(x.wrapping_neg()),
        (JUnOp::Neg, Float(x)) => Float(-x),
        (JUnOp::Neg, Double(x)) => Double(-x),
        (JUnOp::BitNot, Int(x)) => Int(!x),
        (JUnOp::BitNot, Long(x)) => Long(!x),
        _ => return None,
    })
}

/// Binary numeric promotion of two numeric constants.
#[allow(
    clippy::cast_precision_loss,
    reason = "Java's widening to float and double rounds exactly as `as` does"
)]
fn promote(a: ConstVal, b: ConstVal) -> Option<(ConstVal, ConstVal)> {
    use ConstVal::{Bool, Double, Float, Int, Long};
    let rank = |v: ConstVal| match v {
        Int(_) => Some(0),
        Long(_) => Some(1),
        Float(_) => Some(2),
        Double(_) => Some(3),
        Bool(_) => None,
    };
    let to = |v: ConstVal, r: u8| -> ConstVal {
        match (v, r) {
            (Int(x), 1) => Long(i64::from(x)),
            (Int(x), 2) => Float(x as f32),
            (Int(x), 3) => Double(f64::from(x)),
            (Long(x), 2) => Float(x as f32),
            (Long(x), 3) => Double(x as f64),
            (Float(x), 3) => Double(f64::from(x)),
            (v, _) => v,
        }
    };
    let r = rank(a)?.max(rank(b)?);
    Some((to(a, r), to(b, r)))
}

#[allow(
    clippy::float_cmp,
    reason = "constant folding follows Java's exact floating comparisons"
)]
fn binary(op: JBinOp, lhs: ConstVal, rhs: ConstVal) -> Option<ConstVal> {
    use ConstVal::{Bool, Double, Float, Int, Long};
    if let (Bool(x), Bool(y)) = (lhs, rhs) {
        return Some(Bool(match op {
            JBinOp::CondAnd | JBinOp::And => x && y,
            JBinOp::CondOr | JBinOp::Or => x || y,
            JBinOp::Xor | JBinOp::Ne => x != y,
            JBinOp::Eq => x == y,
            _ => return None,
        }));
    }
    if op.is_shift() {
        let count = match rhs {
            Int(c) => i64::from(c),
            Long(c) => c,
            _ => return None,
        };
        return Some(match lhs {
            Int(x) => {
                let s = (count & 31) as u32;
                Int(match op {
                    JBinOp::Shl => x.wrapping_shl(s),
                    JBinOp::Shr => x.wrapping_shr(s),
                    _ => ((x as u32) >> s) as i32,
                })
            }
            Long(x) => {
                let s = (count & 63) as u32;
                Long(match op {
                    JBinOp::Shl => x.wrapping_shl(s),
                    JBinOp::Shr => x.wrapping_shr(s),
                    _ => ((x as u64) >> s) as i64,
                })
            }
            _ => return None,
        });
    }
    let (lhs, rhs) = promote(lhs, rhs)?;
    macro_rules! cmp {
        ($x:expr, $y:expr) => {
            match op {
                JBinOp::Lt => return Some(Bool($x < $y)),
                JBinOp::Le => return Some(Bool($x <= $y)),
                JBinOp::Gt => return Some(Bool($x > $y)),
                JBinOp::Ge => return Some(Bool($x >= $y)),
                JBinOp::Eq => return Some(Bool($x == $y)),
                JBinOp::Ne => return Some(Bool($x != $y)),
                _ => {}
            }
        };
    }
    match (lhs, rhs) {
        (Int(x), Int(y)) => {
            cmp!(x, y);
            Some(Int(match op {
                JBinOp::Add => x.wrapping_add(y),
                JBinOp::Sub => x.wrapping_sub(y),
                JBinOp::Mul => x.wrapping_mul(y),
                JBinOp::Div if y != 0 => x.wrapping_div(y),
                JBinOp::Rem if y != 0 => x.wrapping_rem(y),
                JBinOp::And => x & y,
                JBinOp::Or => x | y,
                JBinOp::Xor => x ^ y,
                _ => return None,
            }))
        }
        (Long(x), Long(y)) => {
            cmp!(x, y);
            Some(Long(match op {
                JBinOp::Add => x.wrapping_add(y),
                JBinOp::Sub => x.wrapping_sub(y),
                JBinOp::Mul => x.wrapping_mul(y),
                JBinOp::Div if y != 0 => x.wrapping_div(y),
                JBinOp::Rem if y != 0 => x.wrapping_rem(y),
                JBinOp::And => x & y,
                JBinOp::Or => x | y,
                JBinOp::Xor => x ^ y,
                _ => return None,
            }))
        }
        (Float(x), Float(y)) => {
            cmp!(x, y);
            Some(Float(match op {
                JBinOp::Add => x + y,
                JBinOp::Sub => x - y,
                JBinOp::Mul => x * y,
                JBinOp::Div => x / y,
                JBinOp::Rem => x % y,
                _ => return None,
            }))
        }
        (Double(x), Double(y)) => {
            cmp!(x, y);
            Some(Double(match op {
                JBinOp::Add => x + y,
                JBinOp::Sub => x - y,
                JBinOp::Mul => x * y,
                JBinOp::Div => x / y,
                JBinOp::Rem => x % y,
                _ => return None,
            }))
        }
        _ => None,
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "Java's conversions to float and double round exactly as `as` does"
)]
fn cast(ty: &JType, v: ConstVal) -> Option<ConstVal> {
    use ConstVal::{Bool, Double, Float, Int, Long};
    use dexrs_model::Prim;
    let p = ty.prim()?;
    let as_i64 = |v: ConstVal| -> Option<i64> {
        Some(match v {
            Int(x) => i64::from(x),
            Long(x) => x,
            // Java's float-to-integral conversion saturates and maps NaN to 0, as Rust's `as`.
            Float(x) => x as i64,
            Double(x) => x as i64,
            Bool(_) => return None,
        })
    };
    let as_i32 = |v: ConstVal| -> Option<i32> {
        Some(match v {
            Float(x) => x as i32,
            Double(x) => x as i32,
            other => as_i64(other)? as i32,
        })
    };
    Some(match p {
        Prim::Boolean => match v {
            Bool(b) => Bool(b),
            _ => return None,
        },
        Prim::Byte => Int(i32::from(as_i32(v)? as i8)),
        Prim::Short => Int(i32::from(as_i32(v)? as i16)),
        Prim::Char => Int(i32::from(as_i32(v)? as u16)),
        Prim::Int => Int(as_i32(v)?),
        Prim::Long => Long(as_i64(v)?),
        Prim::Float => Float(match v {
            Int(x) => x as f32,
            Long(x) => x as f32,
            Float(x) => x,
            Double(x) => x as f32,
            Bool(_) => return None,
        }),
        Prim::Double => Double(match v {
            Int(x) => f64::from(x),
            Long(x) => x as f64,
            Float(x) => f64::from(x),
            Double(x) => x,
            Bool(_) => return None,
        }),
        Prim::Void => return None,
    })
}

/// Computes the flow of a statement list without printing it, with the printer's rules:
/// statements after one that cannot complete normally are ignored.
pub(crate) fn list_flow(stmts: &[Stmt], consts: &mut ConstLocals, labels: &[LabelId]) -> Flow {
    let mut flow = Flow::normal();
    for s in stmts {
        if !flow.completes {
            continue;
        }
        let f = stmt_flow(s, consts, labels, 0);
        flow = flow.then(f);
    }
    flow
}

fn stmt_flow(s: &Stmt, consts: &mut ConstLocals, pending: &[LabelId], depth: usize) -> Flow {
    if depth > crate::MAX_DEPTH {
        return Flow::normal();
    }
    let next = depth + 1;
    let own = |label: &Option<LabelId>| {
        let mut v = pending.to_vec();
        v.extend(*label);
        v
    };
    let list = |stmts: &[Stmt], consts: &mut ConstLocals| {
        let mut flow = Flow::normal();
        for s in stmts {
            if flow.completes {
                flow = flow.then(stmt_flow(s, consts, &[], next));
            }
        }
        flow
    };
    match s {
        Stmt::Return(_) | Stmt::Throw(_) => Flow::abrupt(),
        Stmt::Break(l) => Flow::brk(*l),
        Stmt::Continue(l) => Flow::cont(*l),
        Stmt::If { then, else_, .. } => {
            let t = list(then, consts);
            let e = list(else_, consts);
            Flow::if_else(t, e)
        }
        Stmt::While { cond, body, label } => {
            let labels = own(label);
            let infinite = consts.is_true(cond);
            Flow::while_loop(list(body, consts), &labels, infinite)
        }
        Stmt::DoWhile { body, cond, label } => {
            let labels = own(label);
            let b = list(body, consts);
            Flow::do_loop(b, &labels, consts.is_true(cond))
        }
        Stmt::For {
            init,
            cond,
            body,
            label,
            ..
        } => {
            let labels = own(label);
            let _ = list(init, consts);
            let infinite = cond.as_ref().is_none_or(|c| consts.is_true(c));
            Flow::while_loop(list(body, consts), &labels, infinite)
        }
        Stmt::ForEach { body, label, .. } => {
            let labels = own(label);
            Flow::for_each(list(body, consts), &labels)
        }
        Stmt::Switch { cases, .. } => {
            let groups = cases.iter().map(|c| list(&c.body, consts)).collect();
            Flow::switch(groups, cases, pending)
        }
        Stmt::Try {
            body,
            catches,
            finally,
            ..
        } => {
            let b = list(body, consts);
            let c = catches.iter().map(|c| list(&c.body, consts)).collect();
            let f = finally.as_ref().map(|f| list(f, consts));
            Flow::try_stmt(b, c, f)
        }
        Stmt::Synchronized { body, .. } | Stmt::Nested(body) => list(body, consts),
        Stmt::Labeled { label, stmt } => {
            let mut labels = pending.to_vec();
            labels.push(*label);
            let inner = stmt_flow(stmt, consts, &labels, next);
            Flow::labeled(inner, *label)
        }
        Stmt::Expr(_)
        | Stmt::Declare { .. }
        | Stmt::CtorCall { .. }
        | Stmt::LocalClass(_)
        | Stmt::Comment(_)
        | Stmt::Assert { .. }
        | Stmt::Monitor { .. }
        | Stmt::ForIn { .. }
        | Stmt::ComposeKey { .. } => Flow::normal(),
    }
}

/// Whether the statement list can complete normally under JLS §14.22, as the printer
/// prints it (statements after one that cannot complete normally ignored). Constant
/// conditions are evaluated for literals and operators; `final` locals are not
/// consulted here (the printer also treats a `final` local with a constant initialiser
/// as a constant).
#[must_use]
pub fn can_complete_normally(stmts: &[Stmt]) -> bool {
    list_flow(stmts, &mut ConstLocals::default(), &[]).completes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stmt::CatchClause;

    fn t() -> Expr {
        Expr::lit(Literal::Bool(true), JType::BOOLEAN)
    }

    fn x() -> Expr {
        Expr::local(LocalId(0), JType::BOOLEAN)
    }

    #[test]
    fn jumps_end_completion() {
        assert!(can_complete_normally(&[]));
        assert!(!can_complete_normally(&[Stmt::Return(None)]));
        assert!(!can_complete_normally(&[Stmt::Throw(x())]));
        assert!(can_complete_normally(&[Stmt::Assert {
            cond: x(),
            message: None,
        }]));
        assert!(can_complete_normally(&[Stmt::If {
            cond: x(),
            then: vec![Stmt::Return(None)],
            else_: vec![],
        }]));
        assert!(!can_complete_normally(&[Stmt::If {
            cond: x(),
            then: vec![Stmt::Return(None)],
            else_: vec![Stmt::Throw(x())],
        }]));
        // `if (true) { throw ..; }` completes normally: the stub bodies rely on it.
        assert!(can_complete_normally(&[Stmt::If {
            cond: t(),
            then: vec![Stmt::Throw(x())],
            else_: vec![],
        }]));
    }

    #[test]
    fn infinite_loops_need_a_break() {
        let forever = |body| Stmt::While {
            cond: t(),
            body,
            label: None,
        };
        assert!(!can_complete_normally(&[forever(vec![])]));
        assert!(can_complete_normally(&[forever(vec![Stmt::Break(None)])]));
        // A break of an inner loop does not leave the outer one.
        assert!(!can_complete_normally(&[forever(vec![forever(vec![
            Stmt::Break(None)
        ])])]));
        // A labeled break does.
        let l = LabelId(1);
        assert!(can_complete_normally(&[Stmt::While {
            cond: t(),
            body: vec![forever(vec![Stmt::Break(Some(l))])],
            label: Some(l),
        }]));
        assert!(can_complete_normally(&[Stmt::Labeled {
            label: l,
            stmt: Box::new(forever(vec![forever(vec![Stmt::Break(Some(l))])])),
        }]));
        // A non-constant condition completes; `!false` and `1 < 2` are constant.
        assert!(can_complete_normally(&[Stmt::While {
            cond: x(),
            body: vec![],
            label: None,
        }]));
        let not_false = Expr::synth(
            ExprKind::Unary {
                op: JUnOp::Not,
                e: Box::new(Expr::lit(Literal::Bool(false), JType::BOOLEAN)),
            },
            JType::BOOLEAN,
        );
        assert!(!can_complete_normally(&[Stmt::While {
            cond: not_false,
            body: vec![],
            label: None,
        }]));
        let lt = Expr::synth(
            ExprKind::Binary {
                op: JBinOp::Lt,
                l: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                r: Box::new(Expr::lit(Literal::Long(2), JType::LONG)),
            },
            JType::BOOLEAN,
        );
        assert!(!can_complete_normally(&[Stmt::For {
            init: vec![],
            cond: Some(lt),
            update: vec![],
            body: vec![],
            label: None,
        }]));
        assert!(!can_complete_normally(&[Stmt::For {
            init: vec![],
            cond: None,
            update: vec![],
            body: vec![],
            label: None,
        }]));
    }

    #[test]
    fn do_while_completes_through_continue() {
        let body = vec![Stmt::Continue(None)];
        assert!(can_complete_normally(&[Stmt::DoWhile {
            body,
            cond: x(),
            label: None,
        }]));
        assert!(!can_complete_normally(&[Stmt::DoWhile {
            body: vec![Stmt::Return(None)],
            cond: x(),
            label: None,
        }]));
    }

    #[test]
    fn switch_rules() {
        let case = |body, is_default| Case {
            labels: vec![],
            is_default,
            body,
        };
        let sw = |cases| Stmt::Switch {
            subject: x(),
            cases,
        };
        // No default: completes.
        assert!(can_complete_normally(&[sw(vec![case(
            vec![Stmt::Return(None)],
            false
        )])]));
        // Default, every group returns: does not complete.
        assert!(!can_complete_normally(&[sw(vec![
            case(vec![Stmt::Return(None)], false),
            case(vec![Stmt::Return(None)], true),
        ])]));
        // A break exits the switch.
        assert!(can_complete_normally(&[sw(vec![
            case(vec![Stmt::Break(None)], false),
            case(vec![Stmt::Return(None)], true),
        ])]));
        // A label after the last group.
        assert!(can_complete_normally(&[sw(vec![
            case(vec![Stmt::Return(None)], false),
            case(vec![], true),
        ])]));
    }

    #[test]
    fn try_rules() {
        let catch = |body| CatchClause {
            types: vec![],
            param: LocalId(0),
            body,
        };
        let tr = |body, catches, finally| Stmt::Try {
            resources: vec![],
            body,
            catches,
            finally,
        };
        assert!(can_complete_normally(&[tr(
            vec![Stmt::Return(None)],
            vec![catch(vec![])],
            None
        )]));
        assert!(!can_complete_normally(&[tr(
            vec![Stmt::Return(None)],
            vec![catch(vec![Stmt::Return(None)])],
            None
        )]));
        assert!(!can_complete_normally(&[tr(
            vec![],
            vec![],
            Some(vec![Stmt::Return(None)])
        )]));
        // A break out of a try whose finally cannot complete does not leave the loop.
        let l = LabelId(2);
        assert!(!can_complete_normally(&[Stmt::While {
            cond: t(),
            body: vec![tr(
                vec![Stmt::Break(Some(l))],
                vec![],
                Some(vec![Stmt::Return(None)])
            )],
            label: Some(l),
        }]));
    }

    #[test]
    fn constants() {
        let c = ConstLocals::default();
        let e = |op, l: Literal, r: Literal| {
            Expr::synth(
                ExprKind::Binary {
                    op,
                    l: Box::new(Expr::lit(l, JType::INT)),
                    r: Box::new(Expr::lit(r, JType::INT)),
                },
                JType::INT,
            )
        };
        assert_eq!(
            c.eval(&e(JBinOp::Add, Literal::Int(i32::MAX), Literal::Int(1)), 0),
            Some(ConstVal::Int(i32::MIN))
        );
        assert_eq!(
            c.eval(&e(JBinOp::Div, Literal::Int(1), Literal::Int(0)), 0),
            None
        );
        assert_eq!(
            c.eval(&e(JBinOp::Ushr, Literal::Int(-1), Literal::Int(28)), 0),
            Some(ConstVal::Int(15))
        );
        assert_eq!(
            c.eval(&e(JBinOp::Eq, Literal::Char(97), Literal::Int(97)), 0),
            Some(ConstVal::Bool(true))
        );
        let mut c = ConstLocals::default();
        c.declare(LocalId(0), &JType::BOOLEAN, true, &t());
        assert!(c.is_true(&x()));
    }
}
