//! The boxing pass: `Integer.valueOf(x)`, `x.intValue()` and the like are the conversions
//! Java inserts by itself (`docs/DECOMPILE.md` §8, JLS §5.1.7, §5.1.8).
//!
//! A box call is dropped where its value meets a reference type the box class converts
//! to (an assignment, an initialiser, a `return`, an argument, an array element), its
//! operand being exactly the box's primitive; an unbox call where its value meets a
//! primitive type the box's primitive widens to, or a numeric, boolean or index operand,
//! its receiver being exactly the box class. An argument changes only when the method has
//! no other overload that could take it, `==` and `!=` lose an unboxing only against a
//! primitive operand, and `+` only when no operand is a `String`. Nothing changes as a
//! branch of a conditional expression, whose type the change could alter.
//!
//! **Widened** ([`WidenedBoxing`], the tidy pass "boxing (widened)" of `docs/DECOMPILE.md`
//! §8.1): the same rewrites, and two more slots where Java inserts exactly the conversion.
//! An argument of a method that has other overloads changes when the call still resolves to
//! the same method with the changed argument types ([`resolves_to`]: a complete overload
//! set, every argument typed; `list.remove(i.intValue())` keeps its call, since
//! `list.remove(i)` calls `remove(Object)`, and `sb.append(Integer.valueOf(i))` keeps its
//! box, since `sb.append(i)` calls `append(int)`). The right operand of a compound
//! assignment to a numeric (or `boolean`, for `&=`, `|=`, `^=`) variable or its box loses
//! an unboxing, which the operator's binary numeric promotion performs (JLS §15.26.2); a
//! `String` `+=` is a concatenation and keeps it. An unboxing R8 bound to `Number`
//! (`Number.intValue()` on an `Integer` receiver, member rebinding) counts as the box's own:
//! it dispatches to `Integer.intValue()`, which is what the conversion calls. Against a
//! primitive left operand, `==` and `!=` drop the right operand's unboxing when the left has
//! none to drop (`i != p.first.intValue()`). An unbox whose value is unused stays (it is a
//! null check), as do the exclusions above: `==` and `!=` keep a primitive operand, string
//! concatenation keeps `.xxxValue()` (it would print `null` instead of throwing).

use dexrs_ast::{Expr, ExprKind, JBinOp, JType, JUnOp, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{InvokeKind, MethodId, Prim, Subtype, TypeId};

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_inits, rewrite_methods};
use crate::expr::overload::{arg_types, has_rival, resolves_to, searched_class};
use crate::expr::util::{as_call, method_is, prim_desc, prim_of_box, type_desc};
use crate::facts::UnitFacts;
use crate::typing::{Typed, widens_prim};
use crate::walk;

/// Box and unbox calls Java would insert itself.
pub(crate) struct Boxing;

/// The widened boxing pass of the tidy passes ("boxing (widened)", `docs/DECOMPILE.md`
/// §8.1): [`Boxing`] with the overloaded arguments and compound assignments of the module
/// documentation.
pub(crate) struct WidenedBoxing;

/// The primitive and operand of a box call `Box.valueOf(x)`.
pub(crate) fn box_call<'e>(cx: &Cx<'_>, e: &'e Expr) -> Option<(Prim, &'e Expr)> {
    let ExprKind::Call {
        recv: None,
        kind: InvokeKind::Static,
        ..
    } = &e.kind
    else {
        return None;
    };
    let (m, _, [x]) = as_call(e)? else {
        return None;
    };
    let symbols = cx.symbols();
    let class = symbols.get_method(m)?.class;
    let class_desc = type_desc(symbols, class)?;
    let p = prim_of_box(class_desc)?;
    method_is(symbols, m, "valueOf", &[prim_desc(p)], class_desc).then_some((p, x))
}

/// The unboxing method name for primitive `p` (zero allocation).
const fn unbox_method_name(p: Prim) -> &'static str {
    match p {
        Prim::Boolean => "booleanValue",
        Prim::Byte => "byteValue",
        Prim::Short => "shortValue",
        Prim::Char => "charValue",
        Prim::Int => "intValue",
        Prim::Long => "longValue",
        Prim::Float => "floatValue",
        Prim::Double => "doubleValue",
        Prim::Void => "",
    }
}

/// The primitive whose unboxing method `m` is: `Box.xValue()` of a box class, or (`widened`)
/// `Number.xValue()` for one of `Number`'s six, which R8 binds unboxing calls to (member
/// rebinding) and which dispatches to the box's own method on a box receiver.
fn unbox_method(cx: &Cx<'_>, m: dexrs_model::MethodId, widened: bool) -> Option<Prim> {
    let symbols = cx.symbols();
    let class_desc = type_desc(symbols, symbols.get_method(m)?.class)?;
    let p = match prim_of_box(class_desc) {
        Some(p) => p,
        None if widened && class_desc == "Ljava/lang/Number;" => {
            let name = crate::expr::util::method_name(symbols, m)?;
            match name {
                "byteValue" => Prim::Byte,
                "shortValue" => Prim::Short,
                "intValue" => Prim::Int,
                "longValue" => Prim::Long,
                "floatValue" => Prim::Float,
                "doubleValue" => Prim::Double,
                _ => return None,
            }
        }
        None => return None,
    };
    method_is(symbols, m, unbox_method_name(p), &[], prim_desc(p)).then_some(p)
}

/// The primitive and receiver of an unbox call `x.intValue()` on a receiver whose type
/// is exactly the box class (`widened`: through `Number.intValue()` too).
pub(crate) fn unbox_call<'e>(cx: &Cx<'_>, e: &'e Expr, widened: bool) -> Option<(Prim, &'e Expr)> {
    let (m, Some(recv), []) = as_call(e)? else {
        return None;
    };
    let p = unbox_method(cx, m, widened)?;
    let t = cx.sure_type(recv)?;
    matches!(&t, JType::Class { ty, .. } if Some(*ty) == cx.box_of(p)).then_some((p, recv))
}

/// Whether `e` has the shape of a box call `X.valueOf(x)` or an unbox call `x.xValue()` of
/// a box class, without typing its receiver: the cheap test before a call's overload set is
/// looked at.
fn conversion_shape(cx: &Cx<'_>, e: &Expr, widened: bool) -> bool {
    if box_call(cx, e).is_some() {
        return true;
    }
    let Some((m, Some(_), [])) = as_call(e) else {
        return false;
    };
    unbox_method(cx, m, widened).is_some()
}

/// What a slot requires of the value in it.
#[derive(Clone, Copy, Debug)]
enum Want<'t> {
    /// A value of this type (assignment or invocation context).
    Type(&'t JType),
    /// A numeric or boolean operand, or an array index.
    Operand,
}

/// The operand `x` of a box call `B.valueOf(x)` whose value Java unboxes again at once,
/// when `x` has exactly the box's primitive and is no constant expression: the pair
/// changes neither the value (`valueOf` never returns `null`, and unboxing returns the
/// boxed value) nor the type, and `x` alone stays as non-constant as the call was (widened
/// only).
fn boxed_operand<'e>(cx: &Cx<'_>, p: dexrs_model::Prim, x: &'e Expr) -> Option<&'e Expr> {
    (cx.sure_type(x) == Some(JType::Prim(p)) && !crate::tidy::facts::maybe_constant(cx, x, 0))
        .then_some(x)
}

/// `B.valueOf(x).pValue()` (`p` the box's primitive, or `Number.pValue()` of an exactly
/// typed box, widened): `x`, wherever it stands, under [`boxed_operand`]'s condition.
fn box_unbox_pair(cx: &Cx<'_>, e: &Expr) -> Option<Expr> {
    let (p, recv) = unbox_call(cx, e, true)?;
    let (q, x) = box_call(cx, recv)?;
    if p != q {
        return None;
    }
    boxed_operand(cx, p, x).cloned()
}

/// Drops the box or unbox call in `slot` when `want` makes Java insert it; `widened` for
/// the tidy pass.
fn strip(cx: &Cx<'_>, slot: &mut Expr, want: Want<'_>, widened: bool) -> bool {
    if let Some((p, x)) = box_call(cx, slot) {
        let Want::Type(t) = want else {
            // Widened: a box call whose value an operand slot unboxes again is its operand.
            if let Some(x) = widened.then(|| boxed_operand(cx, p, x)).flatten() {
                let x = x.clone();
                walk::replace_expr(slot, x);
                return true;
            }
            return false;
        };
        if let JType::Prim(q) = t {
            // Widened: a box call in a primitive slot is unboxed again and widened to `q`.
            if let Some(x) = (widened && widens_prim(p, *q))
                .then(|| boxed_operand(cx, p, x))
                .flatten()
            {
                let x = x.clone();
                walk::replace_expr(slot, x);
                return true;
            }
            return false;
        }
        if !t.is_reference() || cx.sure_type(x) != Some(JType::Prim(p)) {
            return false;
        }
        let Some(b) = cx.box_of(p) else {
            return false;
        };
        if cx.subtype(&JType::class(b), t) != Subtype::Yes {
            return false;
        }
        let x = x.clone();
        walk::replace_expr(slot, x);
        return true;
    }
    if let Some((p, recv)) = unbox_call(cx, slot, widened) {
        let ok = match want {
            Want::Type(JType::Prim(q)) => widens_prim(p, *q),
            Want::Type(_) => false,
            Want::Operand => true,
        };
        if !ok {
            return false;
        }
        let recv = recv.clone();
        walk::replace_expr(slot, recv);
        return true;
    }
    false
}

/// Whether `e` is typed (surely) as a primitive.
fn primitive(t: &Typed) -> bool {
    t.sure && t.ty.is_primitive()
}

/// The parameter types of a call's arguments.
struct ArgTargets {
    /// The parameter type of each argument.
    params: Vec<JType>,
    /// The method and searched class whose resolution a changed argument must keep, when the
    /// call has rivals (widened only); `None` when no other overload could take it.
    recheck: Option<(MethodId, Option<TypeId>)>,
}

/// The parameter types of a call's arguments, when the call's overload set leaves no room
/// for another method to take a changed argument, or (`widened`) when it has rivals, which
/// a change must then be re-checked against.
fn arg_targets(cx: &Cx<'_>, e: &Expr, widened: bool) -> Option<ArgTargets> {
    let (m, kind, recv, type_args, args) = match &e.kind {
        ExprKind::Call {
            recv,
            target,
            kind,
            type_args,
            args,
        } => (
            target.method()?,
            *kind,
            recv.as_deref(),
            type_args.as_slice(),
            args,
        ),
        ExprKind::New {
            ctor: Some(c),
            args,
            ..
        } => (*c, InvokeKind::Direct, None, &[][..], args),
        _ => return None,
    };
    let searched = searched_class(cx, e);
    let recheck = match has_rival(cx, m, searched, args.len())? {
        false => None,
        true if widened => Some((m, searched)),
        true => return None,
    };
    let (params, varargs) = cx.with_typer(|t| {
        let r = recv.map(|r| t.call_receiver(r, m));
        t.params_of(m, kind, r.as_ref(), type_args, args)
    })?;
    if varargs || params.len() != args.len() || params.iter().any(|p| !p.sure) {
        return None;
    }
    Some(ArgTargets {
        params: params.into_iter().map(|p| p.ty).collect(),
        recheck,
    })
}

/// Drops the conversions of `args` that their parameter types make Java insert; with
/// `recheck`, only when the call still resolves to the same method afterwards (all of them
/// or none).
fn strip_args(cx: &Cx<'_>, args: &mut [Expr], targets: &ArgTargets, widened: bool) -> bool {
    let Some((m, searched)) = targets.recheck else {
        let mut changed = false;
        for (a, t) in args.iter_mut().zip(&targets.params) {
            changed |= strip(cx, a, Want::Type(t), widened);
        }
        return changed;
    };
    let mut trial: Vec<Expr> = args.to_vec();
    let mut any = false;
    for (a, t) in trial.iter_mut().zip(&targets.params) {
        any |= strip(cx, a, Want::Type(t), widened);
    }
    if !any || !resolves_to(cx, m, searched, &arg_types(cx, &trial)) {
        return false;
    }
    for (a, t) in args.iter_mut().zip(trial) {
        *a = t;
    }
    true
}

/// Whether the right operand of compound assignment `target op= ..` is an operand of
/// binary numeric promotion (or of a `boolean` `&`, `|`, `^`), where an unboxing is the
/// conversion Java inserts: the variable is numeric or `boolean` (or a box of one), never a
/// `String` (`+=` concatenates).
fn compound_operand(cx: &Cx<'_>, op: JBinOp, target: &Expr) -> bool {
    if !(op.is_arithmetic() || op.is_shift() || op.is_bitwise()) {
        return false;
    }
    let t = cx.typed(target);
    if !t.sure {
        return false;
    }
    match cx.unboxed(&t.ty) {
        Some(Prim::Boolean) => op.is_bitwise(),
        Some(Prim::Void) | None => false,
        Some(_) => true,
    }
}

/// Rewrites the operand slots of expression `e` (its operands were rewritten already);
/// `widened` for the tidy pass's slots.
fn rewrite_expr(cx: &Cx<'_>, e: &mut Expr, widened: bool) -> bool {
    if widened {
        if let Some(x) = box_unbox_pair(cx, e) {
            walk::replace_expr(e, x);
            return true;
        }
    }
    let mut changed = false;
    let targets = match &e.kind {
        ExprKind::Call { args, .. } | ExprKind::New { args, .. }
            if args.iter().any(|a| conversion_shape(cx, a, widened)) =>
        {
            arg_targets(cx, e, widened)
        }
        _ => None,
    };
    let compound = match &e.kind {
        ExprKind::Assign {
            target,
            op: Some(op),
            value,
        } if widened && conversion_shape(cx, value, widened) => compound_operand(cx, *op, target),
        _ => false,
    };
    match &mut e.kind {
        ExprKind::Binary { op, l, r } => {
            let op = *op;
            if matches!(op, JBinOp::Eq | JBinOp::Ne) {
                // Unboxing one side only, against a primitive, keeps a numeric comparison.
                if primitive(&cx.typed(r)) {
                    let left = strip(cx, l, Want::Operand, widened);
                    // Widened: when the left side had nothing to drop, the right side may
                    // drop its own against a primitive left side (`i != p.first.intValue()`).
                    changed |= left
                        || (widened
                            && primitive(&cx.typed(l))
                            && strip(cx, r, Want::Operand, widened));
                } else if primitive(&cx.typed(l)) {
                    changed |= strip(cx, r, Want::Operand, widened);
                }
            } else if op == JBinOp::Add {
                let lt = cx.typed(l);
                let rt = cx.typed(r);
                if lt.sure && rt.sure && !cx.is_string(&lt.ty) && !cx.is_string(&rt.ty) {
                    changed |= strip(cx, l, Want::Operand, widened);
                    changed |= strip(cx, r, Want::Operand, widened);
                }
            } else if op.is_arithmetic()
                || op.is_shift()
                || op.is_bitwise()
                || op.is_comparison()
                || matches!(op, JBinOp::CondAnd | JBinOp::CondOr)
            {
                changed |= strip(cx, l, Want::Operand, widened);
                changed |= strip(cx, r, Want::Operand, widened);
            }
        }
        ExprKind::Unary { op, e: x } if !op.is_increment() => {
            if matches!(op, JUnOp::Neg | JUnOp::Plus | JUnOp::BitNot | JUnOp::Not) {
                changed |= strip(cx, x, Want::Operand, widened);
            }
        }
        ExprKind::Cond { c, .. } => changed |= strip(cx, c, Want::Operand, widened),
        ExprKind::ArrayIndex { idx, .. } => changed |= strip(cx, idx, Want::Operand, widened),
        ExprKind::Assign {
            target,
            op: None,
            value,
        } => {
            if let Some(t) = cx.sure_type(target) {
                changed |= strip(cx, value, Want::Type(&t), widened);
            }
        }
        ExprKind::Assign {
            op: Some(_), value, ..
        } => {
            if compound {
                changed |= strip(cx, value, Want::Operand, widened);
            }
        }
        ExprKind::Call { args, .. } | ExprKind::New { args, .. } => {
            if let Some(targets) = &targets {
                changed |= strip_args(cx, args, targets, widened);
            }
        }
        ExprKind::NewArray { ty, dims, init } => {
            for d in dims.iter_mut() {
                changed |= strip(cx, d, Want::Operand, widened);
            }
            if let (Some(c), Some(items)) = (ty.component().cloned(), init) {
                for x in items.iter_mut() {
                    changed |= strip(cx, x, Want::Type(&c), widened);
                }
            }
        }
        _ => {}
    }
    changed
}

/// Rewrites the slots statements hold directly: initialisers, returns, conditions and
/// switch subjects.
fn rewrite_stmts(cx: &Cx<'_>, stmts: &mut Vec<Stmt>, widened: bool) -> bool {
    let ret = cx.method().map(|m| m.ret.clone());
    crate::expr::util::rewrite_lists_in_context(stmts, &mut |list, in_lambda| {
        let mut changed = false;
        for s in list.iter_mut() {
            match s {
                Stmt::Declare {
                    local,
                    init: Some(e),
                } => {
                    if let Some(t) = cx.local_type(*local).cloned() {
                        changed |= strip(cx, e, Want::Type(&t), widened);
                    }
                }
                Stmt::Return(Some(e)) if !in_lambda => {
                    if let Some(t) = ret.as_ref().filter(|t| !t.is_void()) {
                        changed |= strip(cx, e, Want::Type(t), widened);
                    }
                }
                Stmt::If { cond, .. }
                | Stmt::While { cond, .. }
                | Stmt::DoWhile { cond, .. }
                | Stmt::For {
                    cond: Some(cond), ..
                } => changed |= strip(cx, cond, Want::Operand, widened),
                Stmt::Switch { subject, .. } => {
                    changed |= strip(cx, subject, Want::Operand, widened);
                }
                _ => {}
            }
        }
        changed
    })
    .0
}

/// Whether `stmts` holds a call that could be a box or unbox call.
fn has_candidate(stmts: &[Stmt]) -> bool {
    walk::any_expr(
        stmts,
        |e| matches!(&e.kind, ExprKind::Call { args, recv, .. } if args.len() + usize::from(recv.is_some()) == 1),
    )
}

/// Runs the boxing rewrites over every body and initialiser of `unit`; `widened` for the
/// tidy pass.
fn run_boxing(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel, widened: bool) -> bool {
    let a = rewrite_methods(
        unit,
        facts,
        fuel,
        |m| has_candidate(&m.body.stmts),
        |cx, stmts| {
            let cx: &Cx<'_> = cx;
            let x = walk::rewrite_exprs(stmts, |e| rewrite_expr(cx, e, widened)).changed;
            let y = rewrite_stmts(cx, stmts, widened);
            x | y
        },
    );
    let b = rewrite_inits(unit, facts, fuel, |cx, e, target| {
        let cx: &Cx<'_> = cx;
        let mut changed = walk::rewrite_expr_tree(e, |x| rewrite_expr(cx, x, widened)).changed;
        if let Some(t) = target {
            changed |= strip(cx, e, Want::Type(t), widened);
        }
        changed
    });
    a | b
}

impl Pass for Boxing {
    fn name(&self) -> &'static str {
        "boxing"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        run_boxing(unit, facts, fuel, false)
    }

    fn run_tracking(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
    ) -> Option<(bool, Vec<MethodId>)> {
        Some(crate::expr::cx::track_pass(|| self.run(unit, facts, fuel)))
    }
}

impl Pass for WidenedBoxing {
    fn name(&self) -> &'static str {
        "boxing (widened)"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        run_boxing(unit, facts, fuel, true)
    }

    fn run_tracking(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
    ) -> Option<(bool, Vec<MethodId>)> {
        Some(crate::expr::cx::track_pass(|| self.run(unit, facts, fuel)))
    }
}
