//! A constructor call back in the branches it came from (`docs/VERIFY.md` §2.1).
//!
//! R8 merges classes into one whose constructor tests a parameter and calls the superclass's
//! constructor in each branch, which Java cannot write: the constructor-prologue pass gives
//! the body one call first, `super(k == 1 ? a : b); this.g = k; switch (k) { case 1: ..;
//! default: .. }`. A test of parameters nothing assigns gives the same answer each time and
//! does nothing else, so the call may follow it, with the arguments its answer chooses. The
//! stores into the object's own fields the call passes on the way are the ones the canonical
//! form orders after a call that keeps the object to itself.

use std::collections::BTreeSet;

use dexrs_model::FieldId;

use dexrs_ast::{CaseLabel, Expr, ExprKind, JBinOp, JUnOp, Literal, Stmt};

/// The most branches the call goes into.
const MAX_BRANCHES: usize = 256;

/// What the tests passed so far say.
#[derive(Clone)]
enum Fact {
    /// The condition holds, or does not.
    Test(Expr, bool),
    /// The value is one of these literals.
    Is(Expr, Vec<Literal>),
    /// The value is none of these literals.
    Not(Expr, Vec<Literal>),
}

/// `stmts`, a constructor's body that starts with its call, with the call in each branch of
/// the first statement after it that tests something, after the stores a branch starts with
/// into the fields `stored`; `None` when there is none.
pub(super) fn branch_call(stmts: &[Stmt], stored: &[FieldId]) -> Option<Vec<Stmt>> {
    let at = stmts.iter().position(|s| !matches!(s, Stmt::Comment(_)))?;
    let call = stmts
        .get(at)
        .filter(|s| matches!(s, Stmt::CtorCall { .. }))?;
    let rest = stmts.get(at + 1..)?;
    let mut budget = MAX_BRANCHES;
    let out = push((call, stored), rest, &[], true, &mut budget)?;
    (out.len() != stmts.len() || !matches!(out.first(), Some(Stmt::CtorCall { .. }))).then_some(out)
}

/// `rest` with `call` in it, where `facts` hold: in the branches of its first test when
/// `first` or when that decides an argument, else before it.
fn push(
    from: (&Stmt, &[FieldId]),
    rest: &[Stmt],
    facts: &[Fact],
    first: bool,
    budget: &mut usize,
) -> Option<Vec<Stmt>> {
    *budget = budget.checked_sub(1)?;
    let (call, stored) = from;
    let here = decided(call, facts);
    let mut out: Vec<Stmt> = Vec::with_capacity(rest.len() + 1);
    if !(first || has_choice(&here)) {
        let before = rest
            .iter()
            .take_while(|s| {
                matches!(s, Stmt::Comment(_)) || own_store(s).is_some_and(|f| stored.contains(&f))
            })
            .count();
        out.extend(rest.iter().take(before).cloned());
        out.push(here);
        out.extend(rest.iter().skip(before).cloned());
        return Some(out);
    }
    for (i, s) in rest.iter().enumerate() {
        let after = rest.get(i + 1..).unwrap_or_default();
        let with = |f: Fact| {
            let mut v = facts.to_vec();
            v.push(f);
            v
        };
        match s {
            Stmt::Comment(_) => out.push(s.clone()),
            _ if own_store(s).is_some() => out.push(s.clone()),
            Stmt::If { cond, then, else_ } if pure_test(cond) => {
                let yes = with(Fact::Test(cond.clone(), true));
                let no = with(Fact::Test(cond.clone(), false));
                let then_out = push(from, then, &yes, false, budget)?;
                if else_.is_empty() && !dexrs_ast::can_complete_normally(then) {
                    out.push(Stmt::If {
                        cond: cond.clone(),
                        then: then_out,
                        else_: Vec::new(),
                    });
                    out.extend(push(from, after, &no, false, budget)?);
                } else {
                    out.push(Stmt::If {
                        cond: cond.clone(),
                        then: then_out,
                        else_: push(from, else_, &no, false, budget)?,
                    });
                    out.extend(after.iter().cloned());
                }
                return Some(out);
            }
            Stmt::Switch { subject, cases } if pure_test(subject) => {
                let mut cases = cases.clone();
                let literals = |labels: &[CaseLabel]| -> Option<Vec<Literal>> {
                    labels
                        .iter()
                        .map(|l| match l {
                            CaseLabel::Lit(l) => Some(l.clone()),
                            CaseLabel::Enum(_) => None,
                        })
                        .collect()
                };
                let mut all: Vec<Literal> = Vec::new();
                for c in &cases {
                    all.extend(literals(&c.labels)?);
                }
                let mut group: Vec<Literal> = Vec::new();
                let mut default = false;
                let mut has_default = false;
                for c in &mut cases {
                    group.extend(literals(&c.labels)?);
                    default |= c.is_default;
                    has_default |= c.is_default;
                    if c.body.is_empty() {
                        continue;
                    }
                    // The labels of a group with the default say nothing.
                    let known = std::mem::take(&mut group);
                    let fact = if std::mem::take(&mut default) {
                        let others = all.iter().filter(|l| !known.contains(l)).cloned().collect();
                        Fact::Not(subject.clone(), others)
                    } else {
                        Fact::Is(subject.clone(), known)
                    };
                    c.body = push(from, &c.body, &with(fact), false, budget)?;
                }
                out.push(Stmt::Switch {
                    subject: subject.clone(),
                    cases,
                });
                if has_default {
                    out.extend(after.iter().cloned());
                } else {
                    let no = with(Fact::Not(subject.clone(), all));
                    out.extend(push(from, after, &no, false, budget)?);
                }
                return Some(out);
            }
            _ => {
                out.push(here);
                out.extend(rest.get(i..).unwrap_or_default().iter().cloned());
                return Some(out);
            }
        }
    }
    out.push(here);
    Some(out)
}

/// The field of the object under construction `s` stores a value into that reads nothing
/// but a variable.
fn own_store(s: &Stmt) -> Option<FieldId> {
    let Stmt::Expr(Expr {
        kind:
            ExprKind::Assign {
                target,
                op: None,
                value,
            },
        ..
    }) = s
    else {
        return None;
    };
    let mut v = &**value;
    while let ExprKind::Cast { e, .. } = &v.kind {
        v = e;
    }
    match &target.kind {
        ExprKind::Field {
            obj: Some(o),
            field,
        } if matches!(o.kind, ExprKind::This)
            && matches!(v.kind, ExprKind::Lit(_) | ExprKind::Local(_)) =>
        {
            Some(*field)
        }
        _ => None,
    }
}

/// Whether evaluating `e` reads only variables and does nothing else.
fn pure_test(e: &Expr) -> bool {
    let mut ok = matches!(
        &e.kind,
        ExprKind::Lit(_)
            | ExprKind::Local(_)
            | ExprKind::Binary { .. }
            | ExprKind::Unary {
                op: JUnOp::Not | JUnOp::Neg | JUnOp::BitNot | JUnOp::Plus,
                ..
            }
    ) || matches!(&e.kind, ExprKind::Cast { ty, .. } if ty.is_primitive());
    if let ExprKind::Binary { op, l, r } = &e.kind {
        ok &= !matches!(op, JBinOp::Div | JBinOp::Rem)
            && [l, r]
                .iter()
                .all(|x| x.ty.is_primitive() || matches!(op, JBinOp::Eq | JBinOp::Ne));
    }
    e.for_each_child(|c| ok &= pure_test(c));
    ok
}

/// `call` with the arguments the facts choose.
fn decided(call: &Stmt, facts: &[Fact]) -> Stmt {
    let mut out = call.clone();
    if let Stmt::CtorCall { args, .. } = &mut out {
        for a in args {
            while let ExprKind::Cond { c, t, e } = &a.kind {
                let Some(b) = holds(c, facts) else { break };
                *a = if b { (**t).clone() } else { (**e).clone() };
            }
        }
    }
    out
}

/// Whether an argument of `call` is still a choice.
fn has_choice(call: &Stmt) -> bool {
    matches!(call, Stmt::CtorCall { args, .. }
        if args.iter().any(|a| matches!(a.kind, ExprKind::Cond { .. })))
}

/// What condition `c` gives where `facts` hold, when they decide it.
fn holds(c: &Expr, facts: &[Fact]) -> Option<bool> {
    match &c.kind {
        ExprKind::Unary { op: JUnOp::Not, e } => return holds(e, facts).map(|b| !b),
        ExprKind::Binary {
            op: JBinOp::CondOr,
            l,
            r,
        } => {
            return match (holds(l, facts), holds(r, facts)) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ if group(c, facts) => Some(true),
                _ => None,
            };
        }
        _ => {}
    }
    for f in facts {
        match f {
            Fact::Test(t, b) => {
                if same(t, c) {
                    return Some(*b);
                }
                if negated(t, c) {
                    return Some(!*b);
                }
            }
            Fact::Is(s, among) | Fact::Not(s, among) => {
                let ExprKind::Binary {
                    op: op @ (JBinOp::Eq | JBinOp::Ne),
                    l,
                    r,
                } = &c.kind
                else {
                    continue;
                };
                let ExprKind::Lit(lit) = &r.kind else {
                    continue;
                };
                if !same(l, s) {
                    continue;
                }
                let equal = match f {
                    Fact::Is(..) if among.len() == 1 && among.contains(lit) => Some(true),
                    Fact::Is(..) if !among.contains(lit) => Some(false),
                    Fact::Not(..) if among.contains(lit) => Some(false),
                    _ => None,
                };
                if let Some(e) = equal {
                    return Some(e == (*op == JBinOp::Eq));
                }
            }
        }
    }
    None
}

/// Whether `c` asks for exactly the values a fact lists: `s == 1 || s == 2` in the group
/// `case 1: case 2:`.
fn group(c: &Expr, facts: &[Fact]) -> bool {
    fn literals<'e>(c: &'e Expr, s: &Expr, out: &mut Vec<&'e Literal>) -> bool {
        match &c.kind {
            ExprKind::Binary {
                op: JBinOp::CondOr,
                l,
                r,
            } => literals(l, s, out) && literals(r, s, out),
            ExprKind::Binary {
                op: JBinOp::Eq,
                l,
                r,
            } if same(l, s) => {
                if let ExprKind::Lit(x) = &r.kind {
                    out.push(x);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }
    facts.iter().any(|f| {
        let Fact::Is(s, among) = f else { return false };
        let mut asked = Vec::new();
        literals(c, s, &mut asked) && among.iter().all(|l| asked.contains(&l))
    })
}

/// Whether `a` and `b` are the same expression, provenance aside.
fn same(a: &Expr, b: &Expr) -> bool {
    let bare = |e: &Expr| {
        let mut e = e.clone();
        strip(&mut e);
        e
    };
    bare(a) == bare(b)
}

fn strip(e: &mut Expr) {
    e.prov = None;
    e.for_each_child_mut(strip);
}

/// Whether `b` is `a` with the opposite comparison (`k != 1` for `k == 1`).
fn negated(a: &Expr, b: &Expr) -> bool {
    let (
        ExprKind::Binary { op: x, l, r },
        ExprKind::Binary {
            op: y,
            l: l2,
            r: r2,
        },
    ) = (&a.kind, &b.kind)
    else {
        return false;
    };
    let opposite: BTreeSet<(u8, u8)> =
        BTreeSet::from([(0, 1), (1, 0), (2, 3), (3, 2), (4, 5), (5, 4)]);
    let code = |op: &JBinOp| match op {
        JBinOp::Eq => 0,
        JBinOp::Ne => 1,
        JBinOp::Lt => 2,
        JBinOp::Ge => 3,
        JBinOp::Gt => 4,
        JBinOp::Le => 5,
        _ => 6,
    };
    // A comparison of floating values and its opposite both fail on NaN.
    let exact = matches!(x, JBinOp::Eq | JBinOp::Ne)
        || !matches!(
            l.ty.prim(),
            Some(dexrs_model::Prim::Float | dexrs_model::Prim::Double)
        );
    exact && opposite.contains(&(code(x), code(y))) && same(l, l2) && same(r, r2)
}
