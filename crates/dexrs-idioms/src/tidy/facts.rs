//! The integral facts pass (`docs/DECOMPILE.md` §8.1): facts of integral arithmetic that
//! make a value or a condition constant, the opaque predicates of `AliCrackme_1`'s `Check`.
//!
//! - `x % 1` and `x % -1` are 0 for an integral `x` (`int` or `long`, the narrower types
//!   promoted; Java defines `MIN_VALUE % -1` as 0, JLS §15.17.3), of the promoted type.
//! - `(x & m) < 0` is `false` and `(x & m) >= 0` is `true` for a literal mask `m >= 0`, of
//!   either width (`0 > (x & m)` and `0 <= (x & m)` likewise): the sign bit of `x & m` is that
//!   of `m`, which is clear, also after `m` widens to `long`.
//! - A comparison of such a value with an integral literal is decided (`x % 1 != 0` is
//!   `false`), and so are `!`, `&&` and `||` over decided operands (`false && r` is `false`
//!   without `r`, `l && false` is `false` after `l`).
//!
//! A floating `x` is never folded (`x % 1` is its fractional part), nor a box whose unboxing
//! may throw.
//!
//! # Where a fact applies
//!
//! - **A condition**: an `if` whose whole condition is decided becomes its live branch, after
//!   the operands the condition no longer evaluates whose evaluation has an effect or may
//!   throw, kept as statements in their original order ([`effects`]): `if ((s.hashCode() &
//!   0xF) < 0) { A } else { B }` becomes `s.hashCode(); B` (a call on a receiver not proven
//!   non-null may throw). An operand whose effect has no statement form (an array read) keeps
//!   the `if`. The live branch is spliced into the enclosing list when its top-level
//!   declarations may take the rest of the list as their scope, a block otherwise (and always
//!   in a `switch` case group that it would declare in); a dead branch that declares a local
//!   or anonymous class keeps the `if` (its class would lose its declaration).
//! - **A value**: a decided expression whose operands are pure becomes its literal (`int i2
//!   = x % 1;` is `int i2 = 0;`), and a conditional expression of primitive type whose
//!   condition is decided and pure becomes its live branch when that has the conditional's
//!   type. A literal is a constant expression and the folded expression was not (JLS §15.29),
//!   so the fold is refused wherever that changes the meaning: where the expression it makes
//!   constant is a loop condition (JLS §14.22), an `if` condition (the statement form above
//!   decides those), the initialiser of a `final` local or field (a constant variable), a
//!   `String` concatenation (javac folds and interns it), or a branch of a conditional of type
//!   `int` (or undecided) beside a `byte`, `short` or `char` branch or a box of one, or one
//!   the rules cannot decide (JLS §15.25 would retype the conditional).
//! - **An initialiser**: field initialisers and enum constant arguments take the value form,
//!   the initialiser of a `final` field never becoming a constant expression.
//!
//! Exact: the folded expression has the value of the literal for every value of its
//! operands, the effects and exceptions of the operands are kept in order, and the removed
//! branch runs on no path. Statements after an `if` whose live branch cannot complete normally
//! were reachable only through the dead one, and the printer leaves them out (§7). Each
//! rewrite removes an operator or an `if`, so the pass terminates.

use std::cell::OnceCell;

use dexrs_ast::{Expr, ExprKind, JBinOp, JType, JUnOp, Literal, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::Prim;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code, rewrite_inits};
use crate::facts::UnitFacts;
use crate::tidy::pure::{effects, integral, literal_prim, non_null};
use crate::tidy::util::{ListAt, ListKind, Upcoming, declares_at_top, rewrite_lists};
use crate::typing::{Typed, Typer};
use crate::walk::{self, Part, PartMut, WALK_DEPTH};

/// Integral facts that decide values and conditions.
pub(crate) struct IntegralFacts;

/// A decided expression: its value and the effects of the operands it no longer evaluates.
#[derive(Clone, Debug)]
struct Fold {
    /// The value: an `int`, `long` or `boolean` literal.
    value: Literal,
    /// The statement expressions that keep the operands' effects, in evaluation order.
    effects: Vec<Expr>,
}

/// Whether `p` is an integral type of the `int` family or `long`.
const fn is_integral(p: Prim) -> bool {
    matches!(
        p,
        Prim::Byte | Prim::Short | Prim::Char | Prim::Int | Prim::Long
    )
}

// ---------------------------------------------------------------------------------------
// The survey

/// What the pass knows of one node of an expression it rewrites, computed for the whole
/// expression in one bottom-up walk before the rewrite ([`survey`]): whether the node holds
/// a shape, whether it may be a constant expression, its type, and (on demand, once) the
/// fact that decides it. The fold then asks nothing that walks a subtree again at each
/// level of it, so its cost is linear in the size of the expression whatever its depth.
///
/// The fold reads the survey only of nodes it has not rewritten, or has rewritten keeping
/// their type: it replaces a node by a literal (and reads nothing below it), by the live
/// branch of a conditional of that branch's type, or by an operand of `&&` or `||` of type
/// `boolean`, so the types surveyed hold for the rewritten nodes too; whether a rewritten
/// node may be a constant expression is what the fold returns for it.
struct Info {
    /// Whether the node holds a shape a fact may decide ([`shape`]); `true` when `cut`.
    shape: bool,
    /// Whether the node may be a constant expression ([`maybe_constant`]); `true` when
    /// `cut`.
    konst: bool,
    /// Whether the node lies deeper than [`WALK_DEPTH`]: nothing more is known of it.
    cut: bool,
    /// The JLS type of the node, surveyed for every node that holds a shape, its operands
    /// and theirs (what the facts and the fold ask about); `None` elsewhere.
    ty: Option<Typed>,
    /// The fact that decides the node, computed on the first question.
    fact: OnceCell<Option<Fold>>,
    /// The surveys of the node's sub-expressions, in [`walk::expr_parts`] order (the
    /// statements of a block lambda are not surveyed: the fold does not enter them).
    kids: Vec<Info>,
}

impl Info {
    /// The survey of a node below the depth bound.
    const fn cut() -> Self {
        Self {
            shape: true,
            konst: true,
            cut: true,
            ty: None,
            fact: OnceCell::new(),
            kids: Vec::new(),
        }
    }
}

/// The survey of `e`, one node per sub-expression, with one typing query for the whole
/// expression (each node typed after its operands, so that the query's memo answers for
/// them); charged to the fuel.
fn survey(cx: &Cx<'_>, e: &Expr) -> Info {
    let mut nodes = 0u64;
    let info = cx.with_typer(|t| survey_at(cx, t, e, 0, &mut nodes));
    cx.charge(nodes);
    info
}

fn survey_at(cx: &Cx<'_>, t: &Typer<'_, '_>, e: &Expr, depth: usize, nodes: &mut u64) -> Info {
    *nodes = nodes.saturating_add(1);
    if depth > WALK_DEPTH {
        return Info::cut();
    }
    let mut kids = Vec::new();
    let mut parts: Vec<&Expr> = Vec::new();
    walk::expr_parts(e, &mut |p| {
        if let Part::Expr(x) = p {
            kids.push(survey_at(cx, t, x, depth + 1, nodes));
            parts.push(x);
        }
    });
    let shape = shape(e) || kids.iter().any(|k| k.shape);
    let konst = own_constant(cx, e) && kids.iter().all(|k| k.konst);
    let mut ty = None;
    if shape {
        // The operands' operands (the `x` of a mask), the operands, then the node.
        for (k, x) in kids.iter_mut().zip(&parts) {
            let mut grand = k.kids.iter_mut();
            walk::expr_parts(x, &mut |p| {
                if let (Part::Expr(y), Some(g)) = (p, grand.next()) {
                    type_node(t, g, y);
                }
            });
            type_node(t, k, x);
        }
        ty = Some(t.ty(e));
    }
    Info {
        shape,
        konst,
        cut: false,
        ty,
        fact: OnceCell::new(),
        kids,
    }
}

/// Types the surveyed node `info` of `e` when it is not typed yet.
fn type_node(t: &Typer<'_, '_>, info: &mut Info, e: &Expr) {
    if info.ty.is_none() && !info.cut {
        info.ty = Some(t.ty(e));
    }
}

/// The JLS type of `e`, surveyed as `info`: the survey's, else a query of its own.
fn typed_in(cx: &Cx<'_>, info: &Info, e: &Expr) -> Typed {
    info.ty.clone().unwrap_or_else(|| cx.typed(e))
}

/// The primitive `e` (surveyed as `info`) surely has, as [`prim_of`](crate::tidy::pure::prim_of)
/// decides it.
fn prim_in(cx: &Cx<'_>, info: &Info, e: &Expr) -> Option<Prim> {
    if let ExprKind::Lit(l) = &e.kind {
        return literal_prim(l);
    }
    match typed_in(cx, info, e) {
        Typed {
            ty: JType::Prim(p),
            sure: true,
        } if p != Prim::Void => Some(p),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------
// Facts

/// The integral primitive `e` (surveyed as `info`) has, after unboxing a box proven
/// non-null; with the effects of evaluating it: those of its own fold when a fact decides
/// it (its operands' effects, in order, which is what evaluating it does: a decided
/// expression throws nothing of its own), so that a chain of remainders is not walked
/// again at each level.
fn integral_operand(cx: &Cx<'_>, e: &Expr, info: &Info, depth: usize) -> Option<(Prim, Vec<Expr>)> {
    if let Some(f) = fact(cx, e, info, depth) {
        let p = match f.value {
            Literal::Int(_) => Prim::Int,
            Literal::Long(_) => Prim::Long,
            _ => return None,
        };
        return Some((p, f.effects.clone()));
    }
    let p = if let Some(p) = prim_in(cx, info, e) {
        p
    } else {
        let t = typed_in(cx, info, e);
        if !t.sure {
            return None;
        }
        let p = cx.unboxed(&t.ty)?;
        if !non_null(cx, e) {
            return None;
        }
        p
    };
    if !is_integral(p) {
        return None;
    }
    Some((p, effects(cx, e)?))
}

/// The integral literal value of `e` with its type, when `e` is one.
fn int_literal(e: &Expr) -> Option<(i64, Prim)> {
    match &e.kind {
        ExprKind::Lit(l) => Some((integral(l)?, literal_prim(l)?)),
        _ => None,
    }
}

/// The type of binary numeric promotion over integral `a` and `b` (JLS §5.6).
const fn promoted(a: Prim, b: Prim) -> Prim {
    if matches!(a, Prim::Long) || matches!(b, Prim::Long) {
        Prim::Long
    } else {
        Prim::Int
    }
}

/// The zero of integral type `p` (`int` or `long`).
const fn zero(p: Prim) -> Literal {
    if matches!(p, Prim::Long) {
        Literal::Long(0)
    } else {
        Literal::Int(0)
    }
}

/// The effects of `x & m` (surveyed as `info`) for a literal mask `m >= 0` and an integral
/// `x` (either order).
fn mask(cx: &Cx<'_>, e: &Expr, info: &Info, depth: usize) -> Option<Vec<Expr>> {
    let ExprKind::Binary {
        op: JBinOp::And,
        l,
        r,
    } = &e.kind
    else {
        return None;
    };
    let [li, ri] = info.kids.as_slice() else {
        return None;
    };
    let (x, xi, m) = match (int_literal(l), int_literal(r)) {
        (_, Some(m)) => (&**l, li, m),
        (Some(m), None) => (&**r, ri, m),
        (None, None) => return None,
    };
    if m.0 < 0 || !is_integral(m.1) {
        return None;
    }
    let (_, effs) = integral_operand(cx, x, xi, depth + 1)?;
    Some(effs)
}

/// Whether `e` is an integral literal 0.
fn is_zero(e: &Expr) -> bool {
    int_literal(e).is_some_and(|(v, _)| v == 0)
}

/// The integral value of `e` (surveyed as `info`): a literal (not decided by a fact), or an
/// expression a fact decides; with its effects and whether a fact decided it.
fn int_value(cx: &Cx<'_>, e: &Expr, info: &Info, depth: usize) -> Option<(i64, Vec<Expr>, bool)> {
    if let Some((v, _)) = int_literal(e) {
        return Some((v, Vec::new(), false));
    }
    let f = fact(cx, e, info, depth)?;
    Some((integral(&f.value)?, f.effects.clone(), true))
}

/// The boolean value of `e` (surveyed as `info`) when a fact decides it, with its effects.
fn bool_fact(cx: &Cx<'_>, e: &Expr, info: &Info, depth: usize) -> Option<(bool, Vec<Expr>)> {
    let f = fact(cx, e, info, depth)?;
    match f.value {
        Literal::Bool(b) => Some((b, f.effects.clone())),
        _ => None,
    }
}

/// `a` then `b`.
fn chain(mut a: Vec<Expr>, b: Vec<Expr>) -> Vec<Expr> {
    a.extend(b);
    a
}

/// The fold of `e` (surveyed as `info`) when the facts decide it: computed on the first
/// question and kept in the survey, so that a chain of `&&`, `!` or comparisons is decided
/// once however many of its levels ask.
fn fact<'i>(cx: &Cx<'_>, e: &Expr, info: &'i Info, depth: usize) -> Option<&'i Fold> {
    info.fact
        .get_or_init(|| fact_of(cx, e, info, depth))
        .as_ref()
}

fn fact_of(cx: &Cx<'_>, e: &Expr, info: &Info, depth: usize) -> Option<Fold> {
    if depth > WALK_DEPTH || info.cut || !cx.charge(1) {
        return None;
    }
    let d = depth + 1;
    let ExprKind::Binary { op, l, r } = &e.kind else {
        if let ExprKind::Unary {
            op: JUnOp::Not,
            e: x,
        } = &e.kind
        {
            let (b, effs) = bool_fact(cx, x, info.kids.first()?, d)?;
            return Some(Fold {
                value: Literal::Bool(!b),
                effects: effs,
            });
        }
        return None;
    };
    let [li, ri] = info.kids.as_slice() else {
        return None;
    };
    match op {
        JBinOp::Rem => {
            let (k, kp) = int_literal(r)?;
            if (k != 1 && k != -1) || !is_integral(kp) {
                return None;
            }
            let (xp, effs) = integral_operand(cx, l, li, d)?;
            Some(Fold {
                value: zero(promoted(xp, kp)),
                effects: effs,
            })
        }
        JBinOp::Lt | JBinOp::Ge | JBinOp::Gt | JBinOp::Le => {
            // `(x & m) < 0`, `(x & m) >= 0`, `0 > (x & m)`, `0 <= (x & m)`.
            let masked = match op {
                JBinOp::Lt | JBinOp::Ge if is_zero(r) => {
                    mask(cx, l, li, d).map(|effs| (*op == JBinOp::Ge, effs))
                }
                JBinOp::Gt | JBinOp::Le if is_zero(l) => {
                    mask(cx, r, ri, d).map(|effs| (*op == JBinOp::Le, effs))
                }
                _ => None,
            };
            if let Some((v, effs)) = masked {
                return Some(Fold {
                    value: Literal::Bool(v),
                    effects: effs,
                });
            }
            compare(cx, *op, (l, li), (r, ri), d)
        }
        JBinOp::Eq | JBinOp::Ne => compare(cx, *op, (l, li), (r, ri), d),
        JBinOp::CondAnd | JBinOp::CondOr => {
            let and = *op == JBinOp::CondAnd;
            // `false && r` and `true || r` decide without `r`.
            let left = bool_fact(cx, l, li, d);
            if let Some((b, effs)) = left {
                if b != and {
                    return Some(Fold {
                        value: Literal::Bool(b),
                        effects: effs,
                    });
                }
                // `true && r` is `r`, `false || r` is `r`: decided when `r` is.
                let (rb, reffs) = bool_fact(cx, r, ri, d)?;
                return Some(Fold {
                    value: Literal::Bool(rb),
                    effects: chain(effs, reffs),
                });
            }
            let (rb, reffs) = bool_fact(cx, r, ri, d)?;
            // `l && false` is `false` after `l`, `l || true` is `true` after `l`, when the
            // right operand has no effect (it runs only on one outcome of `l`).
            if rb == and || !reffs.is_empty() || prim_in(cx, li, l) != Some(Prim::Boolean) {
                return None;
            }
            Some(Fold {
                value: Literal::Bool(rb),
                effects: effects(cx, l)?,
            })
        }
        _ => None,
    }
}

/// The fold of comparison `l op r` when one side is decided by a fact and the other is an
/// integral literal or decided too; each operand with its survey.
fn compare(
    cx: &Cx<'_>,
    op: JBinOp,
    (l, li): (&Expr, &Info),
    (r, ri): (&Expr, &Info),
    depth: usize,
) -> Option<Fold> {
    let (lv, leffs, lf) = int_value(cx, l, li, depth)?;
    let (rv, reffs, rf) = int_value(cx, r, ri, depth)?;
    if !lf && !rf {
        // Two literals: a constant expression already, not this pass's.
        return None;
    }
    let v = match op {
        JBinOp::Eq => lv == rv,
        JBinOp::Ne => lv != rv,
        JBinOp::Lt => lv < rv,
        JBinOp::Le => lv <= rv,
        JBinOp::Gt => lv > rv,
        JBinOp::Ge => lv >= rv,
        _ => return None,
    };
    Some(Fold {
        value: Literal::Bool(v),
        effects: chain(leffs, reffs),
    })
}

/// The type of literal `l` (`int`, `long` or `boolean`).
fn literal_type(l: &Literal) -> JType {
    match l {
        Literal::Long(_) => JType::LONG,
        Literal::Bool(_) => JType::BOOLEAN,
        _ => JType::INT,
    }
}

// ---------------------------------------------------------------------------------------
// Constant expressions

/// Whether `e` itself, its operands aside, may be part of a constant expression (JLS
/// §15.29): a non-null literal, a constant variable perhaps (a `final` local or static
/// field of a primitive type or `String`, JLS §4.12.4), an operator, or a primitive or
/// `String` cast. Undecided parts count as constant.
fn own_constant(cx: &Cx<'_>, e: &Expr) -> bool {
    let constant_type = |t: &JType| t.is_primitive() || cx.is_string(t);
    match &e.kind {
        ExprKind::Lit(l) => *l != Literal::Null,
        ExprKind::Local(x) => cx
            .locals
            .get(x.index())
            .is_none_or(|l| l.is_final && constant_type(&l.ty)),
        ExprKind::Field { obj: None, field } => {
            let symbols = cx.symbols();
            let typed = symbols.get_field(*field).is_none_or(|f| {
                symbols.prim(f.ty).is_some()
                    || symbols
                        .get_type_string(f.ty)
                        .and_then(|s| symbols.get_string(s))
                        == Some("Ljava/lang/String;")
            });
            typed
                && cx
                    .program()
                    .resolve_field_decl(*field)
                    .is_none_or(|(_, d)| d.access.is_final())
        }
        // A framework static field without an id: a constant variable perhaps, by its type.
        ExprKind::ExternField { descriptor, .. } => {
            descriptor.len() == 1 || &**descriptor == "Ljava/lang/String;"
        }
        ExprKind::Unary { op, .. } => !op.is_increment(),
        ExprKind::Binary { .. } | ExprKind::Cond { .. } => true,
        ExprKind::Cast { ty, .. } => constant_type(ty),
        // An instance field, a call, a creation and the rest are never constant.
        _ => false,
    }
}

/// Whether `e` may be a constant expression (JLS §15.29): built of non-null literals,
/// constant variables perhaps (`final` locals and static fields of a primitive type or
/// `String`, JLS §4.12.4), and operators and primitive or `String` casts over those.
/// Undecided parts count as constant.
pub(crate) fn maybe_constant(cx: &Cx<'_>, e: &Expr, depth: usize) -> bool {
    if depth > WALK_DEPTH || !cx.charge(1) {
        return true;
    }
    if !own_constant(cx, e) {
        return false;
    }
    let d = depth + 1;
    match &e.kind {
        ExprKind::Unary { e: x, .. } | ExprKind::Cast { e: x, .. } => maybe_constant(cx, x, d),
        ExprKind::Binary { l, r, .. } => maybe_constant(cx, l, d) && maybe_constant(cx, r, d),
        ExprKind::Cond { c, t, e: f } => {
            maybe_constant(cx, c, d) && maybe_constant(cx, t, d) && maybe_constant(cx, f, d)
        }
        _ => true,
    }
}

/// Whether a branch `other` (surveyed as `oi`) of a conditional lets the other branch
/// become an `int` constant without the conditional changing type (JLS §15.25).
fn int_branch_ok(cx: &Cx<'_>, other: &Expr, oi: &Info) -> bool {
    let t = typed_in(cx, oi, other);
    t.sure
        && !matches!(
            cx.unboxed(&t.ty),
            Some(Prim::Byte | Prim::Short | Prim::Char)
        )
}

/// Whether `branch` of a conditional, beside `other` (each with its survey), may become a
/// constant expression: not when it is (or may be) of type `int` beside a narrower branch.
fn branch_room(cx: &Cx<'_>, (branch, bi): (&Expr, &Info), (other, oi): (&Expr, &Info)) -> bool {
    let t = typed_in(cx, bi, branch);
    let int_like = !t.sure || t.ty == JType::INT;
    !int_like || int_branch_ok(cx, other, oi)
}

/// Whether `e` (surveyed as `info`) is a `String` concatenation, or a `+` the rules cannot
/// decide (treated as one).
fn concat(cx: &Cx<'_>, e: &Expr, info: &Info) -> bool {
    matches!(
        e.kind,
        ExprKind::Binary {
            op: JBinOp::Add,
            ..
        }
    ) && {
        let t = typed_in(cx, info, e);
        !t.sure || cx.is_string(&t.ty)
    }
}

// ---------------------------------------------------------------------------------------
// Value folds

/// Whether `e` holds a shape a fact may decide, without typing: the cheap test that picks
/// statements.
fn shape(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Binary {
            op: JBinOp::Rem, r, ..
        } => int_literal(r).is_some_and(|(v, _)| v == 1 || v == -1),
        ExprKind::Binary { op, l, r } if op.is_comparison() => {
            let m = |x: &Expr| {
                matches!(&x.kind, ExprKind::Binary { op: JBinOp::And, l, r }
                    if int_literal(l).is_some_and(|(v, _)| v >= 0)
                        || int_literal(r).is_some_and(|(v, _)| v >= 0))
            };
            (is_zero(r) && m(l)) || (is_zero(l) && m(r))
        }
        _ => false,
    }
}

/// Whether `e` holds a shape a fact may decide, its walk charged to the fuel.
fn holds_shape(cx: &Cx<'_>, e: &Expr) -> bool {
    let mut any = false;
    let w = walk::for_each_expr_in(e, &mut |x| any |= shape(x));
    cx.charge(w.nodes as u64) && (any || w.truncated)
}

/// Folds the decided expressions inside the whole expression `e`, which may become a
/// constant expression only when `room`. Returns whether something changed.
fn fold_root(cx: &Cx<'_>, e: &mut Expr, room: bool) -> bool {
    if cx.out_of_fuel() || !holds_shape(cx, e) {
        return false;
    }
    let info = survey(cx, e);
    fold_value(cx, e, &info, room, 0).0
}

/// Folds the decided expressions inside `e` (surveyed as `info`), which may become a
/// constant expression only when `room`. Returns whether something changed, and whether
/// `e` as it is now may be a constant expression.
///
/// The operands of an operator are folded in evaluation order, each with the room the
/// operator leaves it given its siblings as they are at that moment (an operand folded
/// before counts as folded), so that two operands that each become constant cannot make
/// together a constant the room refuses.
fn fold_value(cx: &Cx<'_>, e: &mut Expr, info: &Info, room: bool, depth: usize) -> (bool, bool) {
    let unchanged = (false, info.konst);
    if depth > WALK_DEPTH || info.cut || !info.shape || cx.out_of_fuel() || !cx.charge(1) {
        return unchanged;
    }
    let d = depth + 1;
    if !matches!(e.kind, ExprKind::Lit(_)) {
        if let Some(f) = fact(cx, e, info, d) {
            if f.effects.is_empty() && room {
                let value = f.value.clone();
                let ty = literal_type(&value);
                walk::replace_expr(e, Expr::lit(value, ty));
                return (true, true);
            }
        }
    }
    // A conditional expression of primitive type with a decided, pure condition.
    if let (ExprKind::Cond { c, t, e: f }, [ci, ti, fi]) = (&e.kind, info.kids.as_slice()) {
        if let Some((b, effs)) = bool_fact(cx, c, ci, d) {
            let (live, li) = if b { (&**t, ti) } else { (&**f, fi) };
            let whole = typed_in(cx, info, e);
            let live_t = typed_in(cx, li, live);
            let constant_ok = room || !li.konst;
            if effs.is_empty()
                && whole.sure
                && whole.ty.is_primitive()
                && live_t.sure
                && live_t.ty == whole.ty
                && constant_ok
            {
                let live = match &mut e.kind {
                    ExprKind::Cond { t, e: f, .. } => walk::take_expr(if b { t } else { f }),
                    _ => return unchanged,
                };
                walk::replace_expr(e, live);
                let (_, konst) = fold_value(cx, e, li, room, d);
                return (true, konst);
            }
        }
    }
    // The room an operand has when its siblings `others` (as they are now) may all be
    // constant: the operator then becomes constant with it.
    let inherit = |others: bool| if others { room } else { true };
    let is_concat = concat(cx, e, info);
    let mut changed = false;
    let mut kids_konst = true;
    let mut kept = None;
    match (&mut e.kind, info.kids.as_slice()) {
        (ExprKind::Binary { l, r, .. }, [li, ri]) => {
            // A concatenation of constants is itself one, folded and interned by javac.
            let lroom = if is_concat {
                !ri.konst
            } else {
                inherit(ri.konst)
            };
            let (cl, kl) = fold_value(cx, l, li, lroom, d);
            let rroom = if is_concat { !kl } else { inherit(kl) };
            let (cr, kr) = fold_value(cx, r, ri, rroom, d);
            changed = cl || cr;
            kids_konst = kl && kr;
            kept = Some([(li, kl), (ri, kr)]);
        }
        (ExprKind::Unary { op, e: x }, [xi]) if !op.is_increment() => {
            (changed, kids_konst) = fold_value(cx, x, xi, room, d);
        }
        (ExprKind::Cast { ty, e: x }, [xi]) => {
            let transparent = ty.is_primitive() || cx.is_string(ty);
            (changed, kids_konst) = fold_value(cx, x, xi, !transparent || room, d);
        }
        (ExprKind::Cond { c, t, e: f }, [ci, ti, fi]) => {
            let croom = inherit(ti.konst && fi.konst);
            let (cc, kc) = fold_value(cx, c, ci, croom, d);
            let troom = inherit(kc && fi.konst) && branch_room(cx, (t, ti), (f, fi));
            let (ct, kt) = fold_value(cx, t, ti, troom, d);
            let froom = inherit(kc && kt) && branch_room(cx, (f, fi), (t, ti));
            let (cf, kf) = fold_value(cx, f, fi, froom, d);
            changed = cc || ct || cf;
            kids_konst = kc && kt && kf;
        }
        (ExprKind::Cond { .. } | ExprKind::Binary { .. } | ExprKind::Cast { .. }, _) => {
            // A survey that does not match its node (never the case): left alone.
            return unchanged;
        }
        _ => {
            // Every other expression is never a constant: its operands may become ones.
            let mut kids = info.kids.iter();
            walk::expr_parts_mut(e, &mut |p| {
                if let (PartMut::Expr(x), Some(xi)) = (p, kids.next()) {
                    let (c, k) = fold_value(cx, x, xi, true, d);
                    changed |= c;
                    kids_konst &= k;
                }
            });
        }
    }
    if !changed {
        return unchanged;
    }
    let mut konst = own_constant(cx, e) && kids_konst;
    if let Some(kids) = kept {
        if let Some(k) = drop_neutral(cx, e, kids, room) {
            konst = k;
        }
    }
    (true, konst)
}

/// `true && r` and `false || r` are `r`, `l && true` and `l || false` are `l`, for operands of
/// the primitive type `boolean` (a `Boolean` operand would change the expression's type):
/// the operand is evaluated as before and gives the value. Used where a fact made one
/// operand a literal. The operand kept may be a constant expression only when `room`.
/// `kids` are the operands' surveys, each with whether it may now be a constant
/// expression. Returns whether the kept operand may be one, when it was kept.
fn drop_neutral(cx: &Cx<'_>, e: &mut Expr, kids: [(&Info, bool); 2], room: bool) -> Option<bool> {
    let ExprKind::Binary {
        op: op @ (JBinOp::CondAnd | JBinOp::CondOr),
        l,
        r,
    } = &mut e.kind
    else {
        return None;
    };
    let neutral = *op == JBinOp::CondAnd;
    let lit = |x: &Expr| match x.kind {
        ExprKind::Lit(Literal::Bool(b)) => Some(b),
        _ => None,
    };
    let [left, right] = kids;
    let (keep, (ki, konst)) = match (lit(l), lit(r)) {
        (Some(b), _) if b == neutral => (r, right),
        (_, Some(b)) if b == neutral => (l, left),
        _ => return None,
    };
    if prim_in(cx, ki, keep) != Some(Prim::Boolean) || (!room && konst) {
        return None;
    }
    let keep = walk::take_expr(keep);
    walk::replace_expr(e, keep);
    Some(konst)
}

/// Folds the values of the expressions statement `s` holds directly (nested statements are
/// their lists' own).
fn fold_stmt(cx: &Cx<'_>, s: &mut Stmt) -> bool {
    let mut changed = false;
    match s {
        Stmt::Declare {
            local,
            init: Some(e),
        } => {
            let final_local = cx.locals.get(local.index()).is_none_or(|l| l.is_final);
            changed |= fold_root(cx, e, !final_local);
        }
        Stmt::If { cond, .. }
        | Stmt::While { cond, .. }
        | Stmt::DoWhile { cond, .. }
        | Stmt::For {
            cond: Some(cond), ..
        }
        | Stmt::Assert { cond, .. } => {
            changed |= fold_root(cx, cond, false);
            if let Stmt::For { update, .. } = s {
                for u in update {
                    changed |= fold_root(cx, u, true);
                }
            }
            if let Stmt::Assert {
                message: Some(m), ..
            } = s
            {
                changed |= fold_root(cx, m, true);
            }
        }
        _ => {
            walk::stmt_parts_mut(s, &mut |p| {
                if let PartMut::Expr(e) = p {
                    changed |= fold_root(cx, e, true);
                }
            });
        }
    }
    changed
}

// ---------------------------------------------------------------------------------------
// Conditions

/// Whether `stmts` declare a local or anonymous class anywhere (or the walk was cut short).
fn declares_class(stmts: &[Stmt]) -> bool {
    let hit = std::cell::Cell::new(false);
    let w = walk::for_each_node(
        stmts,
        &mut |s| hit.set(hit.get() || matches!(s, Stmt::LocalClass(_))),
        &mut |e| hit.set(hit.get() || matches!(e.kind, ExprKind::New { body: Some(_), .. })),
    );
    hit.get() || w.truncated
}

/// What an `if` with a decided condition becomes: the effects of its condition and its live
/// branch.
struct Decided {
    effects: Vec<Expr>,
    live: Vec<Stmt>,
}

/// The decision of `if (cond) { then } else { else_ }` when a fact decides `cond` and the
/// dead branch declares no class.
fn decide(cx: &Cx<'_>, s: Stmt) -> Result<Decided, Box<Stmt>> {
    let Stmt::If { cond, then, else_ } = s else {
        return Err(Box::new(s));
    };
    let mut any = false;
    walk::for_each_expr_in(&cond, &mut |x| any |= shape(x));
    let decided = if any {
        let info = survey(cx, &cond);
        bool_fact(cx, &cond, &info, 0)
    } else {
        None
    };
    let Some((b, effs)) = decided else {
        return Err(Box::new(Stmt::If { cond, then, else_ }));
    };
    let (live, dead) = if b { (then, else_) } else { (else_, then) };
    if declares_class(&dead) {
        let (then, else_) = if b { (live, dead) } else { (dead, live) };
        return Err(Box::new(Stmt::If { cond, then, else_ }));
    }
    Ok(Decided {
        effects: effs,
        live,
    })
}

/// Rewrites the statements of `list`.
fn tidy_list(cx: &Cx<'_>, list: &mut Vec<Stmt>, at: ListAt) -> bool {
    if at.kind == ListKind::ForInit || cx.out_of_fuel() {
        return false;
    }
    let mut any = false;
    for s in list.iter() {
        s.for_each_expr(|e| {
            walk::for_each_expr_in(e, &mut |x| any |= shape(x));
        });
        if let Stmt::Labeled { stmt, .. } = s {
            stmt.for_each_expr(|e| {
                walk::for_each_expr_in(e, &mut |x| any |= shape(x));
            });
        }
    }
    if !any {
        return false;
    }
    let mut changed = false;
    let mut upcoming = Upcoming::new(&cx.locals, cx.symbols());
    let mut stack = std::mem::take(list);
    stack.reverse();
    let mut out: Vec<Stmt> = Vec::with_capacity(stack.len());
    while let Some(mut s) = stack.pop() {
        upcoming.taken(&s, |n| cx.charge(n));
        if cx.out_of_fuel() {
            out.push(s);
            break;
        }
        match s {
            Stmt::If { .. } => match decide(cx, s) {
                Ok(Decided { effects, live }) => {
                    changed = true;
                    out.extend(effects.into_iter().map(Stmt::Expr));
                    if live.is_empty() {
                        continue;
                    }
                    let splice = if at.kind == ListKind::Case {
                        !declares_at_top(&live)
                    } else {
                        upcoming.may_widen(&live, &stack, |n| cx.charge(n))
                    };
                    if splice {
                        out.extend(live);
                    } else {
                        out.push(Stmt::Nested(live));
                    }
                }
                Err(mut s) => {
                    changed |= fold_stmt(cx, &mut s);
                    out.push(*s);
                }
            },
            Stmt::Labeled { label, stmt } if matches!(*stmt, Stmt::If { .. }) => {
                match decide(cx, *stmt) {
                    Ok(Decided { effects, live }) => {
                        changed = true;
                        out.extend(effects.into_iter().map(Stmt::Expr));
                        out.push(Stmt::Labeled {
                            label,
                            stmt: Box::new(Stmt::Nested(live)),
                        });
                    }
                    Err(mut inner) => {
                        changed |= fold_stmt(cx, &mut inner);
                        out.push(Stmt::Labeled { label, stmt: inner });
                    }
                }
            }
            Stmt::Labeled { label, mut stmt } => {
                changed |= fold_stmt(cx, &mut stmt);
                out.push(Stmt::Labeled { label, stmt });
            }
            _ => {
                changed |= fold_stmt(cx, &mut s);
                out.push(s);
            }
        }
    }
    out.extend(stack.into_iter().rev());
    // Splicing never deepens the list, and a block keeps the depth of the `if` it replaced.
    *list = out;
    changed
}

impl Pass for IntegralFacts {
    fn name(&self) -> &'static str {
        "integral facts"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let has = |stmts: &[Stmt]| walk::any_expr(stmts, shape);
        let bodies = rewrite_code(
            unit,
            facts,
            fuel,
            |m| has(&m.body.stmts),
            |s| has(&s.body.stmts),
            |cx, stmts| {
                let cx: &Cx<'_> = cx;
                rewrite_lists(stmts, ListKind::Body, &mut |list, at| {
                    tidy_list(cx, list, at)
                })
                .0
            },
        );
        // Field initialisers and enum constant arguments: the value form only. The
        // initialiser of a `final` field may not become a constant expression (it would make
        // the field a constant variable, which javac inlines); an argument may.
        let inits = rewrite_inits(unit, facts, fuel, |cx, e, _| {
            let cx: &Cx<'_> = cx;
            fold_root(cx, e, !cx.is_final_field_init())
        });
        bodies | inits
    }
}

#[cfg(test)]
mod tests {
    use super::{promoted, zero};
    use dexrs_ast::Literal;
    use dexrs_model::Prim;

    #[test]
    fn remainders_by_one_are_zero_of_the_promoted_type() {
        assert_eq!(zero(promoted(Prim::Char, Prim::Int)), Literal::Int(0));
        assert_eq!(zero(promoted(Prim::Int, Prim::Long)), Literal::Long(0));
        assert_eq!(zero(promoted(Prim::Long, Prim::Byte)), Literal::Long(0));
        // Java's remainder by -1 is 0 for the minimum values too (JLS §15.17.3).
        assert_eq!(i32::MIN.wrapping_rem(-1), 0);
        assert_eq!(i64::MIN.wrapping_rem(-1), 0);
    }
}
