//! Expression lowering for Java ASTs in JLS §15.7 evaluation order (`docs/VERIFY.md` §2.1).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;

use dexrs_ast::{
    Expr, ExprKind, JBinOp, JRefQualifier, JType, JTypeArg, JTypeVarOwner, JUnOp, LambdaBody,
    LambdaOrigin, Literal, LocalId, LocalRole, Provenance, SynthMethodAst,
};
use dexrs_ir::{
    BinOp, CmpOp, Cond, ConstValue, ElemKind, ExternField, ExternMethod, FieldTarget, Fuel,
    InvokeKind, InvokeTarget, NumKind, TypeHint, UnOp,
};
use dexrs_model::{ClassId, FieldId, MethodId, Prim, Subtype, Symbols, TypeId};
use dexrs_types::signature::{
    ClassSignature, MethodSignature, SigClass, SigType, SigTypeArg, parse_class, parse_field,
    parse_method,
};

use super::lower::MethodLowerer;
use super::{
    JavaUnitCx, PendingLambda, elem_kind_of_jtype, erase_jtype, field_elem_kind, jdk_invoke_target,
    lookup_ctor, prim_desc, ssa_to_unverified, type_hint_of_jtype, type_hint_of_type_id,
};
use crate::Unverified;
use crate::ssa::{DraftBlock, DraftOp, DraftVal, VarKey};

/// Lowers `expr` as a branch condition jumping to `true_b` or `false_b` (short-circuiting `&&`,
/// `||`, `!`, and comparisons directly into control flow without boolean phis).
pub(crate) fn lower_cond<'a>(
    low: &mut MethodLowerer<'a, '_>,
    expr: &'a Expr,
    true_b: DraftBlock,
    false_b: DraftBlock,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    low.with_depth(|low| lower_cond_inner(low, expr, true_b, false_b, fuel))
}

fn lower_cond_inner<'a>(
    low: &mut MethodLowerer<'a, '_>,
    expr: &'a Expr,
    true_b: DraftBlock,
    false_b: DraftBlock,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    fuel.consume(1).map_err(|_| Unverified::Budget)?;
    match &expr.kind {
        ExprKind::Lit(Literal::Bool(true)) => {
            low.ssa
                .terminate_goto(true_b, expr.prov)
                .map_err(ssa_to_unverified)?;
            Ok(())
        }
        ExprKind::Lit(Literal::Bool(false)) => {
            low.ssa
                .terminate_goto(false_b, expr.prov)
                .map_err(ssa_to_unverified)?;
            Ok(())
        }
        ExprKind::Unary {
            op: JUnOp::Not,
            e: inner,
        } => lower_cond(low, inner, false_b, true_b, fuel),
        ExprKind::Binary {
            op: JBinOp::CondAnd,
            l,
            r,
        } => {
            let rhs_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            lower_cond(low, l, rhs_b, false_b, fuel)?;
            low.ssa.seal_block(rhs_b, fuel).map_err(ssa_to_unverified)?;
            low.ssa.switch_to(rhs_b);
            lower_cond(low, r, true_b, false_b, fuel)
        }
        ExprKind::Binary {
            op: JBinOp::CondOr,
            l,
            r,
        } => {
            let rhs_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            lower_cond(low, l, true_b, rhs_b, fuel)?;
            low.ssa.seal_block(rhs_b, fuel).map_err(ssa_to_unverified)?;
            low.ssa.switch_to(rhs_b);
            lower_cond(low, r, true_b, false_b, fuel)
        }
        ExprKind::Binary { op, l, r } if op.is_comparison() => {
            lower_comparison_branch(low, *op, l, r, true_b, false_b, expr.prov, fuel)
        }
        _ => {
            let v = lower_expr_to_type(low, expr, &JType::BOOLEAN, fuel)?;
            low.ssa
                .terminate_if(Cond::Ne, v, None, true_b, false_b, expr.prov)
                .map_err(ssa_to_unverified)?;
            Ok(())
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "expression lowering carries AST node fields plus lowerer, provenance, and fuel"
)]
fn lower_comparison_branch<'a>(
    low: &mut MethodLowerer<'a, '_>,
    op: JBinOp,
    l: &'a Expr,
    r: &'a Expr,
    true_b: DraftBlock,
    false_b: DraftBlock,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    let is_ref_eq =
        matches!(op, JBinOp::Eq | JBinOp::Ne) && l.ty.is_reference() && r.ty.is_reference();
    if is_ref_eq {
        let lv = lower_expr_no_erasure(low, l, fuel)?;
        let rv = lower_expr_no_erasure(low, r, fuel)?;
        let cond = if op == JBinOp::Eq { Cond::Eq } else { Cond::Ne };
        low.ssa
            .terminate_if(cond, lv, Some(rv), true_b, false_b, prov)
            .map_err(ssa_to_unverified)?;
        return Ok(());
    }

    // Primitive (or unboxed numeric/boolean) comparison.
    let lp = unboxed_prim(low.cx.symbols(), &l.ty);
    let rp = unboxed_prim(low.cx.symbols(), &r.ty);
    if lp == Some(Prim::Boolean) && rp == Some(Prim::Boolean) {
        let lv = lower_expr_to_type(low, l, &JType::BOOLEAN, fuel)?;
        let rv = lower_expr_to_type(low, r, &JType::BOOLEAN, fuel)?;
        let cond = if op == JBinOp::Eq { Cond::Eq } else { Cond::Ne };
        low.ssa
            .terminate_if(cond, lv, Some(rv), true_b, false_b, prov)
            .map_err(ssa_to_unverified)?;
        return Ok(());
    }

    let promoted = binary_numeric_promotion(lp.unwrap_or(Prim::Int), rp.unwrap_or(Prim::Int));
    let lv = lower_expr_to_type(low, l, &JType::Prim(promoted), fuel)?;
    let rv = lower_expr_to_type(low, r, &JType::Prim(promoted), fuel)?;
    match promoted {
        Prim::Long => {
            let cmp = low
                .ssa
                .emit_val(TypeHint::Prim(Prim::Int), None, prov, fuel, |dst| {
                    DraftOp::Compare {
                        dst,
                        op: CmpOp::CmpLong,
                        lhs: lv,
                        rhs: rv,
                    }
                })
                .map_err(ssa_to_unverified)?;
            let cond = jbinop_to_cond(op);
            low.ssa
                .terminate_if(cond, cmp, None, true_b, false_b, prov)
                .map_err(ssa_to_unverified)?;
        }
        Prim::Float | Prim::Double => {
            // NaN semantics (docs/STRUCTURE.md §2 step 5):
            // `a < b`, `a <= b` use `cmpg` (`< 0`, `<= 0` -> NaN is false);
            // `a > b`, `a >= b` use `cmpl` (`> 0`, `>= 0` -> NaN is false);
            // `a == b` uses `cmpl`/`cmpg == 0` (NaN is false);
            // `a != b` uses `cmpl`/`cmpg != 0` (NaN is true).
            let cmp_op = match (promoted, op) {
                (Prim::Float, JBinOp::Lt | JBinOp::Le) => CmpOp::CmpgFloat,
                (Prim::Float, _) => CmpOp::CmplFloat,
                (Prim::Double, JBinOp::Lt | JBinOp::Le) => CmpOp::CmpgDouble,
                (Prim::Double, _) => CmpOp::CmplDouble,
                _ => unreachable!(),
            };
            let cmp = low
                .ssa
                .emit_val(TypeHint::Prim(Prim::Int), None, prov, fuel, |dst| {
                    DraftOp::Compare {
                        dst,
                        op: cmp_op,
                        lhs: lv,
                        rhs: rv,
                    }
                })
                .map_err(ssa_to_unverified)?;
            let cond = jbinop_to_cond(op);
            low.ssa
                .terminate_if(cond, cmp, None, true_b, false_b, prov)
                .map_err(ssa_to_unverified)?;
        }
        _ => {
            let cond = jbinop_to_cond(op);
            low.ssa
                .terminate_if(cond, lv, Some(rv), true_b, false_b, prov)
                .map_err(ssa_to_unverified)?;
        }
    }
    Ok(())
}

fn jbinop_to_cond(op: JBinOp) -> Cond {
    match op {
        JBinOp::Eq => Cond::Eq,
        JBinOp::Lt => Cond::Lt,
        JBinOp::Ge => Cond::Ge,
        JBinOp::Gt => Cond::Gt,
        JBinOp::Le => Cond::Le,
        _ => Cond::Ne,
    }
}

/// Lowers `expr` and converts its result to `target_ty` (primitive widening/narrowing, boxing,
/// unboxing, or reference check-cast when needed).
pub(crate) fn lower_expr_to_type<'a>(
    low: &mut MethodLowerer<'a, '_>,
    expr: &'a Expr,
    target_ty: &JType,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let val = lower_expr(low, expr, true, fuel)?;
    // JLS §5.2: implicit narrowing primitive conversion applies ONLY to compile-time constant
    // expressions of type `int` narrowed to `byte`/`short`/`char`. Non-constant narrowing requires
    // an explicit cast (`lower_cast`).
    let is_const_int = matches!(
        &expr.kind,
        ExprKind::Lit(Literal::Int(_) | Literal::Byte(_) | Literal::Short(_) | Literal::Char(_))
    ) || matches!(
        &expr.kind,
        ExprKind::Unary { op: JUnOp::Neg, e }
            if matches!(e.kind, ExprKind::Lit(Literal::Int(_)))
    );
    if let (JType::Prim(fp), JType::Prim(tp)) = (&expr.ty, target_ty) {
        if is_narrowing_prim(*fp, *tp) && !is_const_int {
            return Ok(val);
        }
    }
    if low.cx.kotlin.is_some() && target_ty.is_reference() && expr.ty.is_reference() {
        return crate::kotlin::expr::cast_generic_result(low, expr, val, target_ty, fuel);
    }
    convert_value(low, val, &expr.ty, target_ty, expr.prov, fuel)
}

fn is_narrowing_prim(from: Prim, to: Prim) -> bool {
    matches!(
        (from, to),
        (
            Prim::Short | Prim::Int | Prim::Long | Prim::Float | Prim::Double,
            Prim::Byte | Prim::Char
        ) | (
            Prim::Int | Prim::Long | Prim::Float | Prim::Double,
            Prim::Short
        ) | (Prim::Char, Prim::Byte | Prim::Short)
            | (Prim::Long | Prim::Float | Prim::Double, Prim::Int)
            | (Prim::Float | Prim::Double, Prim::Long)
            | (Prim::Double, Prim::Float)
    )
}

/// Lowers `expr` and converts its result to erased JVM `TypeId`.
pub(crate) fn lower_expr_to_type_id<'a>(
    low: &mut MethodLowerer<'a, '_>,
    expr: &'a Expr,
    target: TypeId,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let jty = match low.cx.symbols().prim(target) {
        Some(p) => JType::Prim(p),
        None => JType::class(target),
    };
    lower_expr_to_type(low, expr, &jty, fuel)
}

/// Lowers a reference expression without inserting an implicit erasure `CheckCast` on its
/// outermost `Call` / `ExternCall` / `Field` (used when the consumer only needs `Object`).
pub(crate) fn lower_expr_no_erasure<'a>(
    low: &mut MethodLowerer<'a, '_>,
    expr: &'a Expr,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    low.with_depth(|low| lower_expr_no_erasure_inner(low, expr, fuel))
}

fn lower_expr_no_erasure_inner<'a>(
    low: &mut MethodLowerer<'a, '_>,
    expr: &'a Expr,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let obj_jty = JType::class(low.cx.program.object_type());
    match &expr.kind {
        ExprKind::Cast { ty, e }
            if e.ty.is_reference()
                && erase_jtype(low.cx.symbols(), ty) == Some(low.cx.program.object_type()) =>
        {
            lower_expr_no_erasure(low, e, fuel)
        }
        ExprKind::Call {
            recv,
            target,
            kind,
            type_args,
            args,
            ..
        } => lower_call(
            low,
            recv.as_deref(),
            *target,
            *kind,
            type_args,
            args,
            None,
            &obj_jty,
            true,
            false,
            expr.prov,
            fuel,
        ),
        ExprKind::ExternCall {
            class,
            name,
            descriptor,
            kind,
            recv,
            args,
            ..
        } => {
            let eid = low.ssa.add_extern(ExternMethod {
                class: *class,
                name: name.clone(),
                descriptor: descriptor.clone(),
            });
            lower_call(
                low,
                recv.as_deref(),
                InvokeTarget::Extern(eid),
                *kind,
                &[],
                args,
                Some((*class, name, descriptor)),
                &obj_jty,
                true,
                false,
                expr.prov,
                fuel,
            )
        }
        ExprKind::Field { obj, field } => {
            let symbols = low.cx.symbols();
            let ek = field_elem_kind(symbols, *field);
            let fty = symbols.get_field(*field).map(|f| f.ty);
            let hint = fty.map_or(TypeHint::Unknown, |t| type_hint_of_type_id(symbols, t));
            match obj {
                Some(o) => {
                    let ov = lower_expr(low, o, true, fuel)?;
                    low.ssa
                        .emit_val(hint, fty, expr.prov, fuel, |dst| DraftOp::InstanceGet {
                            dst,
                            kind: ek,
                            obj: ov,
                            field: *field,
                        })
                        .map_err(ssa_to_unverified)
                }
                None => low
                    .ssa
                    .emit_val(hint, fty, expr.prov, fuel, |dst| DraftOp::StaticGet {
                        dst,
                        kind: ek,
                        field: FieldTarget::Field(*field),
                    })
                    .map_err(ssa_to_unverified),
            }
        }
        _ => lower_expr(low, expr, true, fuel),
    }
}

/// Converts a lowered `val` of static type `from_ty` to `to_ty` (JLS §5.1–§5.3).
pub(crate) fn convert_value(
    low: &mut MethodLowerer<'_, '_>,
    val: DraftVal,
    from_ty: &JType,
    to_ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    if from_ty == to_ty || to_ty.is_void() {
        return Ok(val);
    }
    let symbols = low.cx.symbols();
    match (from_ty, to_ty) {
        // Primitive -> Primitive conversion.
        (JType::Prim(fp), JType::Prim(tp)) => convert_prim(low, val, *fp, *tp, prov, fuel),
        // Primitive -> Reference (autoboxing, JLS §5.1.7).
        (JType::Prim(fp), _) if !matches!(fp, Prim::Void) => {
            // In a Kotlin suspend function, a tail-call to another suspend function or coroutine
            // builder has Kotlin type `Int` (`fp`), while its lowered SSA value is ALREADY
            // `Ljava/lang/Object;` (not primitive): do not double-box!
            if low.cx.kotlin.is_some()
                && low
                    .ssa
                    .val_type(val)
                    .is_some_and(|vt| symbols.prim(vt).is_none())
            {
                return Ok(val);
            }
            box_prim(low, val, *fp, prov, fuel)
        }
        // Reference -> Primitive (unboxing + optional primitive widening, JLS §5.1.8).
        // Java only unboxes a boxed primitive type (e.g. `Integer -> int`), never raw `Object`
        // without an explicit cast (`(Integer) o`). Also check the SSA value's proven erased type
        // when `generic casts` or bridge parameter narrowing refined `val` to a box type while
        // `from_ty` kept raw `Object`.
        (_, JType::Prim(tp)) if !matches!(tp, Prim::Void) => {
            let Some(unboxed_p) = box_prim_of_jtype(symbols, from_ty).or_else(|| {
                low.ssa
                    .val_type(val)
                    .and_then(|vt| box_prim_of_type_id(symbols, vt))
            }) else {
                return Ok(val);
            };
            let raw = unbox_prim(low, val, unboxed_p, prov, fuel)?;
            convert_prim(low, raw, unboxed_p, *tp, prov, fuel)
        }
        // Reference -> Reference: JLS §5.2/§5.3 never perform an implicit reference downcast;
        // downcasts must come from an explicit `ExprKind::Cast` (`lower_cast`) or generic
        // return/field erasure (`maybe_erasure_cast`).
        _ => Ok(val),
    }
}

pub(crate) fn convert_prim(
    low: &mut MethodLowerer<'_, '_>,
    val: DraftVal,
    from: Prim,
    to: Prim,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    if from == to {
        return Ok(val);
    }
    let emit_u = |low: &mut MethodLowerer<'_, '_>,
                  src: DraftVal,
                  op: UnOp,
                  dst_p: Prim,
                  fuel: &mut Fuel|
     -> Result<DraftVal, Unverified> {
        let hint = match dst_p {
            Prim::Long | Prim::Double => TypeHint::Wide,
            p => TypeHint::Prim(p),
        };
        low.ssa
            .emit_val(hint, None, prov, fuel, |dst| DraftOp::Unary {
                dst,
                op,
                src,
            })
            .map_err(ssa_to_unverified)
    };
    let is_int_rep = |p: Prim| matches!(p, Prim::Byte | Prim::Short | Prim::Char | Prim::Int);
    match (from, to) {
        (f, Prim::Int) if is_int_rep(f) => Ok(val), // Dalvik sub-int widening to int is a no-op
        (Prim::Byte, Prim::Short) => Ok(val),
        (f, Prim::Byte) if is_int_rep(f) => emit_u(low, val, UnOp::IntToByte, Prim::Byte, fuel),
        (f, Prim::Char) if is_int_rep(f) => emit_u(low, val, UnOp::IntToChar, Prim::Char, fuel),
        (f, Prim::Short) if is_int_rep(f) => emit_u(low, val, UnOp::IntToShort, Prim::Short, fuel),
        (f, Prim::Long) if is_int_rep(f) => emit_u(low, val, UnOp::IntToLong, Prim::Long, fuel),
        (f, Prim::Float) if is_int_rep(f) => emit_u(low, val, UnOp::IntToFloat, Prim::Float, fuel),
        (f, Prim::Double) if is_int_rep(f) => {
            emit_u(low, val, UnOp::IntToDouble, Prim::Double, fuel)
        }
        (Prim::Long, Prim::Int) => emit_u(low, val, UnOp::LongToInt, Prim::Int, fuel),
        (Prim::Long, Prim::Float) => emit_u(low, val, UnOp::LongToFloat, Prim::Float, fuel),
        (Prim::Long, Prim::Double) => emit_u(low, val, UnOp::LongToDouble, Prim::Double, fuel),
        (Prim::Long, t @ (Prim::Byte | Prim::Char | Prim::Short)) => {
            let i = emit_u(low, val, UnOp::LongToInt, Prim::Int, fuel)?;
            convert_prim(low, i, Prim::Int, t, prov, fuel)
        }
        (Prim::Float, Prim::Int) => emit_u(low, val, UnOp::FloatToInt, Prim::Int, fuel),
        (Prim::Float, Prim::Long) => emit_u(low, val, UnOp::FloatToLong, Prim::Long, fuel),
        (Prim::Float, Prim::Double) => emit_u(low, val, UnOp::FloatToDouble, Prim::Double, fuel),
        (Prim::Float, t @ (Prim::Byte | Prim::Char | Prim::Short)) => {
            let i = emit_u(low, val, UnOp::FloatToInt, Prim::Int, fuel)?;
            convert_prim(low, i, Prim::Int, t, prov, fuel)
        }
        (Prim::Double, Prim::Int) => emit_u(low, val, UnOp::DoubleToInt, Prim::Int, fuel),
        (Prim::Double, Prim::Long) => emit_u(low, val, UnOp::DoubleToLong, Prim::Long, fuel),
        (Prim::Double, Prim::Float) => emit_u(low, val, UnOp::DoubleToFloat, Prim::Float, fuel),
        (Prim::Double, t @ (Prim::Byte | Prim::Char | Prim::Short)) => {
            let i = emit_u(low, val, UnOp::DoubleToInt, Prim::Int, fuel)?;
            convert_prim(low, i, Prim::Int, t, prov, fuel)
        }
        _ => Ok(val),
    }
}

pub(crate) fn box_prim(
    low: &mut MethodLowerer<'_, '_>,
    val: DraftVal,
    p: Prim,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    if low.is_suspend {
        if let Some(kp) = low.cx.kotlin {
            let p_desc = prim_desc(p);
            let bdesc = box_desc(p);
            let symbols = low.cx.symbols();
            if let Some(mid) = kp
                .runtime()
                .methods(dexrs_kotlin::RuntimeRole::Boxing)
                .into_iter()
                .find(|&m| {
                    symbols
                        .get_method(m)
                        .and_then(|ms| symbols.get_proto(ms.proto))
                        .is_some_and(|pr| {
                            pr.params.len() == 1
                                && pr
                                    .params
                                    .first()
                                    .is_some_and(|&t| symbols.type_desc(t) == p_desc)
                                && symbols.type_desc(pr.ret) == bdesc
                        })
                })
            {
                let bty = symbols.lookup_type(bdesc);
                return low
                    .ssa
                    .emit_val(
                        bty.map_or(TypeHint::Ref, TypeHint::Exact),
                        bty,
                        prov,
                        fuel,
                        |dst| DraftOp::Invoke {
                            dst: Some(dst),
                            kind: InvokeKind::Static,
                            target: InvokeTarget::Method(mid),
                            args: vec![val],
                        },
                    )
                    .map_err(ssa_to_unverified);
            }
        }
    }
    let bdesc = box_desc(p);
    let desc = format!("({}){bdesc}", prim_desc(p));
    let target = jdk_invoke_target(low.cx, &mut low.ssa, bdesc, "valueOf", &desc)
        .ok_or_else(|| Unverified::NoLowering(format!("{bdesc}.valueOf").into()))?;
    let bty = low.cx.symbols().lookup_type(bdesc);
    low.ssa
        .emit_val(
            bty.map_or(TypeHint::Ref, TypeHint::Exact),
            bty,
            prov,
            fuel,
            |dst| DraftOp::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Static,
                target,
                args: vec![val],
            },
        )
        .map_err(ssa_to_unverified)
}

pub(crate) fn unbox_prim(
    low: &mut MethodLowerer<'_, '_>,
    val: DraftVal,
    p: Prim,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let bdesc = box_desc(p);
    let mname = unbox_name(p);
    let desc = format!("(){}", prim_desc(p));
    let target = jdk_invoke_target(low.cx, &mut low.ssa, bdesc, mname, &desc)
        .ok_or_else(|| Unverified::NoLowering(format!("{bdesc}.{mname}").into()))?;
    let hint = match p {
        Prim::Long | Prim::Double => TypeHint::Wide,
        other => TypeHint::Prim(other),
    };
    low.ssa
        .emit_val(hint, None, prov, fuel, |dst| DraftOp::Invoke {
            dst: Some(dst),
            kind: InvokeKind::Virtual,
            target,
            args: vec![val],
        })
        .map_err(ssa_to_unverified)
}

const MAX_ERASE_DEPTH: u8 = 16;

/// Erases a [`JType`] resolving `TypeVar` bounds from `low.class` / `low.cx` and `Wildcard`
/// upper bounds (`? extends T`), bounded by [`MAX_ERASE_DEPTH`] to prevent stack overflow on
/// cyclic generic signatures (`class C<T extends T>`).
pub(crate) fn erase_jtype_in_scope(low: &MethodLowerer<'_, '_>, ty: &JType) -> Option<TypeId> {
    erase_jtype_in_scope_depth(low, ty, 0)
}

fn erase_jtype_in_scope_depth(
    low: &MethodLowerer<'_, '_>,
    ty: &JType,
    depth: u8,
) -> Option<TypeId> {
    if depth >= MAX_ERASE_DEPTH {
        return Some(low.cx.program.object_type());
    }
    match ty {
        JType::TypeVar { owner, index, .. } => {
            let bound = match *owner {
                dexrs_ast::JTypeVarOwner::Class(cls_ty) => low
                    .cx
                    .class_by_ty
                    .get(&cls_ty)
                    .and_then(|c| c.type_params.get(usize::from(*index)))
                    .and_then(|tp| tp.bounds.first()),
                dexrs_ast::JTypeVarOwner::Method(mid) => low
                    .cx
                    .method_by_id
                    .get(&mid)
                    .and_then(|(_, m)| m.type_params.get(usize::from(*index)))
                    .and_then(|tp| tp.bounds.first()),
                dexrs_ast::JTypeVarOwner::Synth => None,
            };
            match bound {
                Some(b) => erase_jtype_in_scope_depth(low, b, depth + 1),
                None => Some(low.cx.program.object_type()),
            }
        }
        JType::Wildcard(arg) => match &**arg {
            dexrs_ast::JTypeArg::Extends(b) | dexrs_ast::JTypeArg::Type(b) => {
                erase_jtype_in_scope_depth(low, b, depth + 1)
            }
            dexrs_ast::JTypeArg::Any | dexrs_ast::JTypeArg::Super(_) => {
                Some(low.cx.program.object_type())
            }
        },
        _ => erase_jtype(low.cx.symbols(), ty),
    }
}

#[inline]
const fn invoke_kind_tag(kind: InvokeKind) -> u8 {
    match kind {
        InvokeKind::Virtual => 0,
        InvokeKind::Super => 1,
        InvokeKind::Direct => 2,
        InvokeKind::Static => 3,
        InvokeKind::Interface => 4,
        InvokeKind::Polymorphic => 5,
        InvokeKind::Custom => 6,
    }
}

fn cached_class_sig(low: &MethodLowerer<'_, '_>, ty: TypeId) -> Option<Rc<ClassSignature>> {
    if let Some(hit) = low.cx.class_sig_cache.borrow().get(&ty) {
        return hit.clone();
    }
    let parsed = low
        .cx
        .program
        .class_decl(ty)
        .and_then(|d| d.signature)
        .and_then(|s| parse_class(&s).ok())
        .map(Rc::new);
    low.cx
        .class_sig_cache
        .borrow_mut()
        .insert(ty, parsed.clone());
    parsed
}

pub(crate) fn cached_method_sig(
    low: &MethodLowerer<'_, '_>,
    mid: MethodId,
    kind: InvokeKind,
) -> Option<(TypeId, Rc<MethodSignature>)> {
    let key = (mid, invoke_kind_tag(kind));
    if let Some(hit) = low.cx.method_sig_cache.borrow().get(&key) {
        return hit.clone();
    }
    let resolved = low
        .cx
        .program
        .resolve_method_decl(mid, kind)
        .or_else(|| {
            let cls = low.cx.symbols().get_method(mid)?.class;
            low.cx.program.method_decl(mid).map(|d| (cls, d))
        })
        .and_then(|(decl_ty, decl)| {
            let sig = decl.signature?;
            let msig = parse_method(&sig).ok()?;
            Some((decl_ty, Rc::new(msig)))
        });
    low.cx
        .method_sig_cache
        .borrow_mut()
        .insert(key, resolved.clone());
    resolved
}

fn cached_field_sig(low: &MethodLowerer<'_, '_>, fid: FieldId) -> Option<(TypeId, Rc<SigType>)> {
    if let Some(hit) = low.cx.field_sig_cache.borrow().get(&fid) {
        return hit.clone();
    }
    let resolved = low
        .cx
        .program
        .resolve_field_decl(fid)
        .or_else(|| {
            let cls = low.cx.symbols().get_field(fid)?.class;
            low.cx.program.field_decl(fid).map(|d| (cls, d))
        })
        .and_then(|(decl_ty, decl)| {
            let sig = decl.signature?;
            let fty = parse_field(&sig).ok()?;
            Some((decl_ty, Rc::new(fty)))
        });
    low.cx
        .field_sig_cache
        .borrow_mut()
        .insert(fid, resolved.clone());
    resolved
}

fn resolve_sig_class(symbols: &Symbols, sc: &SigClass) -> Option<TypeId> {
    let mut desc = String::with_capacity(32);
    desc.push('L');
    if !sc.package.is_empty() {
        desc.push_str(&sc.package);
        desc.push('/');
    }
    for (i, part) in sc.parts.iter().enumerate() {
        if i > 0 {
            desc.push('$');
        }
        desc.push_str(&part.name);
    }
    desc.push(';');
    symbols.lookup_type(&desc)
}

fn jtype_arg_upper(arg: &JTypeArg) -> Option<&JType> {
    match arg {
        JTypeArg::Type(t) | JTypeArg::Extends(t) => Some(t),
        JTypeArg::Any | JTypeArg::Super(_) => None,
    }
}

fn sig_type_to_jtype(
    symbols: &Symbols,
    st: &SigType,
    subst: &BTreeMap<&str, JType>,
    depth: u8,
) -> Option<JType> {
    if depth >= MAX_ERASE_DEPTH {
        return None;
    }
    match st {
        SigType::Base(p) => Some(JType::Prim(*p)),
        SigType::TypeVar(name) => subst.get(name.as_ref()).cloned(),
        SigType::Class(sc) => {
            let ty = resolve_sig_class(symbols, sc)?;
            let raw_args = sc.parts.last().map_or(&[][..], |p| p.args.as_slice());
            let args: Vec<JTypeArg> = raw_args
                .iter()
                .map(|a| match a {
                    SigTypeArg::Any => JTypeArg::Any,
                    SigTypeArg::Exact(t) => sig_type_to_jtype(symbols, t, subst, depth + 1)
                        .map_or(JTypeArg::Any, JTypeArg::Type),
                    SigTypeArg::Extends(t) => sig_type_to_jtype(symbols, t, subst, depth + 1)
                        .map_or(JTypeArg::Any, JTypeArg::Extends),
                    SigTypeArg::Super(t) => sig_type_to_jtype(symbols, t, subst, depth + 1)
                        .map_or(JTypeArg::Any, JTypeArg::Super),
                })
                .collect();
            Some(JType::generic(ty, args))
        }
        SigType::Array { dims, elem } => {
            let mut cur = sig_type_to_jtype(symbols, elem, subst, depth + 1)?;
            for _ in 0..*dims {
                cur = JType::Array(Box::new(cur));
            }
            Some(cur)
        }
    }
}

/// Substitutes `owner_ty`'s class type variables inside a `JType` using `args`.
fn subst_class_jtype(ty: &JType, owner_ty: TypeId, args: &[JTypeArg], depth: u8) -> Option<JType> {
    if depth >= MAX_ERASE_DEPTH {
        return None;
    }
    match ty {
        JType::TypeVar {
            owner: JTypeVarOwner::Class(ot),
            index,
            ..
        } if *ot == owner_ty => args
            .get(usize::from(*index))
            .and_then(jtype_arg_upper)
            .cloned(),
        JType::Class {
            ty: cty,
            args: cargs,
            ..
        } => {
            let mapped: Vec<JTypeArg> = cargs
                .iter()
                .map(|a| match a {
                    JTypeArg::Type(t) => subst_class_jtype(t, owner_ty, args, depth + 1)
                        .map_or_else(|| a.clone(), JTypeArg::Type),
                    JTypeArg::Extends(t) => subst_class_jtype(t, owner_ty, args, depth + 1)
                        .map_or_else(|| a.clone(), JTypeArg::Extends),
                    JTypeArg::Super(t) => subst_class_jtype(t, owner_ty, args, depth + 1)
                        .map_or_else(|| a.clone(), JTypeArg::Super),
                    JTypeArg::Any => JTypeArg::Any,
                })
                .collect();
            Some(JType::generic(*cty, mapped))
        }
        JType::Array(inner) => {
            let mapped = subst_class_jtype(inner, owner_ty, args, depth + 1)?;
            Some(JType::Array(Box::new(mapped)))
        }
        other => Some(other.clone()),
    }
}

/// Walks superclasses AND superinterfaces from `(start_ty, start_args)` up to `target_decl`,
/// substituting type arguments at each hop (supporting in-unit `ClassAst`, cross-unit DEX
/// `dalvik.annotation.Signature`, and framework `ClassSet` signatures).
fn supertype_args(
    low: &MethodLowerer<'_, '_>,
    start_ty: TypeId,
    start_args: &[JTypeArg],
    target_decl: TypeId,
) -> Option<Vec<JTypeArg>> {
    let symbols = low.cx.symbols();
    let mut visited: BTreeSet<TypeId> = BTreeSet::new();
    let mut queue: VecDeque<(TypeId, Vec<JTypeArg>)> = VecDeque::new();
    visited.insert(start_ty);
    queue.push_back((start_ty, start_args.to_vec()));
    let mut hops = 0u8;
    while let Some((cur_ty, cur_args)) = queue.pop_front() {
        if cur_ty == target_decl {
            return Some(cur_args);
        }
        if hops >= 48 {
            break;
        }
        hops += 1;
        // 1. Prefer in-unit `ClassAst` (already has parsed generic `superclass` & `interfaces`).
        if let Some(cls_ast) = low.cx.class_by_ty.get(&cur_ty) {
            for parent in cls_ast.superclass.iter().chain(&cls_ast.interfaces) {
                if let JType::Class {
                    ty: pty,
                    args: pargs,
                    ..
                } = parent
                {
                    if visited.insert(*pty) {
                        let next_args: Vec<JTypeArg> = pargs
                            .iter()
                            .map(|a| match a {
                                JTypeArg::Type(t) => subst_class_jtype(t, cur_ty, &cur_args, 0)
                                    .map_or(JTypeArg::Any, JTypeArg::Type),
                                JTypeArg::Extends(t) => subst_class_jtype(t, cur_ty, &cur_args, 0)
                                    .map_or(JTypeArg::Any, JTypeArg::Extends),
                                JTypeArg::Super(t) => subst_class_jtype(t, cur_ty, &cur_args, 0)
                                    .map_or(JTypeArg::Any, JTypeArg::Super),
                                JTypeArg::Any => JTypeArg::Any,
                            })
                            .collect();
                        queue.push_back((*pty, next_args));
                    }
                }
            }
            continue;
        }
        // 2. Cross-unit DEX or framework `ClassSet` generic signature (`Program::class_decl`).
        if let Some(csig) = cached_class_sig(low, cur_ty) {
            let mut subst: BTreeMap<&str, JType> = BTreeMap::new();
            for (tp, arg) in csig.type_params.iter().zip(&cur_args) {
                if let Some(t) = jtype_arg_upper(arg) {
                    subst.insert(&tp.name, t.clone());
                }
            }
            for parent in std::iter::once(&csig.superclass).chain(&csig.interfaces) {
                if let Some(pty) = resolve_sig_class(symbols, parent) {
                    if visited.insert(pty) {
                        let raw_args = parent.parts.last().map_or(&[][..], |p| p.args.as_slice());
                        let next_args: Vec<JTypeArg> = raw_args
                            .iter()
                            .map(|a| match a {
                                SigTypeArg::Any => JTypeArg::Any,
                                SigTypeArg::Exact(t) => sig_type_to_jtype(symbols, t, &subst, 0)
                                    .map_or(JTypeArg::Any, JTypeArg::Type),
                                SigTypeArg::Extends(t) => sig_type_to_jtype(symbols, t, &subst, 0)
                                    .map_or(JTypeArg::Any, JTypeArg::Extends),
                                SigTypeArg::Super(t) => sig_type_to_jtype(symbols, t, &subst, 0)
                                    .map_or(JTypeArg::Any, JTypeArg::Super),
                            })
                            .collect();
                        queue.push_back((pty, next_args));
                    }
                }
            }
            continue;
        }
        // 3. Fallback non-generic hierarchy step (e.g. a non-generic subclass of a generic parent).
        if let Some(cdecl) = low.cx.program.class_decl(cur_ty) {
            for pty in cdecl
                .superclass
                .into_iter()
                .chain(cdecl.interfaces.iter().copied())
            {
                if visited.insert(pty) {
                    queue.push_back((pty, Vec::new()));
                }
            }
        }
    }
    None
}

/// Recovers the richest generic `JType` of an expression (locals, fields including framework
/// static fields like `Bundle.CREATOR`, `this`/`super`, casts, class literals, and nested calls).
fn expr_generic_jtype(low: &MethodLowerer<'_, '_>, expr: &Expr, depth: u8) -> Option<JType> {
    if depth >= 6 {
        return Some(expr.ty.clone());
    }
    let has_args = |t: &JType| matches!(t, JType::Class { args, .. } if !args.is_empty());
    match &expr.kind {
        ExprKind::Local(id) => {
            if let Some(d) = low.local_decl(*id) {
                if has_args(&d.ty) || !has_args(&expr.ty) {
                    return Some(d.ty.clone());
                }
            }
            Some(expr.ty.clone())
        }
        ExprKind::This => {
            let args: Vec<JTypeArg> = low
                .class
                .type_params
                .iter()
                .enumerate()
                .map(|(i, tp)| {
                    JTypeArg::Type(JType::TypeVar {
                        owner: JTypeVarOwner::Class(low.class.ty),
                        index: i as u16,
                        name: tp.name.clone(),
                    })
                })
                .collect();
            Some(JType::generic(low.class.ty, args))
        }
        ExprKind::Super => low
            .class
            .superclass
            .clone()
            .or_else(|| Some(expr.ty.clone())),
        ExprKind::Cast { ty, .. } => Some(ty.clone()),
        ExprKind::ClassLit(inner) => {
            let cls_ty = low.cx.symbols().lookup_type("Ljava/lang/Class;")?;
            Some(JType::generic(cls_ty, vec![JTypeArg::Type(inner.clone())]))
        }
        ExprKind::Field { obj, field } => {
            if has_args(&expr.ty) {
                return Some(expr.ty.clone());
            }
            if let Some((decl_cls, f_ast)) = low.cx.field_by_id.get(field) {
                if let Some(o) = obj {
                    if let Some(JType::Class {
                        ty: recv_ty,
                        args: recv_args,
                        ..
                    }) = expr_generic_jtype(low, o, depth + 1)
                    {
                        if let Some(decl_args) =
                            supertype_args(low, recv_ty, &recv_args, decl_cls.ty)
                        {
                            if let Some(sub) =
                                subst_class_jtype(&f_ast.ty, decl_cls.ty, &decl_args, 0)
                            {
                                return Some(sub);
                            }
                        }
                    }
                }
                return Some(f_ast.ty.clone());
            }
            if let Some((decl_ty, sig_ty)) = cached_field_sig(low, *field) {
                let mut subst: BTreeMap<&str, JType> = BTreeMap::new();
                let owned_csig = cached_class_sig(low, decl_ty);
                if let (Some(o), Some(csig)) = (obj, owned_csig.as_ref()) {
                    if let Some(JType::Class {
                        ty: recv_ty,
                        args: recv_args,
                        ..
                    }) = expr_generic_jtype(low, o, depth + 1)
                    {
                        if let Some(decl_args) = supertype_args(low, recv_ty, &recv_args, decl_ty) {
                            for (tp, arg) in csig.type_params.iter().zip(&decl_args) {
                                if let Some(t) = jtype_arg_upper(arg) {
                                    subst.insert(&tp.name, t.clone());
                                }
                            }
                        }
                    }
                }
                if let Some(jty) = sig_type_to_jtype(low.cx.symbols(), &sig_ty, &subst, 0) {
                    return Some(jty);
                }
            }
            Some(expr.ty.clone())
        }
        ExprKind::Call {
            recv,
            target,
            kind,
            type_args,
            args,
        } => {
            if has_args(&expr.ty) {
                return Some(expr.ty.clone());
            }
            let ret_tid = match *target {
                InvokeTarget::Method(mid) => low
                    .cx
                    .symbols()
                    .get_method(mid)
                    .and_then(|ms| low.cx.symbols().get_proto(ms.proto))
                    .map(|pr| pr.ret),
                _ => erase_jtype(low.cx.symbols(), &expr.ty),
            };
            refine_generic_call_return_inner(
                low,
                recv.as_deref(),
                *target,
                *kind,
                type_args,
                args,
                None,
                ret_tid,
                &expr.ty,
                depth + 1,
            )
            .or_else(|| Some(expr.ty.clone()))
        }
        _ => Some(expr.ty.clone()),
    }
}

/// Refines a generic field read (`box.value` where `box: Box<String>` and field `value: T`).
fn refine_generic_field_type(
    low: &MethodLowerer<'_, '_>,
    obj: Option<&Expr>,
    field: FieldId,
    fty: TypeId,
    expr_ty: &JType,
) -> Option<JType> {
    let symbols = low.cx.symbols();
    if symbols.prim(fty).is_some() || erase_jtype_in_scope(low, expr_ty) != Some(fty) {
        return None;
    }
    let obj = obj?;
    let JType::Class {
        ty: recv_ty,
        args: recv_args,
        ..
    } = expr_generic_jtype(low, obj, 0)?
    else {
        return None;
    };
    if let Some((decl_cls, f_ast)) = low.cx.field_by_id.get(&field) {
        let decl_args = supertype_args(low, recv_ty, &recv_args, decl_cls.ty)?;
        return subst_class_jtype(&f_ast.ty, decl_cls.ty, &decl_args, 0);
    }
    let (decl_ty, sig_ty) = cached_field_sig(low, field)?;
    let csig = cached_class_sig(low, decl_ty)?;
    let decl_args = supertype_args(low, recv_ty, &recv_args, decl_ty)?;
    let mut subst: BTreeMap<&str, JType> = BTreeMap::new();
    for (tp, arg) in csig.type_params.iter().zip(&decl_args) {
        if let Some(t) = jtype_arg_upper(arg) {
            subst.insert(&tp.name, t.clone());
        }
    }
    sig_type_to_jtype(symbols, &sig_ty, &subst, 0)
}

/// Attempts to bind a method-level type variable `target_var` by unifying formal parameter
/// signature `param_sig` against actual argument type `arg_jty` (e.g. `Class<T>` with
/// `TextClassificationManager.class`, `T` with `arg`, `T[]` with `Foo[]`).
fn infer_sig_method_var(
    low: &MethodLowerer<'_, '_>,
    param_sig: &SigType,
    arg_jty: &JType,
    target_var: &str,
    depth: u8,
) -> Option<JType> {
    if depth >= 4 || matches!(arg_jty, JType::Null | JType::Prim(_)) {
        return None;
    }
    match param_sig {
        SigType::TypeVar(vn) if vn.as_ref() == target_var => Some(arg_jty.clone()),
        SigType::Array { dims, elem } => {
            let mut cur = arg_jty;
            for _ in 0..*dims {
                let JType::Array(inner) = cur else {
                    return None;
                };
                cur = inner;
            }
            infer_sig_method_var(low, elem, cur, target_var, depth + 1)
        }
        SigType::Class(sc) => {
            let raw_args = sc.parts.last().map_or(&[][..], |p| p.args.as_slice());
            if raw_args.is_empty() {
                return None;
            }
            let p_ty = resolve_sig_class(low.cx.symbols(), sc)?;
            let JType::Class {
                ty: arg_cls,
                args: arg_targs,
                ..
            } = arg_jty
            else {
                return None;
            };
            let viewed_args = supertype_args(low, *arg_cls, arg_targs, p_ty)?;
            for (p_arg, a_arg) in raw_args.iter().zip(&viewed_args) {
                let p_inner = match p_arg {
                    SigTypeArg::Exact(t) | SigTypeArg::Extends(t) | SigTypeArg::Super(t) => t,
                    SigTypeArg::Any => continue,
                };
                if let Some(a_ty) = jtype_arg_upper(a_arg) {
                    if let Some(hit) =
                        infer_sig_method_var(low, p_inner, a_ty, target_var, depth + 1)
                    {
                        return Some(hit);
                    }
                }
            }
            None
        }
        SigType::Base(_) | SigType::TypeVar(_) => None,
    }
}

/// Same as [`infer_sig_method_var`] for an in-unit `MethodAst` whose parameter types are `JType`.
fn infer_jtype_method_var(
    low: &MethodLowerer<'_, '_>,
    param_jty: &JType,
    arg_jty: &JType,
    mid: MethodId,
    var_idx: u16,
    depth: u8,
) -> Option<JType> {
    if depth >= 4 || matches!(arg_jty, JType::Null | JType::Prim(_)) {
        return None;
    }
    match param_jty {
        JType::TypeVar {
            owner: JTypeVarOwner::Method(om),
            index,
            ..
        } if *om == mid && *index == var_idx => Some(arg_jty.clone()),
        JType::Array(pelem) => {
            let JType::Array(aelem) = arg_jty else {
                return None;
            };
            infer_jtype_method_var(low, pelem, aelem, mid, var_idx, depth + 1)
        }
        JType::Class {
            ty: p_ty,
            args: p_args,
            ..
        } if !p_args.is_empty() => {
            let JType::Class {
                ty: arg_cls,
                args: arg_targs,
                ..
            } = arg_jty
            else {
                return None;
            };
            let viewed_args = supertype_args(low, *arg_cls, arg_targs, *p_ty)?;
            for (p_arg, a_arg) in p_args.iter().zip(&viewed_args) {
                let Some(p_inner) = jtype_arg_upper(p_arg) else {
                    continue;
                };
                if let Some(a_ty) = jtype_arg_upper(a_arg) {
                    if let Some(hit) =
                        infer_jtype_method_var(low, p_inner, a_ty, mid, var_idx, depth + 1)
                    {
                        return Some(hit);
                    }
                }
            }
            None
        }
        _ => None,
    }
}

/// When an AST call node has its erased return type (`ret_jty` erases to `ret_tid`) because
/// `generic casts` stripped the implicit erasure cast, recovers the substituted generic return
/// type from:
/// 1. In-unit `MethodAst` + receiver generic type arguments across superclasses & interfaces,
/// 2. Cross-unit DEX `dalvik.annotation.Signature` and framework `ClassSet` signatures
///    (`Program::resolve_method_decl` + `Program::class_decl` + `Program::field_decl`),
/// 3. Method-level type variables bound by explicit `type_args` or call arguments (e.g.
///    `Context.getSystemService(Class<T>) -> T`).
#[allow(
    clippy::too_many_arguments,
    reason = "generic return refinement inspects receiver, target, kind, type args, args, extern metadata, and return types"
)]
fn refine_generic_call_return(
    low: &MethodLowerer<'_, '_>,
    recv: Option<&Expr>,
    target: InvokeTarget,
    kind: InvokeKind,
    call_type_args: &[JType],
    args: &[Expr],
    extern_info: Option<(TypeId, &str, &str)>,
    ret_tid: Option<TypeId>,
    ret_jty: &JType,
) -> Option<JType> {
    refine_generic_call_return_inner(
        low,
        recv,
        target,
        kind,
        call_type_args,
        args,
        extern_info,
        ret_tid,
        ret_jty,
        0,
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "depth-bounded recursive helper for generic return refinement"
)]
fn refine_generic_call_return_inner(
    low: &MethodLowerer<'_, '_>,
    recv: Option<&Expr>,
    target: InvokeTarget,
    kind: InvokeKind,
    call_type_args: &[JType],
    args: &[Expr],
    extern_info: Option<(TypeId, &str, &str)>,
    ret_tid: Option<TypeId>,
    ret_jty: &JType,
    depth: u8,
) -> Option<JType> {
    if depth >= 6 {
        return None;
    }
    let symbols = low.cx.symbols();
    let rt = ret_tid?;
    if symbols.prim(rt).is_some() {
        return None;
    }
    if erase_jtype_in_scope(low, ret_jty) != Some(rt) {
        return None;
    }

    // Extract receiver's generic `(TypeId, Vec<JTypeArg>)` if present.
    let recv_cls_args = recv.and_then(|r| match expr_generic_jtype(low, r, depth + 1)? {
        JType::Class { ty, args, .. } => Some((ty, args)),
        _ => None,
    });

    // 1. In-unit `MethodAst` lookup.
    if let InvokeTarget::Method(mid) = target {
        let resolved_mid = low
            .cx
            .program
            .resolve_method_def(mid, kind)
            .and_then(|(cid, idx)| {
                low.cx
                    .program
                    .class_by_id(cid)
                    .methods
                    .get(idx)
                    .map(|d| d.id)
            })
            .unwrap_or(mid);
        if let Some((decl_cls, decl_m)) = low.cx.method_by_id.get(&resolved_mid).copied() {
            match &decl_m.ret {
                JType::TypeVar {
                    owner: JTypeVarOwner::Class(owner_ty),
                    index,
                    ..
                } if *owner_ty == decl_cls.ty => {
                    let (recv_ty, recv_args) = recv_cls_args?;
                    let decl_args = supertype_args(low, recv_ty, &recv_args, decl_cls.ty)?;
                    return decl_args
                        .get(usize::from(*index))
                        .and_then(jtype_arg_upper)
                        .cloned();
                }
                JType::TypeVar {
                    owner: JTypeVarOwner::Method(om),
                    index,
                    ..
                } if *om == decl_m.id => {
                    if let Some(explicit) = call_type_args.get(usize::from(*index)) {
                        return Some(explicit.clone());
                    }
                    for (jp, arg) in decl_m.params.iter().zip(args) {
                        let Some(pdecl) = decl_m.body.local(jp.local) else {
                            continue;
                        };
                        let Some(arg_ty) = expr_generic_jtype(low, arg, depth + 1) else {
                            continue;
                        };
                        if let Some(hit) =
                            infer_jtype_method_var(low, &pdecl.ty, &arg_ty, decl_m.id, *index, 0)
                        {
                            return Some(hit);
                        }
                    }
                    return None;
                }
                JType::Array(inner) => {
                    if let Some((recv_ty, recv_args)) = recv_cls_args {
                        if let Some(decl_args) =
                            supertype_args(low, recv_ty, &recv_args, decl_cls.ty)
                        {
                            if let Some(sub) = subst_class_jtype(inner, decl_cls.ty, &decl_args, 0)
                            {
                                return Some(JType::Array(Box::new(sub)));
                            }
                        }
                    }
                    return None;
                }
                _ => return None,
            }
        }
    }

    // 2. Cross-unit DEX or framework `ClassSet` generic signature lookup.
    let (decl_ty, msig): (TypeId, Rc<MethodSignature>) = match target {
        InvokeTarget::Method(mid) => cached_method_sig(low, mid, kind)?,
        InvokeTarget::Extern(_) => {
            let (cls, name, desc) = extern_info?;
            let (dty, mdecl) =
                dexrs_types::resolve_framework_method(low.cx.program, cls, name, desc)?;
            let sig = mdecl.signature?;
            (dty, Rc::new(parse_method(&sig).ok()?))
        }
        _ => return None,
    };

    let ret_sig = msig.ret.as_ref()?;
    let mut subst: BTreeMap<&str, JType> = BTreeMap::new();

    // Bind class-level type parameters of `decl_ty` from receiver's supertype view.
    let owned_csig = cached_class_sig(low, decl_ty);
    if let (Some((recv_ty, recv_args)), Some(csig)) = (recv_cls_args, owned_csig.as_ref()) {
        if let Some(decl_args) = supertype_args(low, recv_ty, &recv_args, decl_ty) {
            for (tp, arg) in csig.type_params.iter().zip(&decl_args) {
                if let Some(t) = jtype_arg_upper(arg) {
                    subst.insert(&tp.name, t.clone());
                }
            }
        }
    }

    // Bind method-level type parameters from explicit `call_type_args` or call arguments.
    if !msig.type_params.is_empty() {
        for (i, tp) in msig.type_params.iter().enumerate() {
            if let Some(explicit) = call_type_args.get(i) {
                subst.insert(&tp.name, explicit.clone());
                continue;
            }
            for (p_sig, arg) in msig.params.iter().zip(args) {
                let Some(arg_ty) = expr_generic_jtype(low, arg, depth + 1) else {
                    continue;
                };
                if let Some(hit) = infer_sig_method_var(low, p_sig, &arg_ty, &tp.name, 0) {
                    subst.insert(&tp.name, hit);
                    break;
                }
            }
        }
    }

    if subst.is_empty() {
        return None;
    }
    sig_type_to_jtype(symbols, ret_sig, &subst, 0)
}

pub(crate) fn maybe_erasure_cast(
    low: &mut MethodLowerer<'_, '_>,
    val: DraftVal,
    raw_tid: Option<TypeId>,
    expr_ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    if !expr_ty.is_reference() || matches!(expr_ty, JType::Null) {
        return Ok(val);
    }
    let Some(target_tid) = erase_jtype_in_scope(low, expr_ty) else {
        return Ok(val);
    };
    let Some(raw) = raw_tid else {
        return Ok(val);
    };
    if raw == target_tid || low.cx.program.is_subtype(raw, target_tid) == Subtype::Yes {
        return Ok(val);
    }
    // Only emit an implicit erasure `CheckCast` when `target_tid` is a proven subtype of `raw`
    // (a genuine generic downcast such as `Object -> String` or `Number -> Integer`), never when
    // the hierarchy relation is `Unknown` or unrelated (e.g. external Compose/Kotlin types).
    if low.cx.program.is_subtype(target_tid, raw) != Subtype::Yes {
        return Ok(val);
    }
    low.ssa
        .emit_val(
            TypeHint::Exact(target_tid),
            Some(target_tid),
            prov,
            fuel,
            |dst| DraftOp::CheckCast {
                dst,
                obj: val,
                ty: target_tid,
            },
        )
        .map_err(ssa_to_unverified)
}

/// Lowers any Java [`Expr`]. `need_val` indicates whether the caller consumes the value (for
/// `void` calls / expression statements, `need_val` is `false`).
pub(crate) fn lower_expr<'a>(
    low: &mut MethodLowerer<'a, '_>,
    expr: &'a Expr,
    need_val: bool,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    low.with_depth(|low| lower_expr_inner(low, expr, need_val, fuel))
}

fn lower_expr_inner<'a>(
    low: &mut MethodLowerer<'a, '_>,
    expr: &'a Expr,
    need_val: bool,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    fuel.consume(1).map_err(|_| Unverified::Budget)?;
    let symbols = low.cx.symbols();
    match &expr.kind {
        ExprKind::Lit(lit) => lower_literal(low, lit, expr.prov, fuel),
        ExprKind::Local(id) => {
            if let Some(info) = low.local_delegates.get(id).cloned() {
                if let Some(getter) = info.getter {
                    let vk = low.var_of(*id);
                    let del_v = low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)?;
                    let tid = erase_jtype(symbols, &info.val_ty);
                    let hint = type_hint_of_jtype(symbols, &info.val_ty);
                    return low
                        .ssa
                        .emit_val(hint, tid, expr.prov, fuel, |dst| DraftOp::Invoke {
                            dst: Some(dst),
                            kind: InvokeKind::Static,
                            target: InvokeTarget::Method(getter),
                            args: vec![del_v],
                        })
                        .map_err(ssa_to_unverified);
                }
            }
            if let Some(&fid) = low.captured_map.get(id) {
                if let Some(tv) = low.this_val {
                    let ek = field_elem_kind(symbols, fid);
                    let fty = symbols.get_field(fid).map(|f| f.ty);
                    let hint = fty.map_or(TypeHint::Unknown, |t| type_hint_of_type_id(symbols, t));
                    return low
                        .ssa
                        .emit_val(hint, fty, expr.prov, fuel, |dst| DraftOp::InstanceGet {
                            dst,
                            kind: ek,
                            obj: tv,
                            field: fid,
                        })
                        .map_err(ssa_to_unverified);
                }
            }
            let vk = low.var_of(*id);
            low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)
        }
        ExprKind::This | ExprKind::Super => low
            .this_val
            .ok_or_else(|| Unverified::NoLowering("this/super in static method".into())),
        ExprKind::OuterThis(target_ty) | ExprKind::OuterSuper(target_ty) => {
            lower_outer_this(low, *target_ty, expr.prov, fuel)
        }
        ExprKind::Field { obj, field } => {
            let ek = field_elem_kind(symbols, *field);
            let fty = symbols.get_field(*field).map(|f| f.ty);
            let hint = fty.map_or(TypeHint::Unknown, |t| type_hint_of_type_id(symbols, t));
            let raw = match obj {
                Some(o) => {
                    let mut ov = lower_expr(low, o, true, fuel)?;
                    if low.cx.kotlin.is_some() {
                        if let Some(owner_ty) = symbols.get_field(*field).map(|fs| fs.class) {
                            ov = crate::kotlin::expr::ensure_smart_cast_recv(
                                low, ov, owner_ty, o.prov, fuel,
                            )?;
                        }
                    }
                    low.ssa
                        .emit_val(hint, fty, expr.prov, fuel, |dst| DraftOp::InstanceGet {
                            dst,
                            kind: ek,
                            obj: ov,
                            field: *field,
                        })
                        .map_err(ssa_to_unverified)?
                }
                None => low
                    .ssa
                    .emit_val(hint, fty, expr.prov, fuel, |dst| DraftOp::StaticGet {
                        dst,
                        kind: ek,
                        field: FieldTarget::Field(*field),
                    })
                    .map_err(ssa_to_unverified)?,
            };
            if low.cx.kotlin.is_some() && fty != Some(low.cx.program.object_type()) {
                return Ok(raw);
            }
            let effective_ty = fty
                .and_then(|ft| refine_generic_field_type(low, obj.as_deref(), *field, ft, &expr.ty))
                .unwrap_or_else(|| expr.ty.clone());
            maybe_erasure_cast(low, raw, fty, &effective_ty, expr.prov, fuel)
        }
        ExprKind::ExternField {
            class,
            name,
            descriptor,
        } => {
            // Reverse `legalise.rs` §0d: `@JvmStatic` property getters on library Kotlin `object`s
            // (e.g. `Dispatchers.Default` -> `Dispatchers.getDefault()`).
            if let Some(kp) = low.cx.kotlin {
                if let Some(dexrs_kotlin::KotlinMetadata::Class(kc)) =
                    kp.library().metadata(*class).map(|m| &m.metadata)
                {
                    if kc.flags.kind() == Some(dexrs_kotlin::KmClassKind::Object) {
                        if let Some(sg) = kc.properties.iter().find_map(|p| {
                            (p.receiver_parameter_type.is_none() && p.name.as_str() == &**name)
                                .then_some(p.getter_signature.as_ref())
                                .flatten()
                        }) {
                            let target = symbols
                                .lookup_proto_desc(&sg.descriptor)
                                .and_then(|pr| symbols.lookup_method(*class, &sg.name, pr))
                                .map_or_else(
                                    || {
                                        let em = low.ssa.add_extern(ExternMethod {
                                            class: *class,
                                            name: sg.name.clone().into_boxed_str(),
                                            descriptor: sg.descriptor.clone().into_boxed_str(),
                                        });
                                        InvokeTarget::Extern(em)
                                    },
                                    InvokeTarget::Method,
                                );
                            let tid = erase_jtype(symbols, &expr.ty);
                            let hint = type_hint_of_jtype(symbols, &expr.ty);
                            return low
                                .ssa
                                .emit_val(hint, tid, expr.prov, fuel, |dst| DraftOp::Invoke {
                                    dst: Some(dst),
                                    kind: InvokeKind::Static,
                                    target,
                                    args: Vec::new(),
                                })
                                .map_err(ssa_to_unverified);
                        }
                    }
                }
            }
            let efid = low.ssa.add_extern_field(ExternField {
                class: *class,
                name: name.clone(),
                descriptor: descriptor.clone(),
            });
            let ek = elem_kind_of_desc(descriptor);
            let tid = erase_jtype(symbols, &expr.ty);
            let hint = type_hint_of_jtype(symbols, &expr.ty);
            low.ssa
                .emit_val(hint, tid, expr.prov, fuel, |dst| DraftOp::StaticGet {
                    dst,
                    kind: ek,
                    field: FieldTarget::Extern(efid),
                })
                .map_err(ssa_to_unverified)
        }
        ExprKind::ArrayIndex { arr, idx } => {
            let av = lower_expr(low, arr, true, fuel)?;
            let iv = lower_expr_to_type(low, idx, &JType::INT, fuel)?;
            let elem_ty = arr.ty.component().unwrap_or(&expr.ty);
            let ek = elem_kind_of_jtype(elem_ty);
            let tid = erase_jtype(symbols, elem_ty);
            let hint = type_hint_of_jtype(symbols, elem_ty);
            low.ssa
                .emit_val(hint, tid, expr.prov, fuel, |dst| DraftOp::ArrayGet {
                    dst,
                    kind: ek,
                    array: av,
                    index: iv,
                })
                .map_err(ssa_to_unverified)
        }
        ExprKind::ArrayLength(arr) => {
            let mut av = lower_expr(low, arr, true, fuel)?;
            if low.cx.kotlin.is_some() {
                if let Some(arr_tid) = erase_jtype(symbols, &arr.ty) {
                    if symbols.type_desc(arr_tid).starts_with('[')
                        && low.ssa.val_type(av) != Some(arr_tid)
                    {
                        av = low
                            .ssa
                            .emit_val(
                                TypeHint::Exact(arr_tid),
                                Some(arr_tid),
                                expr.prov,
                                fuel,
                                |dst| DraftOp::CheckCast {
                                    dst,
                                    obj: av,
                                    ty: arr_tid,
                                },
                            )
                            .map_err(ssa_to_unverified)?;
                    }
                }
            }
            low.ssa
                .emit_val(TypeHint::Prim(Prim::Int), None, expr.prov, fuel, |dst| {
                    DraftOp::ArrayLength { dst, array: av }
                })
                .map_err(ssa_to_unverified)
        }
        ExprKind::Call {
            recv,
            target,
            kind,
            type_args,
            args,
            ..
        } => lower_call(
            low,
            recv.as_deref(),
            *target,
            *kind,
            type_args,
            args,
            None,
            &expr.ty,
            need_val,
            true,
            expr.prov,
            fuel,
        ),
        ExprKind::ExternCall {
            class,
            name,
            descriptor,
            kind,
            recv,
            args,
            ..
        } => {
            if let (Some(kp), Some(r), [a]) = (low.cx.kotlin, recv.as_deref(), args.as_slice()) {
                if &**name == "compareTo" && matches!(r.ty, JType::Prim(_)) {
                    if let Some(v) = crate::kotlin::expr::lower_prim_compare_to(
                        low, kp, r, a, descriptor, expr.prov, fuel,
                    )? {
                        return Ok(v);
                    }
                }
            }
            let eid = low.ssa.add_extern(ExternMethod {
                class: *class,
                name: name.clone(),
                descriptor: descriptor.clone(),
            });
            lower_call(
                low,
                recv.as_deref(),
                InvokeTarget::Extern(eid),
                *kind,
                &[],
                args,
                Some((*class, name, descriptor)),
                &expr.ty,
                need_val,
                true,
                expr.prov,
                fuel,
            )
        }
        ExprKind::SynthCall {
            class,
            name,
            recv,
            args,
            ..
        } => lower_synth_call(
            low,
            *class,
            name,
            recv.as_deref(),
            args,
            &expr.ty,
            need_val,
            expr.prov,
            fuel,
        ),
        ExprKind::New {
            outer,
            ty,
            ctor,
            args,
            body,
        } => lower_new(
            low,
            outer.as_deref(),
            ty,
            *ctor,
            args,
            *body,
            expr.prov,
            fuel,
        ),
        ExprKind::NewArray { ty, dims, init } => {
            lower_new_array(low, ty, dims, init.as_deref(), expr.prov, fuel)
        }
        ExprKind::ArrayLit(elems) => {
            lower_new_array(low, &expr.ty, &[], Some(elems), expr.prov, fuel)
        }
        ExprKind::Unary { op, e } => lower_unary(low, *op, e, &expr.ty, need_val, expr.prov, fuel),
        ExprKind::Binary { op, l, r } => lower_binary(low, *op, l, r, &expr.ty, expr.prov, fuel),
        ExprKind::Assign { target, op, value } => {
            lower_assign(low, target, *op, value, &expr.ty, need_val, expr.prov, fuel)
        }
        ExprKind::Cond { c, t, e } => lower_ternary(low, c, t, e, &expr.ty, expr.prov, fuel),
        ExprKind::Cast { ty, e } => lower_cast(low, ty, e, expr.prov, fuel),
        ExprKind::InstanceOf { e, ty } => {
            let ev = lower_expr(low, e, true, fuel)?;
            let tid = erase_jtype(symbols, ty)
                .ok_or_else(|| Unverified::NoLowering("instanceof type".into()))?;
            low.ssa
                .emit_val(
                    TypeHint::Prim(Prim::Boolean),
                    None,
                    expr.prov,
                    fuel,
                    |dst| DraftOp::InstanceOf {
                        dst,
                        obj: ev,
                        ty: tid,
                    },
                )
                .map_err(ssa_to_unverified)
        }
        ExprKind::ClassLit(ty) => lower_class_lit(low, ty, expr.prov, fuel),
        ExprKind::Lambda {
            params,
            body,
            origin,
            ..
        } => lower_lambda_expr(low, params, body, origin, &expr.ty, expr.prov, fuel),
        ExprKind::MethodRef {
            qualifier, method, ..
        } => lower_method_ref(low, qualifier, *method, &expr.ty, expr.prov, fuel),
        ExprKind::CallSite { site, args } => {
            let mut vals = Vec::with_capacity(args.len());
            for a in args {
                vals.push(lower_expr(low, a, true, fuel)?);
            }
            let tid = erase_jtype(symbols, &expr.ty);
            let hint = type_hint_of_jtype(symbols, &expr.ty);
            if need_val && !expr.ty.is_void() {
                low.ssa
                    .emit_val(hint, tid, expr.prov, fuel, |dst| DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Custom,
                        target: InvokeTarget::CallSite(*site),
                        args: vals,
                    })
                    .map_err(ssa_to_unverified)
            } else {
                low.ssa
                    .emit(
                        DraftOp::Invoke {
                            dst: None,
                            kind: InvokeKind::Custom,
                            target: InvokeTarget::CallSite(*site),
                            args: vals,
                        },
                        expr.prov,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
                dummy_void(low, fuel)
            }
        }
        ExprKind::MethodHandleConst(mh) => {
            let tid = symbols.lookup_type("Ljava/lang/invoke/MethodHandle;");
            low.ssa
                .emit_const(
                    ConstValue::MethodHandle(*mh),
                    tid.map_or(TypeHint::Ref, TypeHint::Exact),
                    tid,
                    expr.prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)
        }
        ExprKind::MethodTypeConst(mt) => {
            let tid = symbols.lookup_type("Ljava/lang/invoke/MethodType;");
            low.ssa
                .emit_const(
                    ConstValue::MethodType(*mt),
                    tid.map_or(TypeHint::Ref, TypeHint::Exact),
                    tid,
                    expr.prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)
        }
        other => {
            if low.cx.kotlin.is_some() {
                crate::kotlin::expr::lower_kotlin_expr(low, expr, need_val, fuel)
            } else {
                let name = other.kotlin_name().unwrap_or("unknown expr");
                Err(Unverified::NoLowering(name.into()))
            }
        }
    }
}

fn dummy_void(low: &mut MethodLowerer<'_, '_>, fuel: &mut Fuel) -> Result<DraftVal, Unverified> {
    low.ssa
        .emit_const(ConstValue::I32(0), TypeHint::Int32, None, None, fuel)
        .map_err(ssa_to_unverified)
}

fn lower_literal(
    low: &mut MethodLowerer<'_, '_>,
    lit: &Literal,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    let (cv, hint, ty) = match lit {
        Literal::Null => (ConstValue::I32(0), TypeHint::Null, None),
        Literal::Bool(b) => (
            ConstValue::I32(i32::from(*b)),
            TypeHint::Prim(Prim::Boolean),
            None,
        ),
        Literal::Byte(v) => (
            ConstValue::I32(i32::from(*v)),
            TypeHint::Prim(Prim::Byte),
            None,
        ),
        Literal::Short(v) => (
            ConstValue::I32(i32::from(*v)),
            TypeHint::Prim(Prim::Short),
            None,
        ),
        Literal::Char(c) => (
            ConstValue::I32(i32::from(*c)),
            TypeHint::Prim(Prim::Char),
            None,
        ),
        Literal::Int(v) => (ConstValue::I32(*v), TypeHint::Prim(Prim::Int), None),
        Literal::Long(v) => (ConstValue::I64(*v), TypeHint::Wide, None),
        Literal::Float(bits) => (
            ConstValue::I32(*bits as i32),
            TypeHint::Prim(Prim::Float),
            None,
        ),
        Literal::Double(bits) => (ConstValue::I64(*bits as i64), TypeHint::Wide, None),
        Literal::Str(js) => {
            let tid = low.ssa.add_text(js.units());
            let sty = symbols.lookup_type("Ljava/lang/String;");
            (
                ConstValue::Text(tid),
                sty.map_or(TypeHint::Ref, TypeHint::Exact),
                sty,
            )
        }
    };
    low.ssa
        .emit_const(cv, hint, ty, prov, fuel)
        .map_err(ssa_to_unverified)
}

/// Returns `true` iff `target_ty` is an actual enclosing ancestor of `start_cls` reachable
/// through non-static enclosing scopes (no static nested class or static enclosing method along
/// the path).
fn is_enclosing_ancestor(
    cx: &JavaUnitCx<'_>,
    start_cls: ClassId,
    start_ty: TypeId,
    target_ty: TypeId,
) -> bool {
    let symbols = cx.symbols();
    let mut cur_cls = Some(start_cls);
    let mut cur_ty = start_ty;
    for _ in 0..32 {
        if cur_cls.is_some_and(|cid| cx.placed_in_static.contains(&cid)) {
            return false;
        }
        let decl = cx.program.class_decl(cur_ty);
        // Kotlinc sets `ACC_STATIC` on anonymous classes declared inside an instance
        // method/constructor even though they still capture enclosing `this`. Only treat
        // `decl.access.is_static()` as breaking the enclosing `this` chain when `enclosing` is
        // NOT a non-static method.
        let encl_is_non_static_method = decl.as_ref().is_some_and(|d| {
            matches!(d.enclosing, dexrs_model::Enclosing::Method(m)
                if cx
                    .program
                    .method_def(m)
                    .and_then(|(cd, idx)| cd.methods.get(idx))
                    .is_some_and(|md| !md.access.is_static()))
        });
        if decl
            .as_ref()
            .is_some_and(|d| d.access.is_static() && !encl_is_non_static_method)
        {
            return false;
        }
        let encl_ty = match decl.as_ref().map(|d| d.enclosing) {
            Some(dexrs_model::Enclosing::Class(t)) => Some(t),
            Some(dexrs_model::Enclosing::Method(m)) => {
                if cx
                    .program
                    .method_def(m)
                    .and_then(|(cd, idx)| cd.methods.get(idx))
                    .is_some_and(|md| md.access.is_static())
                {
                    return false;
                }
                symbols.get_method(m).map(|ms| ms.class)
            }
            Some(dexrs_model::Enclosing::None) | None => cur_cls
                .and_then(|cid| cx.enclosing_class.get(&cid))
                .and_then(|eid| cx.class_by_id.get(eid))
                .map(|c| c.ty),
        };
        let Some(next_ty) = encl_ty else {
            return false;
        };
        if next_ty == cur_ty {
            return false;
        }
        if next_ty == target_ty
            || cx
                .program
                .class(next_ty)
                .is_some_and(|cd| cd.interfaces.contains(&target_ty))
        {
            return true;
        }
        cur_ty = next_ty;
        cur_cls = cx.class_by_ty.get(&next_ty).map(|c| c.id);
    }
    false
}

fn lower_outer_this(
    low: &mut MethodLowerer<'_, '_>,
    target_ty: TypeId,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let this_val = low
        .this_val
        .ok_or_else(|| Unverified::NoLowering("OuterThis in static method".into()))?;
    // First determine whether the `outer_field` (`this$N`) chain reaches `target_ty` (standard
    // javac nested inner classes). Only fall back to a direct ancestor `HideKind::InnerClassField`
    // (`Synthetic::Enclosing(target_ty)`, used by kotlinc/R8 when intermediate `this$1` is absent)
    // when the `outer_field` chain does not reach `target_ty`.
    let mut chain: Vec<(FieldId, TypeId)> = Vec::new();
    let mut probe_cls = low.class.id;
    let mut probe_ty = low.class.ty;
    let mut reached = false;
    for _ in 0..32 {
        if probe_ty == target_ty {
            reached = true;
            break;
        }
        if let Some(cd) = low.cx.program.get_class_by_id(probe_cls) {
            if cd.interfaces.contains(&target_ty) {
                reached = true;
                break;
            }
        }
        if let Some(&(fid, next_ty)) = low.cx.outer_field.get(&probe_cls) {
            chain.push((fid, next_ty));
            probe_ty = next_ty;
            if let Some(next_c) = low.cx.class_by_ty.get(&next_ty) {
                probe_cls = next_c.id;
            } else {
                reached = next_ty == target_ty;
                break;
            }
        } else {
            break;
        }
    }
    if reached {
        let mut cur_val = this_val;
        for (fid, next_ty) in chain {
            cur_val = low
                .ssa
                .emit_val(TypeHint::Exact(next_ty), Some(next_ty), prov, fuel, |dst| {
                    DraftOp::InstanceGet {
                        dst,
                        kind: ElemKind::Object,
                        obj: cur_val,
                        field: fid,
                    }
                })
                .map_err(ssa_to_unverified)?;
        }
        return Ok(cur_val);
    }
    // Direct ancestor capture fallback (`Synthetic::Enclosing(target_ty)`).
    let symbols = low.cx.symbols();
    let decl_is_static_class = low.cx.program.class_decl(low.class.ty).is_some_and(|d| {
        d.access.is_static()
            && !matches!(d.enclosing, dexrs_model::Enclosing::Method(m)
                if low
                    .cx
                    .program
                    .method_def(m)
                    .and_then(|(cd, idx)| cd.methods.get(idx))
                    .is_some_and(|md| !md.access.is_static()))
    });
    let in_static_context = low.cx.placed_in_static.contains(&low.class.id)
        || low.class.access.is_static()
        || decl_is_static_class;
    let direct_encl = if !in_static_context
        && is_enclosing_ancestor(low.cx, low.class.id, low.class.ty, target_ty)
    {
        let class_captured = low.cx.all_captured_fields.get(&low.class.id);
        low.class
            .fields()
            .find(|f| {
                f.hidden
                    .as_ref()
                    .is_some_and(|h| matches!(h.why, dexrs_ast::HideKind::InnerClassField))
                    && symbols.get_field(f.id).map(|fs| fs.ty) == Some(target_ty)
                    && symbols
                        .get_field(f.id)
                        .and_then(|fs| symbols.get_string(fs.name))
                        .is_none_or(|n| !n.starts_with("val$") && !n.starts_with("arg$"))
                    && !low.captured_map.values().any(|&cf| cf == f.id)
                    && !class_captured.is_some_and(|s| s.contains(&f.id))
            })
            .map(|f| f.id)
    } else {
        None
    };
    if let Some(fid) = direct_encl {
        return low
            .ssa
            .emit_val(
                TypeHint::Exact(target_ty),
                Some(target_ty),
                prov,
                fuel,
                |dst| DraftOp::InstanceGet {
                    dst,
                    kind: ElemKind::Object,
                    obj: this_val,
                    field: fid,
                },
            )
            .map_err(ssa_to_unverified);
    }
    // Partial chain fallback (preserves previous behaviour when `target_ty` is not in the unit).
    let mut cur_val = this_val;
    for (fid, next_ty) in chain {
        cur_val = low
            .ssa
            .emit_val(TypeHint::Exact(next_ty), Some(next_ty), prov, fuel, |dst| {
                DraftOp::InstanceGet {
                    dst,
                    kind: ElemKind::Object,
                    obj: cur_val,
                    field: fid,
                }
            })
            .map_err(ssa_to_unverified)?;
    }
    Ok(cur_val)
}

/// Returns `true` iff parameter `idx` of `target` is declared as plain `java.lang.Object` (not a
/// generic type variable `T`), in which case `javac` (`TransTypes.retype`) emits no erasure
/// `CheckCast` on the argument expression.
fn is_plain_object_param(
    low: &MethodLowerer<'_, '_>,
    target: InvokeTarget,
    kind: InvokeKind,
    idx: usize,
) -> bool {
    let InvokeTarget::Method(mid) = target else {
        return false;
    };
    let obj_ty = low.cx.program.object_type();
    if let Some((_, m_ast)) = low.cx.method_by_id.get(&mid) {
        if let Some(p) = m_ast.params.get(idx) {
            if let Some(decl) = m_ast.body.local(p.local) {
                return matches!(
                    &decl.ty,
                    JType::Class { ty, args, .. } if *ty == obj_ty && args.is_empty()
                );
            }
        }
    }
    match cached_method_sig(low, mid, kind) {
        None => true,
        Some((_, msig)) => match msig.params.get(idx) {
            Some(SigType::Class(sc)) => {
                sc.package.as_ref() == "java/lang"
                    && sc.parts.len() == 1
                    && sc
                        .parts
                        .first()
                        .is_some_and(|p| p.name.as_ref() == "Object" && p.args.is_empty())
            }
            _ => false,
        },
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "call lowering carries receiver, target, invoke kind, args, type, flags, provenance, and fuel"
)]
fn lower_call<'a>(
    low: &mut MethodLowerer<'a, '_>,
    recv: Option<&'a Expr>,
    target: InvokeTarget,
    kind: InvokeKind,
    call_type_args: &'a [JType],
    args: &'a [Expr],
    extern_info: Option<(TypeId, &'a str, &'a str)>,
    ret_jty: &JType,
    need_val: bool,
    allow_erasure: bool,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    // Under Kotlin `-jvm-default=disable`, `super<Iface>.m(args)` compiles to static
    // `Iface$DefaultImpls.m(this, args)`.
    let (kind, target) = if kind == InvokeKind::Super
        && low
            .cx
            .unit
            .kotlin
            .as_ref()
            .is_some_and(|ku| ku.jvm_default == dexrs_ast::JvmDefaultMode::Disable)
    {
        if let InvokeTarget::Method(mid) = target {
            if let Some(ms) = symbols.get_method(mid) {
                let cdesc = symbols.type_desc(ms.class);
                if let Some(stem) = cdesc.strip_suffix(';') {
                    let di_desc = format!("{stem}$DefaultImpls;");
                    if let (Some(di_ty), Some(mname), Some(pr)) = (
                        symbols.lookup_type(&di_desc),
                        symbols.get_string(ms.name),
                        symbols.get_proto(ms.proto),
                    ) {
                        let mut pdesc = String::from("(");
                        pdesc.push_str(cdesc);
                        for &p in &pr.params {
                            pdesc.push_str(symbols.type_desc(p));
                        }
                        pdesc.push(')');
                        pdesc.push_str(symbols.type_desc(pr.ret));
                        if let Some(di_pr) = symbols.lookup_proto_desc(&pdesc) {
                            if let Some(di_mid) = symbols.lookup_method(di_ty, mname, di_pr) {
                                (InvokeKind::Static, InvokeTarget::Method(di_mid))
                            } else {
                                (kind, target)
                            }
                        } else {
                            (kind, target)
                        }
                    } else {
                        (kind, target)
                    }
                } else {
                    (kind, target)
                }
            } else {
                (kind, target)
            }
        } else {
            (kind, target)
        }
    } else {
        (kind, target)
    };

    let mut call_args = Vec::with_capacity(args.len() + usize::from(recv.is_some()));
    if let Some(r) = recv {
        let mut rv = lower_expr(low, r, true, fuel)?;
        // In Kotlin units, `SmartCastPass` strips casts on smart-cast receivers (e.g.
        // `is Int -> (x as Number).intValue()`): restore `CheckCast(owner)` when the receiver's
        // lowered SSA type is not a subtype of the method's declaring class!
        if low.cx.kotlin.is_some() && !matches!(kind, InvokeKind::Static | InvokeKind::Custom) {
            if let InvokeTarget::Method(mid) = target {
                if let Some(owner_ty) = symbols.get_method(mid).map(|ms| ms.class) {
                    rv = crate::kotlin::expr::ensure_smart_cast_recv(
                        low, rv, owner_ty, r.prov, fuel,
                    )?;
                }
            }
        }
        call_args.push(rv);
    }
    let param_types: Vec<TypeId> = match target {
        InvokeTarget::Method(mid) => symbols
            .get_method(mid)
            .and_then(|ms| symbols.get_proto(ms.proto))
            .map(|pr| pr.params.to_vec())
            .unwrap_or_default(),
        InvokeTarget::Polymorphic { proto, .. } => symbols
            .get_proto(proto)
            .map(|pr| pr.params.to_vec())
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let is_obj_sink_call = match target {
        InvokeTarget::Method(mid) => symbols.get_method(mid).is_some_and(|ms| {
            let cls = symbols.type_desc(ms.class);
            let name = symbols.get_string(ms.name).unwrap_or("");
            (cls == "Ljava/lang/String;" && name == "valueOf")
                || ((cls == "Ljava/lang/StringBuilder;" || cls == "Ljava/lang/StringBuffer;")
                    && name == "append")
        }),
        _ => false,
    };
    // In Kotlin units, legalise unsplices varargs (`listOf(1, 2)`, `String.format("%.2f", x)`):
    // pack trailing arguments into a freshly allocated array when the JVM parameter is `[E` and
    // either the argument count differs or the last argument is not already an array!
    let vararg_split = if low.cx.kotlin.is_some() {
        if let Some(&last_p) = param_types.last() {
            let last_desc = symbols.type_desc(last_p);
            if let Some(comp_desc) = last_desc.strip_prefix('[') {
                let fixed = param_types.len() - 1;
                let needs_pack = args.len() >= fixed
                    && (args.len() != param_types.len()
                        || args.last().is_some_and(|a| {
                            !matches!(a.ty, JType::Array(_)) && a.ty != JType::Null
                        }));
                needs_pack.then_some((fixed, last_p, comp_desc))
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    if let Some((fixed, arr_param_tid, comp_desc)) = vararg_split {
        for (a, &pt) in args.iter().take(fixed).zip(&param_types) {
            let v = if is_obj_sink_call && pt == low.cx.program.object_type() && a.ty.is_reference()
            {
                lower_expr_no_erasure(low, a, fuel)?
            } else {
                lower_expr_to_type_id(low, a, pt, fuel)?
            };
            call_args.push(v);
        }
        let tail = args.get(fixed..).unwrap_or_default();
        let comp_tid = symbols
            .lookup_type(comp_desc)
            .unwrap_or_else(|| low.cx.program.object_type());
        let mut elem_vals = Vec::with_capacity(tail.len());
        let mut common_elem_ty: Option<TypeId> = None;
        let mut same_elem_ty = !tail.is_empty();
        let obj_ty = low.cx.program.object_type();
        for a in tail {
            let ev = lower_expr_to_type_id(low, a, comp_tid, fuel)?;
            if a.ty != JType::Null {
                if let Some(et) = low.ssa.val_type(ev) {
                    match common_elem_ty {
                        None => common_elem_ty = Some(et),
                        Some(prev) if prev == et => {}
                        Some(prev) => {
                            // Compute least common superclass (`Point`/`Circle`/`Rect` -> `Shape`).
                            let mut ancestors = Vec::new();
                            let mut cur = prev;
                            for _ in 0..32 {
                                ancestors.push(cur);
                                match low.cx.program.superclass(cur) {
                                    Some(s) if s != cur => cur = s,
                                    _ => break,
                                }
                            }
                            let mut cur2 = et;
                            let mut lca = None;
                            for _ in 0..32 {
                                if ancestors.contains(&cur2) {
                                    lca = Some(cur2);
                                    break;
                                }
                                match low.cx.program.superclass(cur2) {
                                    Some(s) if s != cur2 => cur2 = s,
                                    _ => break,
                                }
                            }
                            match lca {
                                Some(s) if s != obj_ty => common_elem_ty = Some(s),
                                _ => match common_interface(low.cx.program, prev, et) {
                                    Some(i) => common_elem_ty = Some(i),
                                    None => same_elem_ty = false,
                                },
                            }
                        }
                    }
                } else {
                    same_elem_ty = false;
                }
            }
            elem_vals.push(ev);
        }
        // An explicit type argument is `T`, and kotlinc allocates its array: `listOf<Any>(1, f)`.
        let explicit = match call_type_args {
            [t] if comp_desc == "Ljava/lang/Object;" => t.class_id(),
            _ => None,
        };
        let alloc_arr_tid =
            if comp_desc == "Ljava/lang/Object;" && (same_elem_ty || explicit.is_some()) {
                explicit
                    .or(common_elem_ty)
                    .and_then(|et| symbols.lookup_type(&format!("[{}", symbols.type_desc(et))))
                    .unwrap_or(arr_param_tid)
            } else {
                arr_param_tid
            };
        let len_v = low
            .ssa
            .emit_const(
                ConstValue::I32(elem_vals.len() as i32),
                TypeHint::Int32,
                symbols.lookup_type("I"),
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        let arr_v = low
            .ssa
            .emit_val(
                TypeHint::Exact(alloc_arr_tid),
                Some(alloc_arr_tid),
                prov,
                fuel,
                |dst| DraftOp::NewArray {
                    dst,
                    ty: alloc_arr_tid,
                    len: len_v,
                },
            )
            .map_err(ssa_to_unverified)?;
        let ek = super::elem_kind_of_type_id(symbols, comp_tid);
        for (idx, ev) in elem_vals.into_iter().enumerate() {
            let iv = low
                .ssa
                .emit_const(
                    ConstValue::I32(idx as i32),
                    TypeHint::Int32,
                    symbols.lookup_type("I"),
                    prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            low.ssa
                .emit(
                    DraftOp::ArrayPut {
                        kind: ek,
                        array: arr_v,
                        index: iv,
                        value: ev,
                    },
                    prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
        }
        call_args.push(arr_v);
    } else {
        let target_mid = match target {
            InvokeTarget::Method(mid) => Some(mid),
            _ => None,
        };
        for (i, a) in args.iter().enumerate() {
            let v = if let Some(&pt) = param_types.get(i) {
                if pt == low.cx.program.object_type()
                    && a.ty.is_reference()
                    && (is_obj_sink_call
                        || (low.cx.kotlin.is_none() && is_plain_object_param(low, target, kind, i)))
                {
                    lower_expr_no_erasure(low, a, fuel)?
                } else {
                    crate::kotlin::expr::lower_call_arg_to_type_id(
                        low, target_mid, kind, i, a, pt, fuel,
                    )?
                }
            } else {
                lower_expr(low, a, true, fuel)?
            };
            call_args.push(v);
        }
    }
    let ret_tid = match target {
        InvokeTarget::Method(mid) => symbols
            .get_method(mid)
            .and_then(|ms| symbols.get_proto(ms.proto))
            .map(|pr| pr.ret),
        InvokeTarget::Polymorphic { proto, .. } => symbols.get_proto(proto).map(|pr| pr.ret),
        _ => erase_jtype(symbols, ret_jty),
    };
    let is_void = ret_tid.is_some_and(|t| symbols.prim(t) == Some(Prim::Void)) || ret_jty.is_void();
    if !is_void && need_val {
        let hint = ret_tid.map_or_else(
            || type_hint_of_jtype(symbols, ret_jty),
            |t| type_hint_of_type_id(symbols, t),
        );
        let raw = low
            .ssa
            .emit_val(hint, ret_tid, prov, fuel, |dst| DraftOp::Invoke {
                dst: Some(dst),
                kind,
                target,
                args: call_args,
            })
            .map_err(ssa_to_unverified)?;
        if !allow_erasure {
            return Ok(raw);
        }
        // JLS §10.7: `T[].clone()` has covariant return type `T[]` (erased `Object` in bytecode).
        // `Enum.valueOf(E.class, s)` has generic return type `E` (erased `Enum` in bytecode).
        let special_ret = match (target, recv, args) {
            (InvokeTarget::Method(mid), Some(r), [])
                if matches!(r.ty, JType::Array(_))
                    && symbols
                        .get_method(mid)
                        .and_then(|ms| symbols.get_string(ms.name))
                        == Some("clone") =>
            {
                Some(r.ty.clone())
            }
            (InvokeTarget::Method(mid), None, [cls_arg, _])
                if symbols.get_method(mid).is_some_and(|ms| {
                    symbols.type_desc(ms.class) == "Ljava/lang/Enum;"
                        && symbols.get_string(ms.name) == Some("valueOf")
                }) =>
            {
                if let ExprKind::ClassLit(cty) = &cls_arg.kind {
                    Some(cty.clone())
                } else {
                    None
                }
            }
            _ => None,
        };
        let effective_ret = special_ret
            .or_else(|| {
                refine_generic_call_return(
                    low,
                    recv,
                    target,
                    kind,
                    call_type_args,
                    args,
                    extern_info,
                    ret_tid,
                    ret_jty,
                )
            })
            .unwrap_or_else(|| ret_jty.clone());
        maybe_erasure_cast(low, raw, ret_tid, &effective_ret, prov, fuel)
    } else {
        low.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind,
                    target,
                    args: call_args,
                },
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        dummy_void(low, fuel)
    }
}

/// Inlines legalise's synthesised helpers (`dexrs$pre`, `dexrs$arg`, `dexrs$clinit`,
/// `dexrs$super$`, `dexrs$sneaky`, enum `values`) (`docs/VERIFY.md` §2.1).
#[allow(
    clippy::too_many_arguments,
    reason = "synth-call lowering carries class, name, receiver, args, return type, flags, provenance, and fuel"
)]
fn lower_synth_call<'a>(
    low: &mut MethodLowerer<'a, '_>,
    class: TypeId,
    name: &str,
    recv: Option<&'a Expr>,
    args: &'a [Expr],
    ret_jty: &JType,
    need_val: bool,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    if name == "dexrs$sneaky" {
        if let Some(a) = args.first() {
            return lower_expr(low, a, true, fuel);
        }
    }
    // Synthesised enum `values()` call (when R8 removed or renamed `values()`).
    if name == "values" && recv.is_none() && args.is_empty() {
        let symbols = low.cx.symbols();
        if let Some(proto) = symbols.lookup_proto_desc(&format!("()[{}", symbols.type_desc(class)))
        {
            if let Some(mid) = symbols.lookup_method(class, "values", proto) {
                return lower_call(
                    low,
                    None,
                    InvokeTarget::Method(mid),
                    InvokeKind::Static,
                    &[],
                    &[],
                    None,
                    ret_jty,
                    need_val,
                    true,
                    prov,
                    fuel,
                );
            }
        }
        // R8 removed or renamed `values()`: javac compiles `values()` in an enum class to
        // `(E[]) $VALUES.clone()`.
        let arr_ty = symbols.array_of(class);
        if let Some(cls) = low.cx.class_by_ty.get(&class) {
            if let Some(vf) = cls.fields().find(|f| {
                f.hidden
                    .as_ref()
                    .is_some_and(|h| matches!(h.why, dexrs_ast::HideKind::EnumSupport))
                    && symbols
                        .get_field(f.id)
                        .is_some_and(|fs| Some(fs.ty) == arr_ty)
            }) {
                let arr_v = low
                    .ssa
                    .emit_val(
                        arr_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                        arr_ty,
                        prov,
                        fuel,
                        |dst| DraftOp::StaticGet {
                            dst,
                            kind: ElemKind::Object,
                            field: dexrs_ir::FieldTarget::Field(vf.id),
                        },
                    )
                    .map_err(ssa_to_unverified)?;
                if let Some(clone_target) = jdk_invoke_target(
                    low.cx,
                    &mut low.ssa,
                    "Ljava/lang/Object;",
                    "clone",
                    "()Ljava/lang/Object;",
                ) {
                    let obj_ty = low.cx.program.object_type();
                    let cloned = low
                        .ssa
                        .emit_val(TypeHint::Exact(obj_ty), Some(obj_ty), prov, fuel, |dst| {
                            DraftOp::Invoke {
                                dst: Some(dst),
                                kind: InvokeKind::Virtual,
                                target: clone_target,
                                args: vec![arr_v],
                            }
                        })
                        .map_err(ssa_to_unverified)?;
                    if let Some(at) = arr_ty {
                        return low
                            .ssa
                            .emit_val(TypeHint::Exact(at), Some(at), prov, fuel, |dst| {
                                DraftOp::CheckCast {
                                    dst,
                                    obj: cloned,
                                    ty: at,
                                }
                            })
                            .map_err(ssa_to_unverified);
                    }
                    return Ok(cloned);
                }
            }
        }
    }
    // Look up the `SynthMethodAst` in the unit and inline its body!
    if let Some(&synth) = low.cx.synth_by_key.get(&(class, name.into())) {
        return inline_synth_method(low, synth, recv, args, ret_jty, need_val, prov, fuel);
    }
    if low.cx.kotlin.is_some() {
        return crate::kotlin::expr::lower_kotlin_synth_call(
            low, class, name, recv, args, ret_jty, need_val, prov, fuel,
        );
    }
    Err(Unverified::NoLowering(format!("synth call: {name}").into()))
}

#[allow(
    clippy::too_many_arguments,
    reason = "synth-method inlining carries synth AST, receiver, args, return type, flags, provenance, and fuel"
)]
fn inline_synth_method<'a>(
    low: &mut MethodLowerer<'a, '_>,
    synth: &'a SynthMethodAst,
    recv: Option<&'a Expr>,
    args: &'a [Expr],
    ret_jty: &JType,
    need_val: bool,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    low.with_depth(|low| {
        inline_synth_method_inner(low, synth, recv, args, ret_jty, need_val, prov, fuel)
    })
}

#[allow(
    clippy::too_many_arguments,
    reason = "inner helper for depth-guarded synth-method inlining"
)]
fn inline_synth_method_inner<'a>(
    low: &mut MethodLowerer<'a, '_>,
    synth: &'a SynthMethodAst,
    recv: Option<&'a Expr>,
    args: &'a [Expr],
    ret_jty: &JType,
    need_val: bool,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    // Evaluate receiver and arguments in caller's scope BEFORE switching locals!
    let recv_val = match recv {
        Some(r) => Some(lower_expr(low, r, true, fuel)?),
        None => None,
    };
    let mut arg_vals = Vec::with_capacity(args.len());
    for (i, a) in args.iter().enumerate() {
        let pty = synth
            .params
            .get(i)
            .and_then(|p| synth.body.local(p.local))
            .map(|d| d.ty.clone());
        let v = if let Some(t) = pty {
            lower_expr_to_type(low, a, &t, fuel)?
        } else {
            lower_expr(low, a, true, fuel)?
        };
        arg_vals.push(v);
    }

    // Allocate fresh `VarKey`s for every local in `synth.body.locals`.
    let mut remap: BTreeMap<LocalId, VarKey> = BTreeMap::new();
    for (i, decl) in synth.body.locals.iter().enumerate() {
        let tid = erase_jtype(low.cx.symbols(), &decl.ty);
        let hint = type_hint_of_jtype(low.cx.symbols(), &decl.ty);
        let vk = low.ssa.fresh_var(hint, tid);
        remap.insert(LocalId(i as u32), vk);
    }
    for (jp, val) in synth.params.iter().zip(arg_vals) {
        if let Some(&vk) = remap.get(&jp.local) {
            low.ssa.write_var(vk, val);
        }
    }

    let ret_var = if need_val && !ret_jty.is_void() && !synth.ret.is_void() {
        let tid = erase_jtype(low.cx.symbols(), ret_jty);
        let hint = type_hint_of_jtype(low.cx.symbols(), ret_jty);
        Some(low.ssa.fresh_var(hint, tid))
    } else {
        None
    };
    let cont_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;

    // Swap in synth's locals, this_val, ret_ty, and inline_return target.
    let saved_locals = std::mem::replace(&mut low.locals, &synth.body.locals);
    let saved_this = if let Some(rv) = recv_val {
        low.this_val.replace(rv)
    } else {
        low.this_val
    };
    let saved_ret = std::mem::replace(&mut low.ret_ty, synth.ret.clone());
    let saved_remap = low.synth_local_vars.replace(remap);
    let saved_inline_ret = low.inline_return.replace((ret_var, cont_b));

    let res = low.lower_stmts(&synth.body.stmts, fuel);

    low.locals = saved_locals;
    low.this_val = saved_this;
    low.ret_ty = saved_ret;
    low.synth_local_vars = saved_remap;
    low.inline_return = saved_inline_ret;
    res?;

    if low.ssa.current_block().is_some() {
        low.ssa
            .terminate_goto(cont_b, prov)
            .map_err(ssa_to_unverified)?;
    }
    low.ssa
        .seal_block(cont_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(cont_b);

    if let Some(rv) = ret_var {
        low.ssa.read_var(rv, fuel).map_err(ssa_to_unverified)
    } else {
        dummy_void(low, fuel)
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "new-expression lowering carries outer expr, type, ctor, args, anon body, provenance, and fuel"
)]
fn lower_new<'a>(
    low: &mut MethodLowerer<'a, '_>,
    outer: Option<&'a Expr>,
    ty: &JType,
    ctor: Option<MethodId>,
    args: &'a [Expr],
    body: Option<dexrs_model::ClassId>,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    let alloc_ty = body
        .and_then(|cid| low.cx.class_by_id.get(&cid))
        .map(|c| c.ty)
        .or_else(|| erase_jtype(symbols, ty))
        .ok_or_else(|| Unverified::NoLowering("new type".into()))?;

    let outer_v = match outer {
        Some(o) => Some(lower_expr(low, o, true, fuel)?),
        None => None,
    };

    let obj = low
        .ssa
        .emit_val(
            TypeHint::Exact(alloc_ty),
            Some(alloc_ty),
            prov,
            fuel,
            |dst| DraftOp::NewInstance { dst, ty: alloc_ty },
        )
        .map_err(ssa_to_unverified)?;

    // javac emits `Objects.requireNonNull(outer)` AFTER `new-instance` and BEFORE `<init>` for
    // `outer.new Inner(..)` when `outer` is not `this` / `Outer.this`.
    if let (Some(o), Some(ov)) = (outer, outer_v) {
        if !matches!(o.kind, ExprKind::This | ExprKind::OuterThis(_)) {
            if let Some(req) = jdk_invoke_target(
                low.cx,
                &mut low.ssa,
                "Ljava/util/Objects;",
                "requireNonNull",
                "(Ljava/lang/Object;)Ljava/lang/Object;",
            ) {
                low.ssa
                    .emit(
                        DraftOp::Invoke {
                            dst: None,
                            kind: InvokeKind::Static,
                            target: req,
                            args: vec![ov],
                        },
                        prov,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
            }
        }
    }

    // Determine constructor method id. When `body` is present (anonymous class), the bytecode
    // ALWAYS calls the anonymous class's own `<init>`, NOT `ctor` (which names the superclass
    // constructor for Java overload resolution).
    let mut target_ctor = if let Some(cid) = body {
        low.cx
            .class_by_id
            .get(&cid)
            .and_then(|cls| {
                cls.methods()
                    .find(|m| m.kind == dexrs_ast::MethodKind::Constructor)
                    .map(|m| m.id)
            })
            .or(ctor)
    } else {
        ctor.or_else(|| {
            let descs: Vec<&str> = args
                .iter()
                .filter_map(|a| erase_jtype(symbols, &a.ty).map(|t| symbols.type_desc(t)))
                .collect();
            lookup_ctor(symbols, alloc_ty, &descs)
        })
    };

    let param_types: Vec<TypeId> = target_ctor
        .and_then(|mid| symbols.get_method(mid))
        .and_then(|ms| symbols.get_proto(ms.proto))
        .map(|pr| pr.params.to_vec())
        .unwrap_or_default();

    let mut call_args = vec![obj];
    if let Some(target_mid) = target_ctor {
        if let Some((dropped, stores)) = low.cx.ctor_folds.get(&target_mid) {
            // Re-insert dropped outer instance and captured local arguments!
            let mut exp_iter = args.iter();
            let mut used_caps: std::collections::BTreeSet<LocalId> =
                std::collections::BTreeSet::new();
            let outer_fid = body
                .or_else(|| low.cx.class_by_ty.get(&alloc_ty).map(|c| c.id))
                .and_then(|cid| low.cx.outer_field.get(&cid).map(|&(f, _)| f));
            for (jvm_i, &pty) in param_types.iter().enumerate() {
                if let Some(d_pos) = dropped.iter().position(|&d| d as usize == jvm_i) {
                    let fid = stores.get(d_pos).copied();
                    if fid == outer_fid {
                        let ov = if let Some(ov) = outer_v {
                            ov
                        } else {
                            lower_outer_this(low, pty, prov, fuel)?
                        };
                        call_args.push(ov);
                    } else if let Some(cid) =
                        body.or_else(|| low.cx.class_by_ty.get(&alloc_ty).map(|c| c.id))
                    {
                        let cap_val =
                            find_captured_arg(low, cid, fid, pty, &mut used_caps, prov, fuel)?;
                        call_args.push(cap_val);
                    }
                } else if let Some(a) = exp_iter.next() {
                    let v = crate::kotlin::expr::lower_call_arg_to_type_id(
                        low,
                        Some(target_mid),
                        InvokeKind::Direct,
                        jvm_i,
                        a,
                        pty,
                        fuel,
                    )?;
                    call_args.push(v);
                }
            }
        } else if low.cx.kotlin.is_some()
            && usize::from(outer_v.is_some()) + args.len() < param_types.len()
        {
            // Kotlin constructor call with omitted trailing default arguments: find synthetic
            // `<init>(P..., int mask..., DefaultConstructorMarker)V` and populate defaults + mask.
            let prefix_len = param_types.len();
            let synth_ctor = low.cx.program.class(alloc_ty).and_then(|cdef| {
                cdef.methods.iter().find_map(|md| {
                    let ms = symbols.get_method(md.id)?;
                    if symbols.get_string(ms.name) != Some("<init>") {
                        return None;
                    }
                    let pr = symbols.get_proto(ms.proto)?;
                    if pr.params.len() >= prefix_len + 2
                        && pr.params.get(..prefix_len) == Some(param_types.as_slice())
                        && pr.params.last().is_some_and(|&last| {
                            symbols.type_desc(last)
                                == "Lkotlin/jvm/internal/DefaultConstructorMarker;"
                                || low.cx.kotlin.is_some_and(|kp| {
                                    kp.runtime().role_of_type(last)
                                        == Some(dexrs_kotlin::RuntimeRole::DefaultConstructorMarker)
                                })
                        })
                    {
                        Some((md.id, pr.params.len() - prefix_len - 1))
                    } else {
                        None
                    }
                })
            });
            if let Some((def_mid, n_masks)) = synth_ctor {
                target_ctor = Some(def_mid);
                if let Some(ov) = outer_v {
                    call_args.push(ov);
                }
                let base = usize::from(outer_v.is_some());
                let mut masks = vec![0i32; n_masks];
                for (i, &pt) in param_types.iter().skip(base).enumerate() {
                    if let Some(a) = args.get(i) {
                        call_args.push(crate::kotlin::expr::lower_call_arg_to_type_id(
                            low,
                            Some(target_mid),
                            InvokeKind::Direct,
                            base + i,
                            a,
                            pt,
                            fuel,
                        )?);
                    } else {
                        if let Some(slot) = masks.get_mut(i / 32) {
                            *slot |= 1i32.wrapping_shl((i % 32) as u32);
                        }
                        call_args.push(crate::kotlin::expr::zero_for_type_id(low, pt, prov, fuel)?);
                    }
                }
                for m in masks {
                    let mv = low
                        .ssa
                        .emit_const(
                            ConstValue::I32(m),
                            TypeHint::Int32,
                            symbols.lookup_type("I"),
                            prov,
                            fuel,
                        )
                        .map_err(ssa_to_unverified)?;
                    call_args.push(mv);
                }
                let null_m = low
                    .ssa
                    .emit_const(ConstValue::I32(0), TypeHint::Null, None, prov, fuel)
                    .map_err(ssa_to_unverified)?;
                call_args.push(null_m);
            } else {
                if let Some(ov) = outer_v {
                    call_args.push(ov);
                }
                for (i, a) in args.iter().enumerate() {
                    let p_idx = usize::from(outer_v.is_some()) + i;
                    let v = if let Some(&pt) = param_types.get(p_idx) {
                        crate::kotlin::expr::lower_call_arg_to_type_id(
                            low,
                            Some(target_mid),
                            InvokeKind::Direct,
                            p_idx,
                            a,
                            pt,
                            fuel,
                        )?
                    } else {
                        lower_expr(low, a, true, fuel)?
                    };
                    call_args.push(v);
                }
            }
        } else {
            if let Some(ov) = outer_v {
                call_args.push(ov);
            }
            for (i, a) in args.iter().enumerate() {
                let p_idx = usize::from(outer_v.is_some()) + i;
                let v = if let Some(&pt) = param_types.get(p_idx) {
                    crate::kotlin::expr::lower_call_arg_to_type_id(
                        low,
                        Some(target_mid),
                        InvokeKind::Direct,
                        p_idx,
                        a,
                        pt,
                        fuel,
                    )?
                } else {
                    lower_expr(low, a, true, fuel)?
                };
                call_args.push(v);
            }
        }
    }

    if let Some(mid) = target_ctor {
        low.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(mid),
                    args: call_args,
                },
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
    }
    Ok(obj)
}

fn find_captured_arg(
    low: &mut MethodLowerer<'_, '_>,
    cls_id: dexrs_model::ClassId,
    field: Option<dexrs_model::FieldId>,
    expected_ty: TypeId,
    used: &mut std::collections::BTreeSet<LocalId>,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    // If an inner/anonymous/coroutine class is creating a new instance of ITSELF (e.g.
    // `SuspendLambda.create`), each captured argument comes from `this.<field>`, not a local of
    // the enclosing method!
    if low.class.id == cls_id {
        if let (Some(fid), Some(tv)) = (field, low.this_val) {
            let ek = field_elem_kind(symbols, fid);
            let fty = symbols.get_field(fid).map(|f| f.ty);
            let hint = fty.map_or(TypeHint::Unknown, |t| type_hint_of_type_id(symbols, t));
            return low
                .ssa
                .emit_val(hint, fty, prov, fuel, |dst| DraftOp::InstanceGet {
                    dst,
                    kind: ek,
                    obj: tv,
                    field: fid,
                })
                .map_err(ssa_to_unverified);
        }
    }
    // Extract stripped capture name from `val$<name>` if available.
    let field_hint = field
        .and_then(|f| symbols.get_field(f))
        .and_then(|fs| symbols.get_string(fs.name))
        .and_then(|n| n.strip_prefix("val$"));

    if let Some(cls) = low.cx.class_by_id.get(&cls_id) {
        // First pass: exact name match (`val$<name>` == outer local's name hint) + matching type.
        if let Some(fh) = field_hint {
            for m in cls.methods() {
                for decl in &m.body.locals {
                    if let LocalRole::Captured(outer_local) = decl.role {
                        if used.contains(&outer_local) {
                            continue;
                        }
                        if erase_jtype(symbols, &decl.ty) != Some(expected_ty) {
                            continue;
                        }
                        let outer_name = low
                            .local_decl(outer_local)
                            .and_then(dexrs_ast::LocalDecl::dex_hint)
                            .and_then(|s| symbols.get_string(s));
                        if outer_name == Some(fh) {
                            used.insert(outer_local);
                            if let Some(&encl_fid) = low.captured_map.get(&outer_local) {
                                if let Some(tv) = low.this_val {
                                    let ek = field_elem_kind(symbols, encl_fid);
                                    let fty = symbols.get_field(encl_fid).map(|f| f.ty);
                                    let hint = fty.map_or(TypeHint::Unknown, |t| {
                                        type_hint_of_type_id(symbols, t)
                                    });
                                    return low
                                        .ssa
                                        .emit_val(hint, fty, prov, fuel, |dst| {
                                            DraftOp::InstanceGet {
                                                dst,
                                                kind: ek,
                                                obj: tv,
                                                field: encl_fid,
                                            }
                                        })
                                        .map_err(ssa_to_unverified);
                                }
                            }
                            let vk = low.var_of(outer_local);
                            return low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified);
                        }
                    }
                }
            }
        }
        // Second pass: next unused `LocalRole::Captured` of matching type.
        for m in cls.methods() {
            for decl in &m.body.locals {
                if let LocalRole::Captured(outer_local) = decl.role {
                    if used.contains(&outer_local) {
                        continue;
                    }
                    if erase_jtype(symbols, &decl.ty) == Some(expected_ty) {
                        used.insert(outer_local);
                        // If `outer_local` is itself a `Captured` local in `low`'s class (a nested
                        // anonymous class capturing an outer class's captured field!), read it
                        // through `low.captured_map` (`this.<field>`) instead of `ssa.read_var`!
                        if let Some(&encl_fid) = low.captured_map.get(&outer_local) {
                            if let Some(tv) = low.this_val {
                                let ek = field_elem_kind(symbols, encl_fid);
                                let fty = symbols.get_field(encl_fid).map(|f| f.ty);
                                let hint = fty.map_or(TypeHint::Unknown, |t| {
                                    type_hint_of_type_id(symbols, t)
                                });
                                return low
                                    .ssa
                                    .emit_val(hint, fty, prov, fuel, |dst| DraftOp::InstanceGet {
                                        dst,
                                        kind: ek,
                                        obj: tv,
                                        field: encl_fid,
                                    })
                                    .map_err(ssa_to_unverified);
                            }
                        }
                        let vk = low.var_of(outer_local);
                        if !low.ssa.has_any_def(vk) {
                            if let Some(bv) = low.builder_cont_val {
                                let ed = symbols.type_desc(expected_ty);
                                if ed.contains("Continuation") {
                                    return Ok(bv);
                                }
                            }
                        }
                        return low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified);
                    }
                }
            }
        }
    }
    // Fallback: if `expected_ty` is an enclosing class type (`val$this$0`), read OuterThis.
    if low.class.ty == expected_ty || low.cx.class_by_ty.contains_key(&expected_ty) {
        return lower_outer_this(low, expected_ty, prov, fuel);
    }
    Err(Unverified::NoLowering(
        "captured constructor argument".into(),
    ))
}

fn lower_new_array<'a>(
    low: &mut MethodLowerer<'a, '_>,
    ty: &JType,
    dims: &'a [Expr],
    init: Option<&'a [Expr]>,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    let arr_ty =
        erase_jtype(symbols, ty).ok_or_else(|| Unverified::NoLowering("new array type".into()))?;

    if let Some(elems) = init {
        let comp_jty = ty.component().cloned().unwrap_or(JType::INT);
        let ek = elem_kind_of_jtype(&comp_jty);
        // Evaluate elements before allocating constant-length array, matching d8's
        // `filled-new-array` evaluation order.
        let mut elem_vals = Vec::with_capacity(elems.len());
        for elem in elems {
            let val = lower_expr_to_type(low, elem, &comp_jty, fuel)?;
            elem_vals.push((val, elem.prov));
        }
        let len_v = low
            .ssa
            .emit_const(
                ConstValue::I32(elems.len() as i32),
                TypeHint::Prim(Prim::Int),
                None,
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        let arr = low
            .ssa
            .emit_val(TypeHint::Exact(arr_ty), Some(arr_ty), prov, fuel, |dst| {
                DraftOp::NewArray {
                    dst,
                    ty: arr_ty,
                    len: len_v,
                }
            })
            .map_err(ssa_to_unverified)?;
        for (idx, (val, eprov)) in elem_vals.into_iter().enumerate() {
            let idx_v = low
                .ssa
                .emit_const(
                    ConstValue::I32(idx as i32),
                    TypeHint::Prim(Prim::Int),
                    None,
                    eprov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            low.ssa
                .emit(
                    DraftOp::ArrayPut {
                        kind: ek,
                        array: arr,
                        index: idx_v,
                        value: val,
                    },
                    eprov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
        }
        return Ok(arr);
    }

    if let [dim0] = dims {
        let len_v = lower_expr_to_type(low, dim0, &JType::INT, fuel)?;
        return low
            .ssa
            .emit_val(TypeHint::Exact(arr_ty), Some(arr_ty), prov, fuel, |dst| {
                DraftOp::NewArray {
                    dst,
                    ty: arr_ty,
                    len: len_v,
                }
            })
            .map_err(ssa_to_unverified);
    }

    // Multi-dimensional array: `java.lang.reflect.Array.newInstance(componentClass, dims)` + cast!
    let mut dim_vals = Vec::with_capacity(dims.len());
    for d in dims {
        dim_vals.push(lower_expr_to_type(low, d, &JType::INT, fuel)?);
    }
    let int_arr = symbols
        .lookup_type("[I")
        .ok_or_else(|| Unverified::NoLowering("[I type".into()))?;
    let dlen = low
        .ssa
        .emit_const(
            ConstValue::I32(dim_vals.len() as i32),
            TypeHint::Prim(Prim::Int),
            None,
            prov,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    let darr = low
        .ssa
        .emit_val(TypeHint::Exact(int_arr), Some(int_arr), prov, fuel, |dst| {
            DraftOp::NewArray {
                dst,
                ty: int_arr,
                len: dlen,
            }
        })
        .map_err(ssa_to_unverified)?;
    // d8 fills the `int[]` dimensions array for `multianewarray` from last dimension down to 0.
    for (idx, dv) in dim_vals.into_iter().enumerate().rev() {
        let iv = low
            .ssa
            .emit_const(
                ConstValue::I32(idx as i32),
                TypeHint::Prim(Prim::Int),
                None,
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        low.ssa
            .emit(
                DraftOp::ArrayPut {
                    kind: ElemKind::Int,
                    array: darr,
                    index: iv,
                    value: dv,
                },
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
    }
    // Strip `dims.len()` array dimensions from `ty` to get the component class literal.
    let mut comp = ty;
    for _ in 0..dims.len() {
        if let JType::Array(inner) = comp {
            comp = inner;
        }
    }
    let cls_lit = lower_class_lit(low, comp, prov, fuel)?;
    let new_inst = jdk_invoke_target(
        low.cx,
        &mut low.ssa,
        "Ljava/lang/reflect/Array;",
        "newInstance",
        "(Ljava/lang/Class;[I)Ljava/lang/Object;",
    )
    .ok_or_else(|| Unverified::NoLowering("Array.newInstance".into()))?;
    let obj_ty = low.cx.program.object_type();
    let raw = low
        .ssa
        .emit_val(TypeHint::Exact(obj_ty), Some(obj_ty), prov, fuel, |dst| {
            DraftOp::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Static,
                target: new_inst,
                args: vec![cls_lit, darr],
            }
        })
        .map_err(ssa_to_unverified)?;
    low.ssa
        .emit_val(TypeHint::Exact(arr_ty), Some(arr_ty), prov, fuel, |dst| {
            DraftOp::CheckCast {
                dst,
                obj: raw,
                ty: arr_ty,
            }
        })
        .map_err(ssa_to_unverified)
}

fn lower_unary<'a>(
    low: &mut MethodLowerer<'a, '_>,
    op: JUnOp,
    e: &'a Expr,
    res_ty: &JType,
    need_val: bool,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    match op {
        JUnOp::Plus => {
            let p = unboxed_prim(low.cx.symbols(), &e.ty).unwrap_or(Prim::Int);
            let target = unary_numeric_promotion(p);
            lower_expr_to_type(low, e, &JType::Prim(target), fuel)
        }
        JUnOp::Neg => {
            // Constant folding of negative literals (`-5`, `-1.0f`, etc.).
            if let ExprKind::Lit(lit) = &e.kind {
                match lit {
                    Literal::Int(v) => {
                        return low
                            .ssa
                            .emit_const(
                                ConstValue::I32(v.wrapping_neg()),
                                TypeHint::Prim(Prim::Int),
                                None,
                                prov,
                                fuel,
                            )
                            .map_err(ssa_to_unverified);
                    }
                    Literal::Long(v) => {
                        return low
                            .ssa
                            .emit_const(
                                ConstValue::I64(v.wrapping_neg()),
                                TypeHint::Wide,
                                None,
                                prov,
                                fuel,
                            )
                            .map_err(ssa_to_unverified);
                    }
                    Literal::Float(bits) => {
                        let neg = (-f32::from_bits(*bits)).to_bits() as i32;
                        return low
                            .ssa
                            .emit_const(
                                ConstValue::I32(neg),
                                TypeHint::Prim(Prim::Float),
                                None,
                                prov,
                                fuel,
                            )
                            .map_err(ssa_to_unverified);
                    }
                    Literal::Double(bits) => {
                        let neg = (-f64::from_bits(*bits)).to_bits() as i64;
                        return low
                            .ssa
                            .emit_const(ConstValue::I64(neg), TypeHint::Wide, None, prov, fuel)
                            .map_err(ssa_to_unverified);
                    }
                    _ => {}
                }
            }
            let p =
                unary_numeric_promotion(unboxed_prim(low.cx.symbols(), &e.ty).unwrap_or(Prim::Int));
            let v = lower_expr_to_type(low, e, &JType::Prim(p), fuel)?;
            let uop = match p {
                Prim::Long => UnOp::NegLong,
                Prim::Float => UnOp::NegFloat,
                Prim::Double => UnOp::NegDouble,
                _ => UnOp::NegInt,
            };
            let hint = match p {
                Prim::Long | Prim::Double => TypeHint::Wide,
                other => TypeHint::Prim(other),
            };
            low.ssa
                .emit_val(hint, None, prov, fuel, |dst| DraftOp::Unary {
                    dst,
                    op: uop,
                    src: v,
                })
                .map_err(ssa_to_unverified)
        }
        JUnOp::BitNot => {
            let p =
                unary_numeric_promotion(unboxed_prim(low.cx.symbols(), &e.ty).unwrap_or(Prim::Int));
            let v = lower_expr_to_type(low, e, &JType::Prim(p), fuel)?;
            let (uop, hint) = if p == Prim::Long {
                (UnOp::NotLong, TypeHint::Wide)
            } else {
                (UnOp::NotInt, TypeHint::Prim(Prim::Int))
            };
            low.ssa
                .emit_val(hint, None, prov, fuel, |dst| DraftOp::Unary {
                    dst,
                    op: uop,
                    src: v,
                })
                .map_err(ssa_to_unverified)
        }
        JUnOp::Not => {
            let is_branch_cond = matches!(
                e.kind,
                ExprKind::Binary {
                    op: JBinOp::CondAnd
                        | JBinOp::CondOr
                        | JBinOp::Eq
                        | JBinOp::Ne
                        | JBinOp::Lt
                        | JBinOp::Le
                        | JBinOp::Gt
                        | JBinOp::Ge,
                    ..
                } | ExprKind::Unary { op: JUnOp::Not, .. }
                    | ExprKind::Lit(Literal::Bool(_))
            );
            if is_branch_cond {
                let true_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
                let false_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
                let join_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
                let tmp = low.ssa.fresh_var(TypeHint::Prim(Prim::Boolean), None);
                lower_cond(low, e, false_b, true_b, fuel)?;

                low.ssa
                    .seal_block(true_b, fuel)
                    .map_err(ssa_to_unverified)?;
                low.ssa.switch_to(true_b);
                let one = low
                    .ssa
                    .emit_const(
                        ConstValue::I32(1),
                        TypeHint::Prim(Prim::Int),
                        None,
                        prov,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
                low.ssa.write_var(tmp, one);
                low.ssa
                    .terminate_goto(join_b, None)
                    .map_err(ssa_to_unverified)?;

                low.ssa
                    .seal_block(false_b, fuel)
                    .map_err(ssa_to_unverified)?;
                low.ssa.switch_to(false_b);
                let zero = low
                    .ssa
                    .emit_const(
                        ConstValue::I32(0),
                        TypeHint::Prim(Prim::Int),
                        None,
                        prov,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
                low.ssa.write_var(tmp, zero);
                low.ssa
                    .terminate_goto(join_b, None)
                    .map_err(ssa_to_unverified)?;

                low.ssa
                    .seal_block(join_b, fuel)
                    .map_err(ssa_to_unverified)?;
                low.ssa.switch_to(join_b);
                return low.ssa.read_var(tmp, fuel).map_err(ssa_to_unverified);
            }
            let v = lower_expr_to_type(low, e, &JType::BOOLEAN, fuel)?;
            let one = low
                .ssa
                .emit_const(
                    ConstValue::I32(1),
                    TypeHint::Prim(Prim::Int),
                    None,
                    prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            low.ssa
                .emit_val(TypeHint::Prim(Prim::Boolean), None, prov, fuel, |dst| {
                    DraftOp::Binary {
                        dst,
                        op: BinOp::Xor,
                        kind: NumKind::Int,
                        lhs: v,
                        rhs: one,
                    }
                })
                .map_err(ssa_to_unverified)
        }
        JUnOp::PreInc | JUnOp::PreDec | JUnOp::PostInc | JUnOp::PostDec => {
            let is_inc = matches!(op, JUnOp::PreInc | JUnOp::PostInc);
            let is_post = op.is_postfix();
            let bin_op = if is_inc { BinOp::Add } else { BinOp::Sub };
            let target_ty = &e.ty;
            let p = unboxed_prim(low.cx.symbols(), target_ty).unwrap_or(Prim::Int);
            let prom = unary_numeric_promotion(p);

            let (lval, old_raw) = eval_and_read_lvalue(low, e, fuel)?;
            let old_unboxed = convert_value(low, old_raw, target_ty, &JType::Prim(p), prov, fuel)?;
            let old_prom = convert_prim(low, old_unboxed, p, prom, prov, fuel)?;
            let one = emit_num_one(low, prom, prov, fuel)?;
            let nk = num_kind_of_prim(prom);
            let hint = match prom {
                Prim::Long | Prim::Double => TypeHint::Wide,
                other => TypeHint::Prim(other),
            };
            let new_prom = low
                .ssa
                .emit_val(hint, None, prov, fuel, |dst| DraftOp::Binary {
                    dst,
                    op: bin_op,
                    kind: nk,
                    lhs: old_prom,
                    rhs: one,
                })
                .map_err(ssa_to_unverified)?;
            let new_narrow = convert_prim(low, new_prom, prom, p, prov, fuel)?;
            let new_stored =
                convert_value(low, new_narrow, &JType::Prim(p), target_ty, prov, fuel)?;
            store_lvalue(low, &lval, new_stored, prov, fuel)?;
            let _ = (res_ty, need_val);
            Ok(if is_post { old_raw } else { new_stored })
        }
    }
}

fn lower_binary<'a>(
    low: &mut MethodLowerer<'a, '_>,
    op: JBinOp,
    l: &'a Expr,
    r: &'a Expr,
    res_ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    // 1. Short-circuit `&&` / `||` or comparisons in value position -> bool via branch + phi!
    if matches!(op, JBinOp::CondAnd | JBinOp::CondOr) || op.is_comparison() {
        let true_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let false_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let join_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let tmp = low.ssa.fresh_var(TypeHint::Prim(Prim::Boolean), None);

        match op {
            JBinOp::CondAnd => {
                let rhs_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
                lower_cond(low, l, rhs_b, false_b, fuel)?;
                low.ssa.seal_block(rhs_b, fuel).map_err(ssa_to_unverified)?;
                low.ssa.switch_to(rhs_b);
                lower_cond(low, r, true_b, false_b, fuel)?;
            }
            JBinOp::CondOr => {
                let rhs_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
                lower_cond(low, l, true_b, rhs_b, fuel)?;
                low.ssa.seal_block(rhs_b, fuel).map_err(ssa_to_unverified)?;
                low.ssa.switch_to(rhs_b);
                lower_cond(low, r, true_b, false_b, fuel)?;
            }
            _ => {
                lower_comparison_branch(low, op, l, r, true_b, false_b, prov, fuel)?;
            }
        }
        low.ssa
            .seal_block(true_b, fuel)
            .map_err(ssa_to_unverified)?;
        low.ssa
            .seal_block(false_b, fuel)
            .map_err(ssa_to_unverified)?;

        low.ssa.switch_to(true_b);
        let one = low
            .ssa
            .emit_const(
                ConstValue::I32(1),
                TypeHint::Prim(Prim::Boolean),
                None,
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        low.ssa.write_var(tmp, one);
        low.ssa
            .terminate_goto(join_b, None)
            .map_err(ssa_to_unverified)?;

        low.ssa.switch_to(false_b);
        let zero = low
            .ssa
            .emit_const(
                ConstValue::I32(0),
                TypeHint::Prim(Prim::Boolean),
                None,
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        low.ssa.write_var(tmp, zero);
        low.ssa
            .terminate_goto(join_b, None)
            .map_err(ssa_to_unverified)?;

        low.ssa
            .seal_block(join_b, fuel)
            .map_err(ssa_to_unverified)?;
        low.ssa.switch_to(join_b);
        return low.ssa.read_var(tmp, fuel).map_err(ssa_to_unverified);
    }

    // 2. String concatenation (`+` when either operand or result is `String`).
    if op == JBinOp::Add && is_string_type(low.cx.symbols(), res_ty) {
        return lower_string_concat(low, l, r, prov, fuel);
    }

    // 3. Bitwise `&`, `|`, `^` on booleans.
    let lp = unboxed_prim(low.cx.symbols(), &l.ty);
    let rp = unboxed_prim(low.cx.symbols(), &r.ty);
    if matches!(op, JBinOp::And | JBinOp::Or | JBinOp::Xor)
        && lp == Some(Prim::Boolean)
        && rp == Some(Prim::Boolean)
    {
        let lv = lower_expr_to_type(low, l, &JType::BOOLEAN, fuel)?;
        let rv = lower_expr_to_type(low, r, &JType::BOOLEAN, fuel)?;
        let bop = jbinop_to_binop(op);
        return low
            .ssa
            .emit_val(TypeHint::Prim(Prim::Boolean), None, prov, fuel, |dst| {
                DraftOp::Binary {
                    dst,
                    op: bop,
                    kind: NumKind::Int,
                    lhs: lv,
                    rhs: rv,
                }
            })
            .map_err(ssa_to_unverified);
    }

    // 4. Shifts: LHS promoted to int/long, RHS always int!
    if op.is_shift() {
        let prom_l = unary_numeric_promotion(lp.unwrap_or(Prim::Int));
        let lv = lower_expr_to_type(low, l, &JType::Prim(prom_l), fuel)?;
        let rv = lower_expr_to_type(low, r, &JType::INT, fuel)?;
        let nk = if prom_l == Prim::Long {
            NumKind::Long
        } else {
            NumKind::Int
        };
        let hint = if prom_l == Prim::Long {
            TypeHint::Wide
        } else {
            TypeHint::Prim(Prim::Int)
        };
        let bop = jbinop_to_binop(op);
        return low
            .ssa
            .emit_val(hint, None, prov, fuel, |dst| DraftOp::Binary {
                dst,
                op: bop,
                kind: nk,
                lhs: lv,
                rhs: rv,
            })
            .map_err(ssa_to_unverified);
    }

    // 5. Numeric arithmetic & bitwise operations with JLS binary numeric promotion.
    let prom = binary_numeric_promotion(lp.unwrap_or(Prim::Int), rp.unwrap_or(Prim::Int));
    let lv = lower_expr_to_type(low, l, &JType::Prim(prom), fuel)?;
    let rv = lower_expr_to_type(low, r, &JType::Prim(prom), fuel)?;
    let nk = num_kind_of_prim(prom);
    let hint = match prom {
        Prim::Long | Prim::Double => TypeHint::Wide,
        other => TypeHint::Prim(other),
    };
    let bop = jbinop_to_binop(op);
    low.ssa
        .emit_val(hint, None, prov, fuel, |dst| DraftOp::Binary {
            dst,
            op: bop,
            kind: nk,
            lhs: lv,
            rhs: rv,
        })
        .map_err(ssa_to_unverified)
}

/// Lowers a left-deep Java `+` string concatenation tree as d8's desugared `StringBuilder` chain
/// (`docs/VERIFY.md` §2.1: operands evaluated left-to-right first, `String.valueOf(Object)` for
/// non-String reference operands before creating `StringBuilder`, then `append(..)…toString()`).
fn lower_string_concat<'a>(
    low: &mut MethodLowerer<'a, '_>,
    l: &'a Expr,
    r: &'a Expr,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let mut parts: Vec<&'a Expr> = Vec::new();
    flatten_string_concat(low.cx.symbols(), l, &mut parts, fuel)?;
    parts.push(r);

    let symbols = low.cx.symbols();
    let str_ty = symbols.lookup_type("Ljava/lang/String;");
    let value_of_obj = jdk_invoke_target(
        low.cx,
        &mut low.ssa,
        "Ljava/lang/String;",
        "valueOf",
        "(Ljava/lang/Object;)Ljava/lang/String;",
    );

    // 1. Evaluate all operands left-to-right BEFORE allocating `StringBuilder`, calling
    //    `String.valueOf(Object)` immediately after each non-String reference operand (matching
    //    javac 17 `makeConcatWithConstants` + d8 desugaring). Drop empty `""` fragments.
    let mut evaluated: Vec<(DraftVal, &'static str, Option<Provenance>)> =
        Vec::with_capacity(parts.len());
    for part in parts {
        if matches!(&part.kind, ExprKind::Lit(Literal::Str(js)) if js.is_empty()) {
            continue;
        }
        match &part.ty {
            JType::Prim(Prim::Boolean) => {
                let pv = lower_expr(low, part, true, fuel)?;
                evaluated.push((pv, "(Z)Ljava/lang/StringBuilder;", part.prov));
            }
            JType::Prim(Prim::Char) => {
                let pv = lower_expr(low, part, true, fuel)?;
                evaluated.push((pv, "(C)Ljava/lang/StringBuilder;", part.prov));
            }
            JType::Prim(Prim::Byte | Prim::Short | Prim::Int) => {
                let pv = lower_expr(low, part, true, fuel)?;
                evaluated.push((pv, "(I)Ljava/lang/StringBuilder;", part.prov));
            }
            JType::Prim(Prim::Long) => {
                let pv = lower_expr(low, part, true, fuel)?;
                evaluated.push((pv, "(J)Ljava/lang/StringBuilder;", part.prov));
            }
            JType::Prim(Prim::Float) => {
                let pv = lower_expr(low, part, true, fuel)?;
                evaluated.push((pv, "(F)Ljava/lang/StringBuilder;", part.prov));
            }
            JType::Prim(Prim::Double) => {
                let pv = lower_expr(low, part, true, fuel)?;
                evaluated.push((pv, "(D)Ljava/lang/StringBuilder;", part.prov));
            }
            t if is_string_type(symbols, t) => {
                let pv = lower_expr(low, part, true, fuel)?;
                evaluated.push((
                    pv,
                    "(Ljava/lang/String;)Ljava/lang/StringBuilder;",
                    part.prov,
                ));
            }
            _ => {
                let mut pv = lower_expr_no_erasure(low, part, fuel)?;
                if let Some(vo) = value_of_obj {
                    pv = low
                        .ssa
                        .emit_val(
                            str_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                            str_ty,
                            part.prov.or(prov),
                            fuel,
                            |dst| DraftOp::Invoke {
                                dst: Some(dst),
                                kind: InvokeKind::Static,
                                target: vo,
                                args: vec![pv],
                            },
                        )
                        .map_err(ssa_to_unverified)?;
                    evaluated.push((
                        pv,
                        "(Ljava/lang/String;)Ljava/lang/StringBuilder;",
                        part.prov,
                    ));
                } else {
                    evaluated.push((
                        pv,
                        "(Ljava/lang/Object;)Ljava/lang/StringBuilder;",
                        part.prov,
                    ));
                }
            }
        }
    }

    let sb_ty = symbols
        .lookup_type("Ljava/lang/StringBuilder;")
        .ok_or_else(|| Unverified::NoLowering("StringBuilder".into()))?;
    let sb_init = jdk_invoke_target(
        low.cx,
        &mut low.ssa,
        "Ljava/lang/StringBuilder;",
        "<init>",
        "()V",
    )
    .ok_or_else(|| Unverified::NoLowering("StringBuilder.<init>".into()))?;
    let to_str = jdk_invoke_target(
        low.cx,
        &mut low.ssa,
        "Ljava/lang/StringBuilder;",
        "toString",
        "()Ljava/lang/String;",
    )
    .ok_or_else(|| Unverified::NoLowering("StringBuilder.toString".into()))?;

    let sb = low
        .ssa
        .emit_val(TypeHint::Exact(sb_ty), Some(sb_ty), prov, fuel, |dst| {
            DraftOp::NewInstance { dst, ty: sb_ty }
        })
        .map_err(ssa_to_unverified)?;
    low.ssa
        .emit(
            DraftOp::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: sb_init,
                args: vec![sb],
            },
            prov,
            fuel,
        )
        .map_err(ssa_to_unverified)?;

    for (pv, append_desc, pprov) in evaluated {
        let app_target = jdk_invoke_target(
            low.cx,
            &mut low.ssa,
            "Ljava/lang/StringBuilder;",
            "append",
            append_desc,
        )
        .ok_or_else(|| Unverified::NoLowering("StringBuilder.append".into()))?;
        low.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind: InvokeKind::Virtual,
                    target: app_target,
                    args: vec![sb, pv],
                },
                pprov.or(prov),
                fuel,
            )
            .map_err(ssa_to_unverified)?;
    }

    low.ssa
        .emit_val(
            str_ty.map_or(TypeHint::Ref, TypeHint::Exact),
            str_ty,
            prov,
            fuel,
            |dst| DraftOp::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Virtual,
                target: to_str,
                args: vec![sb],
            },
        )
        .map_err(ssa_to_unverified)
}

fn flatten_string_concat<'a>(
    symbols: &Symbols,
    mut expr: &'a Expr,
    out: &mut Vec<&'a Expr>,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    let mut right_stack: Vec<&'a Expr> = Vec::new();
    while let ExprKind::Binary {
        op: JBinOp::Add,
        l,
        r,
    } = &expr.kind
    {
        if !is_string_type(symbols, &expr.ty) {
            break;
        }
        fuel.consume(1).map_err(|_| Unverified::Budget)?;
        right_stack.push(r);
        expr = l;
    }
    out.push(expr);
    out.extend(right_stack.into_iter().rev());
    Ok(())
}

enum LValue {
    Local(VarKey),
    StaticField(dexrs_model::FieldId, ElemKind),
    InstanceField(DraftVal, dexrs_model::FieldId, ElemKind),
    ArrayElem(DraftVal, DraftVal, ElemKind),
    Property(Option<DraftVal>, dexrs_ast::PropRef),
    LocalDelegate(VarKey, crate::java::lower::LocalDelegateInfo),
}

fn eval_lvalue<'a>(
    low: &mut MethodLowerer<'a, '_>,
    target: &'a Expr,
    fuel: &mut Fuel,
) -> Result<LValue, Unverified> {
    match &target.kind {
        ExprKind::Local(id) => {
            if let Some(info) = low.local_delegates.get(id).cloned() {
                return Ok(LValue::LocalDelegate(low.var_of(*id), info));
            }
            Ok(LValue::Local(low.var_of(*id)))
        }
        ExprKind::Field { obj: None, field } => Ok(LValue::StaticField(
            *field,
            field_elem_kind(low.cx.symbols(), *field),
        )),
        ExprKind::Field {
            obj: Some(o),
            field,
        } => {
            let ov = lower_expr(low, o, true, fuel)?;
            Ok(LValue::InstanceField(
                ov,
                *field,
                field_elem_kind(low.cx.symbols(), *field),
            ))
        }
        ExprKind::ArrayIndex { arr, idx } => {
            let av = lower_expr(low, arr, true, fuel)?;
            let iv = lower_expr_to_type(low, idx, &JType::INT, fuel)?;
            let comp = arr.ty.component().unwrap_or(&target.ty);
            Ok(LValue::ArrayElem(av, iv, elem_kind_of_jtype(comp)))
        }
        ExprKind::PropertyRead { recv, prop } if low.cx.kotlin.is_some() => {
            let rv = match recv.as_deref() {
                Some(r) => Some(lower_expr(low, r, true, fuel)?),
                None => None,
            };
            Ok(LValue::Property(rv, prop.clone()))
        }
        ExprKind::BackingField if low.cx.kotlin.is_some() => {
            let fid = low.backing_field.ok_or_else(|| {
                Unverified::NoLowering("BackingField outside property accessor".into())
            })?;
            let ek = field_elem_kind(low.cx.symbols(), fid);
            if low.backing_is_static {
                Ok(LValue::StaticField(fid, ek))
            } else {
                let tv = low.this_val.ok_or_else(|| {
                    Unverified::NoLowering("instance BackingField without this".into())
                })?;
                Ok(LValue::InstanceField(tv, fid, ek))
            }
        }
        _ => Err(Unverified::NoLowering("assignment target".into())),
    }
}

fn read_lvalue(
    low: &mut MethodLowerer<'_, '_>,
    lv: &LValue,
    ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    let tid = erase_jtype(symbols, ty);
    let hint = type_hint_of_jtype(symbols, ty);
    match lv {
        LValue::Local(vk) => low.ssa.read_var(*vk, fuel).map_err(ssa_to_unverified),
        LValue::StaticField(f, ek) => low
            .ssa
            .emit_val(hint, tid, prov, fuel, |dst| DraftOp::StaticGet {
                dst,
                kind: *ek,
                field: FieldTarget::Field(*f),
            })
            .map_err(ssa_to_unverified),
        LValue::InstanceField(o, f, ek) => low
            .ssa
            .emit_val(hint, tid, prov, fuel, |dst| DraftOp::InstanceGet {
                dst,
                kind: *ek,
                obj: *o,
                field: *f,
            })
            .map_err(ssa_to_unverified),
        LValue::ArrayElem(a, i, ek) => low
            .ssa
            .emit_val(hint, tid, prov, fuel, |dst| DraftOp::ArrayGet {
                dst,
                kind: *ek,
                array: *a,
                index: *i,
            })
            .map_err(ssa_to_unverified),
        LValue::Property(recv, prop) => {
            let kp = low
                .cx
                .kotlin
                .ok_or_else(|| Unverified::NoLowering("property read without kotlin ctx".into()))?;
            crate::kotlin::expr::read_property(low, kp, *recv, prop, ty, prov, fuel)
        }
        LValue::LocalDelegate(vk, info) => {
            let del_v = low.ssa.read_var(*vk, fuel).map_err(ssa_to_unverified)?;
            if let Some(getter) = info.getter {
                low.ssa
                    .emit_val(hint, tid, prov, fuel, |dst| DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Static,
                        target: InvokeTarget::Method(getter),
                        args: vec![del_v],
                    })
                    .map_err(ssa_to_unverified)
            } else {
                Ok(del_v)
            }
        }
    }
}

fn eval_and_read_lvalue<'a>(
    low: &mut MethodLowerer<'a, '_>,
    target: &'a Expr,
    fuel: &mut Fuel,
) -> Result<(LValue, DraftVal), Unverified> {
    let lv = eval_lvalue(low, target, fuel)?;
    let val = read_lvalue(low, &lv, &target.ty, target.prov, fuel)?;
    Ok((lv, val))
}

fn store_lvalue(
    low: &mut MethodLowerer<'_, '_>,
    lv: &LValue,
    val: DraftVal,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    match lv {
        LValue::Local(vk) => {
            low.ssa.write_var(*vk, val);
            Ok(())
        }
        LValue::StaticField(f, ek) => low
            .ssa
            .emit(
                DraftOp::StaticPut {
                    kind: *ek,
                    field: *f,
                    value: val,
                },
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified),
        LValue::InstanceField(o, f, ek) => low
            .ssa
            .emit(
                DraftOp::InstancePut {
                    kind: *ek,
                    obj: *o,
                    field: *f,
                    value: val,
                },
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified),
        LValue::ArrayElem(a, i, ek) => low
            .ssa
            .emit(
                DraftOp::ArrayPut {
                    kind: *ek,
                    array: *a,
                    index: *i,
                    value: val,
                },
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified),
        LValue::Property(recv, prop) => {
            crate::kotlin::expr::write_property(low, *recv, prop, val, prov, fuel)
        }
        LValue::LocalDelegate(vk, info) => {
            let del_v = low.ssa.read_var(*vk, fuel).map_err(ssa_to_unverified)?;
            if let Some(setter) = info.setter {
                low.ssa
                    .emit(
                        DraftOp::Invoke {
                            dst: None,
                            kind: InvokeKind::Static,
                            target: InvokeTarget::Method(setter),
                            args: vec![del_v, val],
                        },
                        prov,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)
            } else {
                low.ssa.write_var(*vk, val);
                Ok(())
            }
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "assignment lowering carries target, compound op, value, result type, flags, provenance, and fuel"
)]
fn lower_assign<'a>(
    low: &mut MethodLowerer<'a, '_>,
    target: &'a Expr,
    op: Option<JBinOp>,
    value: &'a Expr,
    _res_ty: &JType,
    _need_val: bool,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let lv = eval_lvalue(low, target, fuel)?;
    let Some(cop) = op else {
        let rhs_nn = low
            .cx
            .kotlin
            .is_some_and(|kp| crate::kotlin::expr::expr_is_kotlin_non_null(low, kp, value));
        if let ExprKind::Local(id) = target.kind {
            if !rhs_nn {
                low.non_null_locals.remove(&id);
            }
        }
        let mut rhs = lower_expr_to_type(low, value, &target.ty, fuel)?;
        // Kotlin value class `kotlin.Result` stored into an `Object`-typed field (e.g.
        // `Ref$ObjectRef.element` inside `Continuation.resumeWith(Object)`): box via `Result.box-impl`.
        if low.cx.kotlin.is_some()
            && matches!(
                lv,
                LValue::InstanceField(_, _, _) | LValue::StaticField(_, _)
            )
        {
            let symbols = low.cx.symbols();
            if let Some(res_ty) = symbols.lookup_type("Lkotlin/Result;") {
                let obj_ty = low.cx.program.object_type();
                if erase_jtype(symbols, &value.ty) == Some(res_ty)
                    && erase_jtype(symbols, &target.ty) == Some(obj_ty)
                    && low.ssa.val_type(rhs) != Some(res_ty)
                {
                    if let Some(pr) =
                        symbols.lookup_proto_desc("(Ljava/lang/Object;)Lkotlin/Result;")
                    {
                        if let Some(box_m) = symbols.lookup_method(res_ty, "box-impl", pr) {
                            rhs = low
                                .ssa
                                .emit_val(
                                    TypeHint::Exact(res_ty),
                                    Some(res_ty),
                                    prov,
                                    fuel,
                                    |dst| DraftOp::Invoke {
                                        dst: Some(dst),
                                        kind: InvokeKind::Static,
                                        target: InvokeTarget::Method(box_m),
                                        args: vec![rhs],
                                    },
                                )
                                .map_err(ssa_to_unverified)?;
                        }
                    }
                }
            }
        }
        store_lvalue(low, &lv, rhs, prov, fuel)?;
        return Ok(rhs);
    };

    // Compound assignment `target op= value` (JLS §15.26.2).
    let old_val = read_lvalue(low, &lv, &target.ty, prov, fuel)?;
    if cop == JBinOp::Add && is_string_type(low.cx.symbols(), &target.ty) {
        // String `+=` -> `new StringBuilder().append(old_val).append(rhs).toString()`.
        let rhs = lower_expr(low, value, true, fuel)?;
        let sb_ty = low
            .cx
            .symbols()
            .lookup_type("Ljava/lang/StringBuilder;")
            .ok_or_else(|| Unverified::NoLowering("StringBuilder".into()))?;
        let sb_init = jdk_invoke_target(
            low.cx,
            &mut low.ssa,
            "Ljava/lang/StringBuilder;",
            "<init>",
            "()V",
        )
        .ok_or_else(|| Unverified::NoLowering("StringBuilder.<init>".into()))?;
        let app_str = jdk_invoke_target(
            low.cx,
            &mut low.ssa,
            "Ljava/lang/StringBuilder;",
            "append",
            "(Ljava/lang/String;)Ljava/lang/StringBuilder;",
        )
        .ok_or_else(|| Unverified::NoLowering("StringBuilder.append".into()))?;
        let to_str = jdk_invoke_target(
            low.cx,
            &mut low.ssa,
            "Ljava/lang/StringBuilder;",
            "toString",
            "()Ljava/lang/String;",
        )
        .ok_or_else(|| Unverified::NoLowering("StringBuilder.toString".into()))?;
        let sb = low
            .ssa
            .emit_val(TypeHint::Exact(sb_ty), Some(sb_ty), prov, fuel, |dst| {
                DraftOp::NewInstance { dst, ty: sb_ty }
            })
            .map_err(ssa_to_unverified)?;
        low.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: sb_init,
                    args: vec![sb],
                },
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        low.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind: InvokeKind::Virtual,
                    target: app_str,
                    args: vec![sb, old_val],
                },
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        let rhs_desc = match &value.ty {
            JType::Prim(Prim::Boolean) => "(Z)Ljava/lang/StringBuilder;",
            JType::Prim(Prim::Char) => "(C)Ljava/lang/StringBuilder;",
            JType::Prim(Prim::Byte | Prim::Short | Prim::Int) => "(I)Ljava/lang/StringBuilder;",
            JType::Prim(Prim::Long) => "(J)Ljava/lang/StringBuilder;",
            JType::Prim(Prim::Float) => "(F)Ljava/lang/StringBuilder;",
            JType::Prim(Prim::Double) => "(D)Ljava/lang/StringBuilder;",
            t if is_string_type(low.cx.symbols(), t) => {
                "(Ljava/lang/String;)Ljava/lang/StringBuilder;"
            }
            _ => "(Ljava/lang/Object;)Ljava/lang/StringBuilder;",
        };
        let app_rhs = jdk_invoke_target(
            low.cx,
            &mut low.ssa,
            "Ljava/lang/StringBuilder;",
            "append",
            rhs_desc,
        )
        .ok_or_else(|| Unverified::NoLowering("StringBuilder.append".into()))?;
        low.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind: InvokeKind::Virtual,
                    target: app_rhs,
                    args: vec![sb, rhs],
                },
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        let str_ty = low.cx.symbols().lookup_type("Ljava/lang/String;");
        let combined = low
            .ssa
            .emit_val(
                str_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                str_ty,
                prov,
                fuel,
                |dst| DraftOp::Invoke {
                    dst: Some(dst),
                    kind: InvokeKind::Virtual,
                    target: to_str,
                    args: vec![sb],
                },
            )
            .map_err(ssa_to_unverified)?;
        store_lvalue(low, &lv, combined, prov, fuel)?;
        return Ok(combined);
    }

    let lp = unboxed_prim(low.cx.symbols(), &target.ty).unwrap_or(Prim::Int);
    let rp = unboxed_prim(low.cx.symbols(), &value.ty).unwrap_or(Prim::Int);
    let old_p = convert_value(low, old_val, &target.ty, &JType::Prim(lp), prov, fuel)?;
    let (res_p, computed) = if lp == Prim::Boolean && rp == Prim::Boolean {
        let rv = lower_expr_to_type(low, value, &JType::BOOLEAN, fuel)?;
        let c = low
            .ssa
            .emit_val(TypeHint::Prim(Prim::Boolean), None, prov, fuel, |dst| {
                DraftOp::Binary {
                    dst,
                    op: jbinop_to_binop(cop),
                    kind: NumKind::Int,
                    lhs: old_p,
                    rhs: rv,
                }
            })
            .map_err(ssa_to_unverified)?;
        (Prim::Boolean, c)
    } else if cop.is_shift() {
        let prom_l = unary_numeric_promotion(lp);
        let lhs = convert_prim(low, old_p, lp, prom_l, prov, fuel)?;
        let rhs = lower_expr_to_type(low, value, &JType::INT, fuel)?;
        let nk = num_kind_of_prim(prom_l);
        let hint = if prom_l == Prim::Long {
            TypeHint::Wide
        } else {
            TypeHint::Prim(Prim::Int)
        };
        let c = low
            .ssa
            .emit_val(hint, None, prov, fuel, |dst| DraftOp::Binary {
                dst,
                op: jbinop_to_binop(cop),
                kind: nk,
                lhs,
                rhs,
            })
            .map_err(ssa_to_unverified)?;
        (prom_l, c)
    } else {
        let prom = binary_numeric_promotion(lp, rp);
        let lhs = convert_prim(low, old_p, lp, prom, prov, fuel)?;
        let rhs = lower_expr_to_type(low, value, &JType::Prim(prom), fuel)?;
        let nk = num_kind_of_prim(prom);
        let hint = match prom {
            Prim::Long | Prim::Double => TypeHint::Wide,
            other => TypeHint::Prim(other),
        };
        let c = low
            .ssa
            .emit_val(hint, None, prov, fuel, |dst| DraftOp::Binary {
                dst,
                op: jbinop_to_binop(cop),
                kind: nk,
                lhs,
                rhs,
            })
            .map_err(ssa_to_unverified)?;
        (prom, c)
    };
    let narrowed = convert_prim(low, computed, res_p, lp, prov, fuel)?;
    let stored = convert_value(low, narrowed, &JType::Prim(lp), &target.ty, prov, fuel)?;
    store_lvalue(low, &lv, stored, prov, fuel)?;
    Ok(stored)
}

fn lower_ternary<'a>(
    low: &mut MethodLowerer<'a, '_>,
    cond: &'a Expr,
    then_e: &'a Expr,
    else_e: &'a Expr,
    res_ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    // Type-inference repair `(b ? 1 : 0)` on a direct `boolean` (or boxed `Boolean`) value:
    // when `cond` is a simple boolean value (not a comparison / short-circuit), its Dalvik
    // representation is already `0` or `1`, so `(b ? 1 : 0)` is identically `b`!
    let is_direct_bool = unboxed_prim(low.cx.symbols(), &cond.ty) == Some(Prim::Boolean)
        && !matches!(
            cond.kind,
            ExprKind::Binary {
                op: JBinOp::CondAnd
                    | JBinOp::CondOr
                    | JBinOp::Eq
                    | JBinOp::Ne
                    | JBinOp::Lt
                    | JBinOp::Le
                    | JBinOp::Gt
                    | JBinOp::Ge,
                ..
            } | ExprKind::Unary { op: JUnOp::Not, .. }
                | ExprKind::Lit(_)
        );
    if is_direct_bool
        && matches!(then_e.kind, ExprKind::Lit(Literal::Int(1)))
        && matches!(else_e.kind, ExprKind::Lit(Literal::Int(0)))
    {
        let bv = lower_expr_to_type(low, cond, &JType::BOOLEAN, fuel)?;
        return convert_value(low, bv, &JType::INT, res_ty, prov, fuel);
    }

    let then_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let else_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let join_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let tid = erase_jtype(low.cx.symbols(), res_ty);
    let hint = type_hint_of_jtype(low.cx.symbols(), res_ty);
    let tmp = low.ssa.fresh_var(hint, tid);

    lower_cond(low, cond, then_b, else_b, fuel)?;
    low.ssa
        .seal_block(then_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa
        .seal_block(else_b, fuel)
        .map_err(ssa_to_unverified)?;

    low.ssa.switch_to(then_b);
    let tv = lower_expr_to_type(low, then_e, res_ty, fuel)?;
    if low.ssa.current_block().is_some() {
        low.ssa.write_var(tmp, tv);
        low.ssa
            .terminate_goto(join_b, None)
            .map_err(ssa_to_unverified)?;
    }

    low.ssa.switch_to(else_b);
    let ev = lower_expr_to_type(low, else_e, res_ty, fuel)?;
    if low.ssa.current_block().is_some() {
        low.ssa.write_var(tmp, ev);
        low.ssa
            .terminate_goto(join_b, None)
            .map_err(ssa_to_unverified)?;
    }

    low.ssa
        .seal_block(join_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(join_b);
    low.ssa.read_var(tmp, fuel).map_err(ssa_to_unverified)
}

fn lower_cast<'a>(
    low: &mut MethodLowerer<'a, '_>,
    target_ty: &JType,
    inner: &'a Expr,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let val = if target_ty.is_reference() && inner.ty.is_reference() {
        lower_expr_no_erasure(low, inner, fuel)?
    } else {
        lower_expr(low, inner, true, fuel)?
    };
    // `(int) obj` of a lambda's parameter: the implementation method it is lowered into takes
    // the `int`, which the lambda class or the metafactory unboxed before the call.
    if let (JType::Prim(p), true) = (target_ty, inner.ty.is_reference()) {
        let have = low.ssa.val_type(val);
        if have.is_some_and(|t| low.cx.symbols().prim(t) == Some(*p)) {
            return Ok(val);
        }
    }
    match (&inner.ty, target_ty) {
        (JType::Prim(_), _) | (_, JType::Prim(_)) => {
            convert_value(low, val, &inner.ty, target_ty, prov, fuel)
        }
        _ => {
            if let JType::Intersection(parts) = target_ty {
                // Intersection cast `(Primary & Marker1 & ..)`: javac emits CheckCast for
                // marker interfaces then the primary interface.
                let mut cur = val;
                for part in parts.iter().skip(1).chain(parts.first()) {
                    if let Some(tid) = erase_jtype_in_scope(low, part) {
                        cur = low
                            .ssa
                            .emit_val(TypeHint::Exact(tid), Some(tid), prov, fuel, |dst| {
                                DraftOp::CheckCast {
                                    dst,
                                    obj: cur,
                                    ty: tid,
                                }
                            })
                            .map_err(ssa_to_unverified)?;
                    }
                }
                return Ok(cur);
            }
            let Some(tid) = erase_jtype_in_scope(low, target_ty) else {
                return Ok(val);
            };
            // Always emit `CheckCast`; §3.7 removes widening/null casts identically on both sides!
            low.ssa
                .emit_val(TypeHint::Exact(tid), Some(tid), prov, fuel, |dst| {
                    DraftOp::CheckCast {
                        dst,
                        obj: val,
                        ty: tid,
                    }
                })
                .map_err(ssa_to_unverified)
        }
    }
}

fn lower_class_lit(
    low: &mut MethodLowerer<'_, '_>,
    ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    if let JType::Prim(p) = ty {
        // Primitive `.class` is `Box.TYPE` (or `Void.TYPE`) (`class_lit.rs`).
        let bdesc = if *p == Prim::Void {
            "Ljava/lang/Void;"
        } else {
            box_desc(*p)
        };
        let bty = symbols
            .lookup_type(bdesc)
            .ok_or_else(|| Unverified::NoLowering(format!("{bdesc}.TYPE").into()))?;
        let cls_ty = symbols.lookup_type("Ljava/lang/Class;");
        let target = if let Some(ct) = cls_ty {
            if let Some(fid) = symbols.lookup_field(bty, "TYPE", ct) {
                FieldTarget::Field(fid)
            } else {
                let ef = low.ssa.add_extern_field(ExternField {
                    class: bty,
                    name: "TYPE".into(),
                    descriptor: "Ljava/lang/Class;".into(),
                });
                FieldTarget::Extern(ef)
            }
        } else {
            let ef = low.ssa.add_extern_field(ExternField {
                class: bty,
                name: "TYPE".into(),
                descriptor: "Ljava/lang/Class;".into(),
            });
            FieldTarget::Extern(ef)
        };
        return low
            .ssa
            .emit_val(
                cls_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                cls_ty,
                prov,
                fuel,
                |dst| DraftOp::StaticGet {
                    dst,
                    kind: ElemKind::Object,
                    field: target,
                },
            )
            .map_err(ssa_to_unverified);
    }
    let tid = erase_jtype(symbols, ty)
        .ok_or_else(|| Unverified::NoLowering("class literal type".into()))?;
    let cls_ty = symbols.lookup_type("Ljava/lang/Class;");
    low.ssa
        .emit_const(
            ConstValue::Class(tid),
            cls_ty.map_or(TypeHint::Ref, TypeHint::Exact),
            cls_ty,
            prov,
            fuel,
        )
        .map_err(ssa_to_unverified)
}

fn lower_lambda_expr<'a>(
    low: &mut MethodLowerer<'a, '_>,
    params: &'a [LocalId],
    body: &'a LambdaBody,
    origin: &'a LambdaOrigin,
    res_ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    // Collect outer locals referenced inside the lambda body (in deterministic order, excluding
    // `params` and locals declared inside the lambda body).
    let captured = collect_lambda_captures(params, body, low.locals, fuel)?;

    match origin {
        LambdaOrigin::InvokeCustom(site) => {
            let cs_params: Vec<TypeId> = low
                .cx
                .program
                .call_site(*site)
                .ok()
                .and_then(|cs| symbols.get_proto(cs.proto))
                .map(|pr| pr.params.to_vec())
                .unwrap_or_default();
            let captured = align_captures_to_params(low, &captured, &cs_params);
            let mut args = Vec::new();
            // Queue the implementation method if the call site's bootstrap handle names a program method.
            if let Ok(cs) = low.cx.program.call_site(*site) {
                if let Some(dexrs_model::ProgramValue::MethodHandle(mh_id)) = cs.args.get(1) {
                    if let Ok(mh) = low.cx.program.method_handle(*mh_id) {
                        if let dexrs_model::HandleTarget::Method(impl_m) = mh.target {
                            if low.cx.program.method_def(impl_m).is_some() {
                                low.lambda_tasks.push(PendingLambda {
                                    impl_method: impl_m,
                                    enclosing_class: low.class,
                                    enclosing_locals: low.locals,
                                    params,
                                    body,
                                    captured_locals: captured.clone(),
                                });
                            }
                        }
                    }
                }
            }
            for &cap in &captured {
                args.push(
                    low.ssa
                        .read_var(low.var_of(cap), fuel)
                        .map_err(ssa_to_unverified)?,
                );
            }
            let tid = erase_jtype(symbols, res_ty);
            let hint = type_hint_of_jtype(symbols, res_ty);
            low.ssa
                .emit_val(hint, tid, prov, fuel, |dst| DraftOp::Invoke {
                    dst: Some(dst),
                    kind: InvokeKind::Custom,
                    target: InvokeTarget::CallSite(*site),
                    args,
                })
                .map_err(ssa_to_unverified)
        }
        LambdaOrigin::D8Class { class, forwarder } => {
            let cls_ast = low.cx.class_by_id.get(class).copied();
            let cls_ty = cls_ast
                .map(|c| c.ty)
                .or_else(|| low.cx.program.get_class_by_id(*class).map(|c| c.ty))
                .ok_or_else(|| Unverified::NoLowering("d8 lambda class".into()))?;
            let obj = low
                .ssa
                .emit_val(TypeHint::Exact(cls_ty), Some(cls_ty), prov, fuel, |dst| {
                    DraftOp::NewInstance { dst, ty: cls_ty }
                })
                .map_err(ssa_to_unverified)?;
            let ctor_id = cls_ast
                .and_then(|c| {
                    c.methods()
                        .find(|m| m.kind == dexrs_ast::MethodKind::Constructor)
                        .map(|m| m.id)
                })
                .or_else(|| {
                    low.cx.program.get_class_by_id(*class).and_then(|cd| {
                        cd.methods
                            .iter()
                            .find(|m| {
                                symbols
                                    .get_method(m.id)
                                    .and_then(|ms| symbols.get_string(ms.name))
                                    == Some("<init>")
                            })
                            .map(|m| m.id)
                    })
                });
            let mut call_args = vec![obj];
            let ctor_params: Vec<TypeId> = ctor_id
                .and_then(|mid| symbols.get_method(mid))
                .and_then(|ms| symbols.get_proto(ms.proto))
                .map(|pr| pr.params.to_vec())
                .unwrap_or_default();
            // If the lambda class constructor captures `this` (or an enclosing `Outer.this`),
            // prepend it before the captured local arguments!
            let mut cap_param_offset = 0usize;
            if ctor_params.len() == captured.len() + 1 {
                if let Some(&first_ty) = ctor_params.first() {
                    if let Ok(ov) = lower_outer_this(low, first_ty, prov, fuel) {
                        call_args.push(ov);
                        cap_param_offset = 1;
                    }
                }
            }
            let expected_cap_params = ctor_params
                .get(cap_param_offset..cap_param_offset.saturating_add(captured.len()))
                .unwrap_or(&[]);
            let captured = align_captures_to_params(low, &captured, expected_cap_params);
            for &cap in &captured {
                call_args.push(
                    low.ssa
                        .read_var(low.var_of(cap), fuel)
                        .map_err(ssa_to_unverified)?,
                );
            }
            let target_ctor = ctor_id.or_else(|| {
                let super_ty = low
                    .cx
                    .program
                    .superclass(cls_ty)
                    .unwrap_or_else(|| low.cx.program.object_type());
                lookup_ctor(symbols, super_ty, &[])
            });
            // If `target_ctor` is an R8 lambda group constructor taking an extra integral
            // `$r8$classId` parameter, pass the matching class-id constant (or 0 for a single-case
            // group)!
            if let Some(cid) = target_ctor {
                let c_params: Vec<TypeId> = symbols
                    .get_method(cid)
                    .and_then(|ms| symbols.get_proto(ms.proto))
                    .map(|pr| pr.params.to_vec())
                    .unwrap_or_default();
                if call_args.len() - 1 + 1 == c_params.len() {
                    if let Some(&extra_ty) = c_params.last() {
                        if matches!(
                            symbols.prim(extra_ty),
                            Some(Prim::Int | Prim::Byte | Prim::Short | Prim::Char)
                        ) {
                            let kv = low
                                .ssa
                                .emit_const(
                                    ConstValue::I32(0),
                                    TypeHint::Prim(Prim::Int),
                                    None,
                                    prov,
                                    fuel,
                                )
                                .map_err(ssa_to_unverified)?;
                            call_args.push(kv);
                        }
                    }
                }
                low.ssa
                    .emit(
                        DraftOp::Invoke {
                            dst: None,
                            kind: InvokeKind::Direct,
                            target: InvokeTarget::Method(cid),
                            args: call_args,
                        },
                        prov,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
            }
            let impl_target = (*forwarder).or_else(|| {
                // When `forwarder` is `None`, find the synthetic class's SAM method (ignoring
                // synthetic/bridge methods so a lambda class with SAM + bridge still queues its
                // SAM implementation!). If that SAM method itself is a 1-call forwarder to a
                // hidden synthetic `lambda$` method in the unit, verify that target implementation
                // method; otherwise verify the SAM method directly (d8/R8 inlined body).
                let cd = low.cx.program.get_class_by_id(*class)?;
                let mut non_bridge = cd.methods.iter().filter(|md| {
                    !md.access.is_constructor()
                        && !md.access.is_static()
                        && !md.access.is_bridge()
                        && !md.access.is_synthetic()
                        && md.code.is_some()
                });
                let sam = if let (Some(only), None) = (non_bridge.next(), non_bridge.next()) {
                    only
                } else {
                    let mut all = cd.methods.iter().filter(|md| {
                        !md.access.is_constructor()
                            && !md.access.is_static()
                            && !md.access.is_bridge()
                            && md.code.is_some()
                    });
                    let first = all.next()?;
                    if all.next().is_some() {
                        return None;
                    }
                    first
                };
                let mut cur = sam.id;
                for _ in 0..4 {
                    let Some(cur_ir) = (low.cx.reference)(cur) else {
                        break;
                    };
                    let Some(fwd_m) = single_forwarded_target(&cur_ir, symbols) else {
                        break;
                    };
                    if low.cx.program.method_def(fwd_m).is_none() || fwd_m == cur {
                        break;
                    }
                    cur = fwd_m;
                }
                Some(cur)
            });
            if let Some(impl_m) = impl_target {
                low.lambda_tasks.push(PendingLambda {
                    impl_method: impl_m,
                    enclosing_class: low.class,
                    enclosing_locals: low.locals,
                    params,
                    body,
                    captured_locals: captured,
                });
            }
            Ok(obj)
        }
        LambdaOrigin::Impl(impl_m) => {
            low.lambda_tasks.push(PendingLambda {
                impl_method: *impl_m,
                enclosing_class: low.class,
                enclosing_locals: low.locals,
                params,
                body,
                captured_locals: captured,
            });
            Err(Unverified::NoLowering("lambda impl creation site".into()))
        }
        LambdaOrigin::KotlinClass(_)
        | LambdaOrigin::SuspendClass(_)
        | LambdaOrigin::R8Group { .. } => {
            Err(Unverified::NoLowering("kotlin lambda origin".into()))
        }
    }
}

/// If `ir` is a single-block forwarder whose only non-field-read/cast instruction is one `Invoke`
fn is_box_or_unbox_target(symbols: &dexrs_model::Symbols, target: InvokeTarget) -> bool {
    let InvokeTarget::Method(mid) = target else {
        return false;
    };
    symbols.get_method(mid).is_some_and(|ms| {
        let cls = symbols.type_desc(ms.class);
        let name = symbols.get_string(ms.name).unwrap_or("");
        match cls {
            "Ljava/lang/Boolean;" => matches!(name, "valueOf" | "booleanValue"),
            "Ljava/lang/Byte;" => matches!(name, "valueOf" | "byteValue"),
            "Ljava/lang/Short;" => matches!(name, "valueOf" | "shortValue"),
            "Ljava/lang/Character;" => matches!(name, "valueOf" | "charValue"),
            "Ljava/lang/Integer;" => matches!(name, "valueOf" | "intValue"),
            "Ljava/lang/Long;" => matches!(name, "valueOf" | "longValue"),
            "Ljava/lang/Float;" => matches!(name, "valueOf" | "floatValue"),
            "Ljava/lang/Double;" => matches!(name, "valueOf" | "doubleValue"),
            "Ljava/lang/Number;" => matches!(
                name,
                "byteValue"
                    | "shortValue"
                    | "intValue"
                    | "longValue"
                    | "floatValue"
                    | "doubleValue"
            ),
            _ => false,
        }
    })
}

fn is_kotlin_unit_instance_field(
    symbols: &dexrs_model::Symbols,
    field: dexrs_ir::FieldTarget,
) -> bool {
    let dexrs_ir::FieldTarget::Field(fid) = field else {
        return false;
    };
    symbols.get_field(fid).is_some_and(|fs| {
        symbols.type_desc(fs.class) == "Lkotlin/Unit;"
            && symbols.get_string(fs.name) == Some("INSTANCE")
    })
}

/// If `ir` is a single-block forwarder whose only non-field-read/cast/box-unbox instruction is one
/// `Invoke` of a `MethodId`, returns that callee `MethodId` (e.g. a d8 lambda class SAM method
/// forwarding to `Outer.lambda$foo$0` or `Outer.$r8$lambda$...`).
fn single_forwarded_target(
    ir: &dexrs_ir::MethodIr,
    symbols: &dexrs_model::Symbols,
) -> Option<MethodId> {
    if ir.blocks.len() != 1 {
        return None;
    }
    let blk = ir.blocks.first()?;
    if !blk.catches.is_empty() || !matches!(blk.term, dexrs_ir::Terminator::Return(_)) {
        return None;
    }
    let mut callee: Option<MethodId> = None;
    for &iid in &blk.insts {
        let Some(inst) = ir.inst(iid) else {
            continue;
        };
        match inst.op {
            dexrs_ir::Op::InstanceGet { .. }
            | dexrs_ir::Op::CheckCast { .. }
            | dexrs_ir::Op::Const { .. } => {}
            dexrs_ir::Op::StaticGet { field, .. }
                if is_kotlin_unit_instance_field(symbols, field) => {}
            dexrs_ir::Op::Invoke { target, .. } if is_box_or_unbox_target(symbols, target) => {}
            dexrs_ir::Op::Invoke {
                target: InvokeTarget::Method(m),
                ..
            } => {
                if callee.is_some() {
                    return None;
                }
                callee = Some(m);
            }
            _ => return None,
        }
    }
    callee
}

/// Returns `true` iff `ir` is a pure lambda forwarder (1-call forwarder to a target method,
/// `NewArray` array-constructor method-ref forwarder, or R8 lambda-group dispatcher whose arms
/// are forwarders) and thus absorbed under `docs/VERIFY.md` §5.2 rather than an unlowered lambda
/// body.
pub(crate) fn is_absorbed_lambda_forwarder(
    ir: &dexrs_ir::MethodIr,
    cx: &super::JavaUnitCx<'_>,
) -> bool {
    let symbols = cx.symbols();
    if single_forwarded_target(ir, symbols).is_some() {
        return true;
    }
    let is_forwarder_block = |b: dexrs_ir::BlockId| -> bool {
        let Some(blk) = ir.block(b) else {
            return false;
        };
        if !blk.catches.is_empty() || !matches!(blk.term, dexrs_ir::Terminator::Return(_)) {
            return false;
        }
        let mut main_ops = 0u32;
        for &iid in &blk.insts {
            let Some(inst) = ir.inst(iid) else {
                continue;
            };
            match inst.op {
                dexrs_ir::Op::InstanceGet { .. }
                | dexrs_ir::Op::CheckCast { .. }
                | dexrs_ir::Op::Const { .. } => {}
                dexrs_ir::Op::StaticGet { field, .. }
                    if is_kotlin_unit_instance_field(symbols, field) => {}
                dexrs_ir::Op::Invoke { target, .. } if is_box_or_unbox_target(symbols, target) => {}
                dexrs_ir::Op::Invoke { .. } | dexrs_ir::Op::NewArray { .. } => {
                    main_ops += 1;
                    if main_ops > 1 {
                        return false;
                    }
                }
                _ => return false,
            }
        }
        main_ops == 1
    };
    if ir.blocks.len() == 1 {
        return is_forwarder_block(ir.entry);
    }
    // R8 lambda group dispatcher: entry reads `$r8$classId` field and switches/branches to
    // forwarder blocks.
    let Some(entry_blk) = ir.block(ir.entry) else {
        return false;
    };
    let dispatches_on_field = entry_blk.insts.iter().any(|&iid| {
        ir.inst(iid)
            .is_some_and(|inst| matches!(inst.op, dexrs_ir::Op::InstanceGet { .. }))
    });
    if !dispatches_on_field {
        return false;
    }
    match entry_blk.term {
        dexrs_ir::Terminator::Switch { table, default, .. } => {
            ir.switch_table(table).is_some_and(|st| {
                !st.cases.is_empty()
                    && st.cases.iter().all(|sc| is_forwarder_block(sc.target))
                    && is_forwarder_block(default)
            })
        }
        dexrs_ir::Terminator::If { then_, else_, .. } => {
            is_forwarder_block(then_) && is_forwarder_block(else_)
        }
        _ => false,
    }
}

/// Match outcome from [`find_lambda_group_case`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LambdaGroupMatch {
    /// Plain single-case d8/R8 lambda class (no `$r8$classId` dispatch).
    Single,
    /// R8 lambda group dispatching on `$r8$classId == k`.
    GroupCase(i32),
}

fn ensure_lambda_classes_cache(
    cx: &super::JavaUnitCx<'_>,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    if cx.lambda_classes_cache.borrow().is_some() {
        return Ok(());
    }
    let symbols = cx.symbols();
    let mut entries = Vec::new();
    for cls in &cx.unit.classes {
        fuel.consume(1).map_err(|_| Unverified::Budget)?;
        let is_lambda_cls = cls
            .hidden
            .as_ref()
            .is_some_and(|h| matches!(h.why, dexrs_ast::HideKind::Lambda));
        if !is_lambda_cls {
            continue;
        }
        let interfaces = cx
            .program
            .get_class_by_id(cls.id)
            .map(|cd| cd.interfaces.to_vec())
            .unwrap_or_default();
        let ctor_id = cls
            .methods()
            .find(|m| m.kind == dexrs_ast::MethodKind::Constructor)
            .map(|m| m.id)
            .or_else(|| {
                let super_ty = cx
                    .program
                    .superclass(cls.ty)
                    .unwrap_or_else(|| cx.program.object_type());
                lookup_ctor(symbols, super_ty, &[])
            });
        let Some(ctor_id) = ctor_id else { continue };
        let ctor_params = symbols
            .get_method(ctor_id)
            .and_then(|ms| symbols.get_proto(ms.proto))
            .map(|pr| pr.params.to_vec())
            .unwrap_or_default();
        let mut sam_irs = Vec::new();
        for m in cls.methods() {
            if m.kind != dexrs_ast::MethodKind::Instance || m.access.is_bridge() {
                continue;
            }
            fuel.consume(1).map_err(|_| Unverified::Budget)?;
            if let Some(ref_ir) = (cx.reference)(m.id) {
                sam_irs.push(ref_ir);
            }
        }
        entries.push(super::LambdaClassCacheEntry {
            ty: cls.ty,
            interfaces,
            ctor_id,
            ctor_params,
            sam_irs,
        });
    }
    *cx.lambda_classes_cache.borrow_mut() = Some(entries);
    Ok(())
}

fn lower_method_ref<'a>(
    low: &mut MethodLowerer<'a, '_>,
    qualifier: &'a JRefQualifier,
    method: Option<MethodId>,
    res_ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    let (bound_val, bound_ty) = match qualifier {
        JRefQualifier::Expr(e) => {
            let bv = lower_expr(low, e, true, fuel)?;
            // JLS §15.13.3: evaluating a bound method reference `expr::m` (when `expr` is not
            // `this` / `Outer.this`) immediately null-checks `expr` (`Objects.requireNonNull`,
            // canonicalised by §3.10 to `NullCheck(bv)`).
            if !matches!(e.kind, ExprKind::This | ExprKind::OuterThis(_)) {
                if let Some(req) = jdk_invoke_target(
                    low.cx,
                    &mut low.ssa,
                    "Ljava/util/Objects;",
                    "requireNonNull",
                    "(Ljava/lang/Object;)Ljava/lang/Object;",
                ) {
                    low.ssa
                        .emit(
                            DraftOp::Invoke {
                                dst: None,
                                kind: InvokeKind::Static,
                                target: req,
                                args: vec![bv],
                            },
                            e.prov.or(prov),
                            fuel,
                        )
                        .map_err(ssa_to_unverified)?;
                }
            }
            (Some(bv), erase_jtype_in_scope(low, &e.ty))
        }
        _ => (None, None),
    };
    let iface_ty = erase_jtype(symbols, res_ty);
    let want_bound = usize::from(bound_val.is_some());

    // Search cached hidden d8/R8 lambda classes in the unit implementing `iface_ty` whose SAM
    // method forwards to `method` (or array constructor if `method.is_none()`) AND whose
    // constructor arity/types match `bound_val`!
    ensure_lambda_classes_cache(low.cx, fuel)?;
    let mut exact_match: Option<(TypeId, MethodId, Vec<TypeId>, Option<i32>)> = None;
    let mut fallback_group_match: Option<(TypeId, MethodId, Vec<TypeId>, Option<i32>)> = None;
    let is_int_like = |pt: TypeId| {
        matches!(
            symbols.prim(pt),
            Some(Prim::Int | Prim::Byte | Prim::Short | Prim::Char)
        )
    };
    let bound_param_matches = |pt: TypeId| -> bool {
        match bound_ty {
            Some(bt) => {
                bt == pt
                    || low.cx.program.is_subtype(bt, pt) == dexrs_model::Subtype::Yes
                    || low.cx.program.is_subtype(pt, bt) == dexrs_model::Subtype::Yes
            }
            None => true,
        }
    };
    if let Some(entries) = low.cx.lambda_classes_cache.borrow().as_ref() {
        for entry in entries {
            fuel.consume(1).map_err(|_| Unverified::Budget)?;
            if let Some(it) = iface_ty {
                if !entry.interfaces.contains(&it) {
                    continue;
                }
            }
            let mut matched: Option<LambdaGroupMatch> = None;
            for ref_ir in &entry.sam_irs {
                if let Some(m) = find_lambda_group_case(ref_ir, method, low.cx) {
                    matched = Some(m);
                    break;
                }
            }
            let Some(m) = matched else { continue };
            match m {
                LambdaGroupMatch::GroupCase(k) => {
                    if entry.ctor_params.len() == want_bound + 1
                        && entry.ctor_params.iter().any(|&pt| is_int_like(pt))
                    {
                        exact_match =
                            Some((entry.ty, entry.ctor_id, entry.ctor_params.clone(), Some(k)));
                        break;
                    }
                }
                LambdaGroupMatch::Single => {
                    if entry.ctor_params.len() == want_bound
                        && (want_bound == 0
                            || entry
                                .ctor_params
                                .first()
                                .copied()
                                .is_some_and(bound_param_matches))
                    {
                        exact_match =
                            Some((entry.ty, entry.ctor_id, entry.ctor_params.clone(), None));
                        break;
                    }
                    if fallback_group_match.is_none()
                        && entry.ctor_params.len() == want_bound + 1
                        && entry.ctor_params.iter().any(|&pt| is_int_like(pt))
                    {
                        fallback_group_match =
                            Some((entry.ty, entry.ctor_id, entry.ctor_params.clone(), Some(0)));
                    }
                }
            }
        }
    }

    let Some((cls_ty, ctor_id, ctor_params, cid_arg)) = exact_match.or(fallback_group_match) else {
        // Fallback: `invoke-custom` (`LambdaMetafactory`) method reference!
        if let Some(site) =
            find_method_ref_call_site(low, method, iface_ty, bound_val.is_some(), fuel)?
        {
            let mut args = Vec::new();
            if let Some(bv) = bound_val {
                args.push(bv);
            }
            let hint = iface_ty.map_or(TypeHint::Ref, TypeHint::Exact);
            return low
                .ssa
                .emit_val(hint, iface_ty, prov, fuel, |dst| DraftOp::Invoke {
                    dst: Some(dst),
                    kind: InvokeKind::Custom,
                    target: InvokeTarget::CallSite(site),
                    args,
                })
                .map_err(ssa_to_unverified);
        }
        return Err(Unverified::NoLowering("MethodRef".into()));
    };
    let obj = low
        .ssa
        .emit_val(TypeHint::Exact(cls_ty), Some(cls_ty), prov, fuel, |dst| {
            DraftOp::NewInstance { dst, ty: cls_ty }
        })
        .map_err(ssa_to_unverified)?;
    let mut call_args = vec![obj];
    if let Some(k) = cid_arg {
        let kv = low
            .ssa
            .emit_const(
                ConstValue::I32(k),
                TypeHint::Prim(Prim::Int),
                None,
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        // Place `classId` at whichever constructor parameter is integral (`I`/`B`/`S`/`C`), and
        // `bound_val` at the reference parameter!
        let mut used_k = false;
        let mut used_b = false;
        for &pt in &ctor_params {
            if !used_k && is_int_like(pt) {
                call_args.push(kv);
                used_k = true;
            } else if !used_b {
                if let Some(bv) = bound_val {
                    call_args.push(bv);
                    used_b = true;
                }
            }
        }
        if !used_k {
            call_args.push(kv);
        }
        if !used_b {
            if let Some(bv) = bound_val {
                call_args.push(bv);
            }
        }
    } else if let Some(bv) = bound_val {
        call_args.push(bv);
    }
    low.ssa
        .emit(
            DraftOp::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(ctor_id),
                args: call_args,
            },
            prov,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    Ok(obj)
}

/// Finds a `LambdaMetafactory` [`dexrs_ir::CallSiteId`] in the enclosing class's DEX matching a
/// `MethodRef` (`target_method`, functional interface `iface_ty`, and whether a receiver is bound),
/// using a cached DEX call-site index charged to `fuel`.
fn find_method_ref_call_site(
    low: &MethodLowerer<'_, '_>,
    method: Option<MethodId>,
    iface_ty: Option<TypeId>,
    has_bound: bool,
    fuel: &mut Fuel,
) -> Result<Option<dexrs_ir::CallSiteId>, Unverified> {
    let Some(target_m) = method else {
        return Ok(None);
    };
    let Some(cd) = low.cx.program.get_class_by_id(low.class.id) else {
        return Ok(None);
    };
    let dex_id = cd.dex;
    if !low.cx.call_site_cache.borrow().contains_key(&dex_id) {
        let mut decoded = Vec::new();
        if let Some(dex) = low.cx.program.get_dex(dex_id) {
            let symbols = low.cx.symbols();
            for i in 0..dex.call_site_ids().len() {
                fuel.consume(1).map_err(|_| Unverified::Budget)?;
                let cs_id = dexrs_ir::CallSiteId {
                    dex: dex_id,
                    index: dexrs_model::CallSiteIdx(i),
                };
                let Ok(cs) = low.cx.program.call_site(cs_id) else {
                    continue;
                };
                let (ret_ty, param_count) = match symbols.get_proto(cs.proto) {
                    Some(pr) => (Some(pr.ret), pr.params.len()),
                    None => (None, usize::MAX),
                };
                let impl_method = match cs.args.get(1) {
                    Some(dexrs_model::ProgramValue::MethodHandle(mh_id)) => low
                        .cx
                        .program
                        .method_handle(*mh_id)
                        .ok()
                        .and_then(|mh| match mh.target {
                            dexrs_model::HandleTarget::Method(m) => Some(m),
                            dexrs_model::HandleTarget::Field(_) => None,
                        }),
                    _ => None,
                };
                decoded.push(super::CallSiteCacheEntry {
                    id: cs_id,
                    ret_ty,
                    param_count,
                    impl_method,
                });
            }
        }
        low.cx.call_site_cache.borrow_mut().insert(dex_id, decoded);
    }
    let expected_params = usize::from(has_bound);
    let cache = low.cx.call_site_cache.borrow();
    if let Some(entries) = cache.get(&dex_id) {
        for e in entries {
            fuel.consume(1).map_err(|_| Unverified::Budget)?;
            if e.impl_method != Some(target_m) || e.param_count != expected_params {
                continue;
            }
            if let Some(it) = iface_ty {
                if e.ret_ty != Some(it) {
                    continue;
                }
            }
            return Ok(Some(e.id));
        }
    }
    Ok(None)
}

/// Checks whether `ir` (a lambda class SAM method) implements `target` (or `NewArray` when
/// `target` is `None`).
fn find_lambda_group_case(
    ir: &dexrs_ir::MethodIr,
    target: Option<MethodId>,
    cx: &super::JavaUnitCx<'_>,
) -> Option<LambdaGroupMatch> {
    let block_matches = |b: dexrs_ir::BlockId| -> bool {
        let Some(blk) = ir.block(b) else {
            return false;
        };
        for &iid in &blk.insts {
            let Some(inst) = ir.inst(iid) else { continue };
            match (target, inst.op) {
                (None, dexrs_ir::Op::NewArray { .. }) => return true,
                (Some(tm), _) if inst_calls_method(&inst.op, tm, cx) => return true,
                _ => {}
            }
        }
        false
    };

    // Check if entry block switches/branches on a `this.$r8$classId` field read.
    let entry_blk = ir.block(ir.entry)?;
    match entry_blk.term {
        dexrs_ir::Terminator::Switch { table, default, .. } => {
            if let Some(st) = ir.switch_table(table) {
                for sc in &st.cases {
                    if block_matches(sc.target) {
                        return Some(LambdaGroupMatch::GroupCase(sc.key));
                    }
                }
                if block_matches(default) {
                    // Find the smallest non-negative int not in `st.cases` (default case id).
                    let used: std::collections::BTreeSet<i32> =
                        st.cases.iter().map(|c| c.key).collect();
                    let k = (0i32..=i32::MAX).find(|k| !used.contains(k)).unwrap_or(0);
                    return Some(LambdaGroupMatch::GroupCase(k));
                }
            }
            None
        }
        dexrs_ir::Terminator::If {
            cond,
            rhs,
            then_,
            else_,
            ..
        } => {
            let rhs_k = match rhs {
                None => Some(0i32),
                Some(rv) => ir.value(rv).and_then(|v| match v.def {
                    dexrs_ir::Def::Inst(i) => match ir.inst(i)?.op {
                        dexrs_ir::Op::Const {
                            value: ConstValue::I32(k),
                            ..
                        } => Some(k),
                        _ => None,
                    },
                    _ => None,
                }),
            };
            if let Some(k) = rhs_k {
                let (eq_b, ne_b) = match cond {
                    Cond::Ne => (else_, then_),
                    _ => (then_, else_),
                };
                if block_matches(eq_b) {
                    return Some(LambdaGroupMatch::GroupCase(k));
                }
                if block_matches(ne_b) {
                    let other_k = i32::from(k == 0);
                    return Some(LambdaGroupMatch::GroupCase(other_k));
                }
            }
            None
        }
        _ => {
            // Plain single-case lambda class.
            let matched = match target {
                Some(tm) => ir_calls_method(ir, tm, cx),
                None => ir
                    .insts
                    .iter()
                    .any(|i| matches!(i.op, dexrs_ir::Op::NewArray { .. })),
            };
            matched.then_some(LambdaGroupMatch::Single)
        }
    }
}

fn inst_calls_method(op: &dexrs_ir::Op, target: MethodId, cx: &super::JavaUnitCx<'_>) -> bool {
    let dexrs_ir::Op::Invoke {
        target: InvokeTarget::Method(m),
        kind,
        ..
    } = *op
    else {
        return false;
    };
    if m == target {
        return true;
    }
    let resolved_target = cx
        .program
        .resolve_method_def(target, InvokeKind::Virtual)
        .or_else(|| cx.program.resolve_method_def(target, InvokeKind::Direct))
        .or_else(|| cx.program.resolve_method_def(target, InvokeKind::Static))
        .or_else(|| cx.program.resolve_method_def(target, InvokeKind::Interface));
    if resolved_target.is_some() && cx.program.resolve_method_def(m, kind) == resolved_target {
        return true;
    }
    // Follow 1-hop synthetic forwarder (e.g. `$r8$lambda$` or access method).
    if let Some((cls, di)) = cx.program.method_def(m) {
        if cls
            .methods
            .get(di)
            .is_some_and(|md| md.access.is_synthetic() && md.access.is_static())
        {
            if let Some(sub) = (cx.reference)(m) {
                for si in &sub.insts {
                    if let dexrs_ir::Op::Invoke {
                        target: InvokeTarget::Method(sm),
                        kind: sk,
                        ..
                    } = si.op
                    {
                        if sm == target
                            || (resolved_target.is_some()
                                && cx.program.resolve_method_def(sm, sk) == resolved_target)
                        {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

fn ir_calls_method(ir: &dexrs_ir::MethodIr, target: MethodId, cx: &super::JavaUnitCx<'_>) -> bool {
    ir.insts
        .iter()
        .any(|inst| inst_calls_method(&inst.op, target, cx))
}

fn align_captures_by_erased_types(
    program: &dexrs_model::Program<'_>,
    captured: &[LocalId],
    cap_tys: &[Option<TypeId>],
    expected_params: &[TypeId],
) -> Vec<LocalId> {
    if captured.len() < 2
        || captured.len() != expected_params.len()
        || cap_tys.len() != captured.len()
        || cap_tys.iter().any(Option::is_none)
    {
        return captured.to_vec();
    }
    let mut used = vec![false; captured.len()];
    let mut aligned = Vec::with_capacity(captured.len());
    for &exp_ty in expected_params {
        let exact = cap_tys
            .iter()
            .enumerate()
            .find(|&(i, t)| !used.get(i).copied().unwrap_or(true) && *t == Some(exp_ty))
            .map(|(i, _)| i);
        let picked = exact.or_else(|| {
            let mut sub_iter = cap_tys.iter().enumerate().filter(|&(i, t)| {
                !used.get(i).copied().unwrap_or(true)
                    && t.is_some_and(|ct| program.is_subtype(ct, exp_ty) == Subtype::Yes)
            });
            let first = sub_iter.next().map(|(i, _)| i)?;
            if sub_iter.next().is_some() {
                return None;
            }
            Some(first)
        });
        let Some(idx) = picked else {
            return captured.to_vec();
        };
        if let Some(slot) = used.get_mut(idx) {
            *slot = true;
        }
        let Some(&cap_local) = captured.get(idx) else {
            return captured.to_vec();
        };
        aligned.push(cap_local);
    }
    aligned
}

fn align_captures_to_params(
    low: &MethodLowerer<'_, '_>,
    captured: &[LocalId],
    expected_params: &[TypeId],
) -> Vec<LocalId> {
    if captured.len() < 2 || captured.len() != expected_params.len() {
        return captured.to_vec();
    }
    let cap_tys: Vec<Option<TypeId>> = captured
        .iter()
        .map(|&l| {
            low.locals
                .get(l.index())
                .and_then(|d| erase_jtype_in_scope(low, &d.ty))
        })
        .collect();
    align_captures_by_erased_types(low.cx.program, captured, &cap_tys, expected_params)
}

fn collect_lambda_captures(
    params: &[LocalId],
    body: &LambdaBody,
    enclosing_locals: &[dexrs_ast::LocalDecl],
    fuel: &mut Fuel,
) -> Result<Vec<LocalId>, Unverified> {
    // What the body declares, the lambdas nested in it included (a local has one id in the
    // whole method), is no capture.
    let mut declared = std::collections::BTreeSet::new();
    for &p in params {
        declared.insert(p);
    }
    let mut used = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    match body {
        LambdaBody::Expr(e) => {
            collect_locals_iter(
                vec![LocalWalk::Expr(e)],
                &mut declared,
                &mut seen,
                &mut used,
                fuel,
            )?;
        }
        LambdaBody::Block(stmts) => {
            collect_stmt_decls_iter(stmts, &mut declared, fuel)?;
            collect_locals_iter(
                vec![LocalWalk::Stmts(stmts)],
                &mut declared,
                &mut seen,
                &mut used,
                fuel,
            )?;
        }
    }
    used.retain(|l| l.index() < enclosing_locals.len());
    Ok(used)
}

enum LocalWalk<'a> {
    Stmts(&'a [dexrs_ast::Stmt]),
    Expr(&'a Expr),
}

fn collect_stmt_decls_iter(
    root: &[dexrs_ast::Stmt],
    declared: &mut std::collections::BTreeSet<LocalId>,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    let mut stack = vec![root];
    while let Some(stmts) = stack.pop() {
        fuel.consume(1).map_err(|_| Unverified::Budget)?;
        for s in stmts {
            match s {
                dexrs_ast::Stmt::Declare { local, .. }
                | dexrs_ast::Stmt::ForEach { var: local, .. } => {
                    declared.insert(*local);
                }
                dexrs_ast::Stmt::Try {
                    resources, catches, ..
                } => {
                    for r in resources {
                        if r.init.is_some() {
                            declared.insert(r.local);
                        }
                    }
                    for c in catches {
                        declared.insert(c.param);
                    }
                }
                _ => {}
            }
            for list in s.child_lists() {
                stack.push(list);
            }
        }
    }
    Ok(())
}

/// Iterative, fuel-bounded pre-order traversal collecting free locals in deterministic source order.
fn collect_locals_iter<'a>(
    mut stack: Vec<LocalWalk<'a>>,
    declared: &mut std::collections::BTreeSet<LocalId>,
    seen: &mut std::collections::BTreeSet<LocalId>,
    out: &mut Vec<LocalId>,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    let mut expr_buf: Vec<&'a Expr> = Vec::new();
    while let Some(item) = stack.pop() {
        fuel.consume(1).map_err(|_| Unverified::Budget)?;
        match item {
            LocalWalk::Stmts(stmts) => {
                // Push in reverse so LIFO stack visits statements and sub-items in left-to-right order.
                for s in stmts.iter().rev() {
                    let mut children: Vec<LocalWalk<'a>> = Vec::new();
                    expr_buf.clear();
                    super::push_stmt_exprs(s, &mut expr_buf);
                    for e in expr_buf.drain(..) {
                        children.push(LocalWalk::Expr(e));
                    }
                    for list in s.child_lists() {
                        children.push(LocalWalk::Stmts(list));
                    }
                    for ch in children.into_iter().rev() {
                        stack.push(ch);
                    }
                }
            }
            LocalWalk::Expr(e) => {
                if let ExprKind::Local(id) = e.kind {
                    if !declared.contains(&id) && seen.insert(id) {
                        out.push(id);
                    }
                }
                let mut children: Vec<LocalWalk<'a>> = Vec::new();
                expr_buf.clear();
                super::push_expr_children(e, &mut expr_buf);
                for ch in expr_buf.drain(..) {
                    children.push(LocalWalk::Expr(ch));
                }
                if let ExprKind::Lambda { params, body, .. } = &e.kind {
                    declared.extend(params.iter().copied());
                    if let LambdaBody::Block(stmts) = body {
                        collect_stmt_decls_iter(stmts, declared, fuel)?;
                        children.push(LocalWalk::Stmts(stmts));
                    }
                }
                for ch in children.into_iter().rev() {
                    stack.push(ch);
                }
            }
        }
    }
    Ok(())
}

fn emit_num_one(
    low: &mut MethodLowerer<'_, '_>,
    p: Prim,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let (cv, hint) = match p {
        Prim::Long => (ConstValue::I64(1), TypeHint::Wide),
        Prim::Float => (
            ConstValue::I32(1.0f32.to_bits() as i32),
            TypeHint::Prim(Prim::Float),
        ),
        Prim::Double => (ConstValue::I64(1.0f64.to_bits() as i64), TypeHint::Wide),
        _ => (ConstValue::I32(1), TypeHint::Prim(Prim::Int)),
    };
    low.ssa
        .emit_const(cv, hint, None, prov, fuel)
        .map_err(ssa_to_unverified)
}

fn unary_numeric_promotion(p: Prim) -> Prim {
    match p {
        Prim::Byte | Prim::Short | Prim::Char => Prim::Int,
        other => other,
    }
}

fn binary_numeric_promotion(a: Prim, b: Prim) -> Prim {
    if a == Prim::Double || b == Prim::Double {
        Prim::Double
    } else if a == Prim::Float || b == Prim::Float {
        Prim::Float
    } else if a == Prim::Long || b == Prim::Long {
        Prim::Long
    } else {
        Prim::Int
    }
}

fn num_kind_of_prim(p: Prim) -> NumKind {
    match p {
        Prim::Long => NumKind::Long,
        Prim::Float => NumKind::Float,
        Prim::Double => NumKind::Double,
        _ => NumKind::Int,
    }
}

fn jbinop_to_binop(op: JBinOp) -> BinOp {
    match op {
        JBinOp::Sub => BinOp::Sub,
        JBinOp::Mul => BinOp::Mul,
        JBinOp::Div => BinOp::Div,
        JBinOp::Rem => BinOp::Rem,
        JBinOp::And => BinOp::And,
        JBinOp::Or => BinOp::Or,
        JBinOp::Xor => BinOp::Xor,
        JBinOp::Shl => BinOp::Shl,
        JBinOp::Shr => BinOp::Shr,
        JBinOp::Ushr => BinOp::Ushr,
        _ => BinOp::Add,
    }
}

fn is_string_type(symbols: &Symbols, ty: &JType) -> bool {
    ty.class_id()
        .is_some_and(|t| symbols.type_desc(t) == "Ljava/lang/String;")
}

fn unboxed_prim(symbols: &Symbols, ty: &JType) -> Option<Prim> {
    match ty {
        JType::Prim(p) if !matches!(p, Prim::Void) => Some(*p),
        _ => box_prim_of_jtype(symbols, ty),
    }
}

fn box_prim_of_type_id(symbols: &Symbols, tid: TypeId) -> Option<Prim> {
    match symbols.type_desc(tid) {
        "Ljava/lang/Boolean;" => Some(Prim::Boolean),
        "Ljava/lang/Byte;" => Some(Prim::Byte),
        "Ljava/lang/Short;" => Some(Prim::Short),
        "Ljava/lang/Character;" => Some(Prim::Char),
        "Ljava/lang/Integer;" => Some(Prim::Int),
        "Ljava/lang/Long;" => Some(Prim::Long),
        "Ljava/lang/Float;" => Some(Prim::Float),
        "Ljava/lang/Double;" => Some(Prim::Double),
        _ => None,
    }
}

fn box_prim_of_jtype(symbols: &Symbols, ty: &JType) -> Option<Prim> {
    let tid = ty.class_id()?;
    box_prim_of_type_id(symbols, tid)
}

pub(crate) const fn box_desc(p: Prim) -> &'static str {
    match p {
        Prim::Boolean => "Ljava/lang/Boolean;",
        Prim::Byte => "Ljava/lang/Byte;",
        Prim::Short => "Ljava/lang/Short;",
        Prim::Char => "Ljava/lang/Character;",
        Prim::Int => "Ljava/lang/Integer;",
        Prim::Long => "Ljava/lang/Long;",
        Prim::Float => "Ljava/lang/Float;",
        Prim::Double => "Ljava/lang/Double;",
        Prim::Void => "Ljava/lang/Void;",
    }
}

const fn unbox_name(p: Prim) -> &'static str {
    match p {
        Prim::Boolean => "booleanValue",
        Prim::Byte => "byteValue",
        Prim::Short => "shortValue",
        Prim::Char => "charValue",
        Prim::Int | Prim::Void => "intValue",
        Prim::Long => "longValue",
        Prim::Float => "floatValue",
        Prim::Double => "doubleValue",
    }
}

fn elem_kind_of_desc(desc: &str) -> ElemKind {
    match desc {
        "Z" => ElemKind::Boolean,
        "B" => ElemKind::Byte,
        "C" => ElemKind::Char,
        "S" => ElemKind::Short,
        "I" | "F" => ElemKind::Int,
        "J" | "D" => ElemKind::Wide,
        _ => ElemKind::Object,
    }
}

/// The one interface both `a` and `b` are, themselves or through their supertypes: the type
/// kotlinc infers for the elements of `listOf(Loading, Content(..))` whose classes share only a
/// sealed interface. `None` when there is none, or several of which none extends the others.
fn common_interface(program: &dexrs_model::Program<'_>, a: TypeId, b: TypeId) -> Option<TypeId> {
    const MAX_SUPERS: usize = 64;
    let supers = |t: TypeId| {
        let mut seen = std::collections::BTreeSet::from([t]);
        let mut open = vec![t];
        while let Some(cur) = open.pop() {
            let Some(decl) = program.class_decl(cur) else {
                continue;
            };
            for sup in decl
                .superclass
                .into_iter()
                .chain(decl.interfaces.iter().copied())
            {
                if seen.len() < MAX_SUPERS && seen.insert(sup) {
                    open.push(sup);
                }
            }
        }
        seen
    };
    let (of_a, of_b) = (supers(a), supers(b));
    let shared: Vec<TypeId> = of_a
        .intersection(&of_b)
        .copied()
        .filter(|&t| t != program.object_type())
        .collect();
    let mut lowest = shared
        .iter()
        .copied()
        .filter(|&t| !shared.iter().any(|&u| u != t && supers(u).contains(&t)));
    let first = lowest.next()?;
    lowest.next().is_none().then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ir::{
        Block, BlockId, Catch, FieldTarget, Inst, InstId, MethodIr, MethodMeta, Op, Operands,
        Terminator, ValueId,
    };
    use dexrs_model::Symbols;

    #[test]
    fn single_forwarded_target_handles_number_unbox_and_rejects_extra_calls_and_catches() {
        let mut syms = Symbols::new();
        let num_ty = syms.intern_type("Ljava/lang/Number;").unwrap();
        let int_ty = syms.intern_type("I").unwrap();
        let obj_ty = syms.intern_type("Ljava/lang/Object;").unwrap();
        let foo_ty = syms.intern_type("LFoo;").unwrap();
        let unit_ty = syms.intern_type("Lkotlin/Unit;").unwrap();

        let int_val_proto = syms.intern_proto(int_ty, &[]).unwrap();
        let int_val_name = syms.intern_string("intValue").unwrap();
        let num_int_val = syms
            .intern_method(num_ty, int_val_name, int_val_proto)
            .unwrap();

        let to_str_proto = syms.intern_proto(obj_ty, &[]).unwrap();
        let to_str_name = syms.intern_string("toString").unwrap();
        let num_to_str = syms
            .intern_method(num_ty, to_str_name, to_str_proto)
            .unwrap();

        let lam_proto = syms.intern_proto(unit_ty, &[int_ty]).unwrap();
        let lam_name = syms.intern_string("$r8$lambda$0").unwrap();
        let lam_mid = syms.intern_method(foo_ty, lam_name, lam_proto).unwrap();

        let unit_inst_name = syms.intern_string("INSTANCE").unwrap();
        let unit_inst_fid = syms.intern_field(unit_ty, unit_inst_name, unit_ty).unwrap();
        let other_fid = syms.intern_field(foo_ty, unit_inst_name, obj_ty).unwrap();

        let build_ir = |ops: Vec<Op>, has_catch: bool| -> MethodIr {
            let mut insts = Vec::new();
            let mut inst_ids = Vec::new();
            for op in ops {
                let iid = InstId(insts.len() as u32);
                insts.push(Inst {
                    block: BlockId(0),
                    op,
                    at: dexrs_model::CodeUnit(0),
                });
                inst_ids.push(iid);
            }
            let catches = if has_catch {
                vec![Catch {
                    ty: None,
                    handler: BlockId(0),
                }]
            } else {
                Vec::new()
            };
            MethodIr {
                method: MethodId(99),
                meta: MethodMeta::default(),
                entry: BlockId(0),
                blocks: vec![Block {
                    start: dexrs_model::CodeUnit(0),
                    insts: inst_ids,
                    term: Terminator::Return(Some(ValueId(2))),
                    term_at: None,
                    preds: Vec::new(),
                    succs: Vec::new(),
                    catches,
                }],
                insts,
                values: Vec::new(),
                operands: Vec::new(),
                params: vec![ValueId(0)],
                switch_tables: Vec::new(),
                array_data: Vec::new(),
                texts: Vec::new(),
                externs: Vec::new(),
                extern_fields: Vec::new(),
                local_bindings: Vec::new(),
                locals_ended: 0,
            }
        };

        // Positive: `Number.intValue()` + `$r8$lambda$0` + `Unit.INSTANCE` -> forwards to `$r8$lambda$0`.
        let ir_ok = build_ir(
            vec![
                Op::CheckCast {
                    dst: ValueId(0),
                    obj: ValueId(0),
                    ty: num_ty,
                },
                Op::Invoke {
                    dst: Some(ValueId(1)),
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(num_int_val),
                    args: Operands::EMPTY,
                },
                Op::Invoke {
                    dst: Some(ValueId(2)),
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(lam_mid),
                    args: Operands::EMPTY,
                },
                Op::StaticGet {
                    dst: ValueId(2),
                    kind: ElemKind::Object,
                    field: FieldTarget::Field(unit_inst_fid),
                },
            ],
            false,
        );
        assert_eq!(single_forwarded_target(&ir_ok, &syms), Some(lam_mid));

        // Negative 1: `Number.toString()` is NOT a boxing/unboxing method -> must NOT skip it!
        let ir_non_unbox = build_ir(
            vec![
                Op::Invoke {
                    dst: Some(ValueId(1)),
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(num_to_str),
                    args: Operands::EMPTY,
                },
                Op::Invoke {
                    dst: Some(ValueId(2)),
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(lam_mid),
                    args: Operands::EMPTY,
                },
            ],
            false,
        );
        assert_eq!(single_forwarded_target(&ir_non_unbox, &syms), None);

        // Negative 2: Non-`Unit.INSTANCE` StaticGet (may trigger `<clinit>`) -> must return `None`!
        let ir_sget = build_ir(
            vec![
                Op::StaticGet {
                    dst: ValueId(1),
                    kind: ElemKind::Object,
                    field: FieldTarget::Field(other_fid),
                },
                Op::Invoke {
                    dst: Some(ValueId(2)),
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(lam_mid),
                    args: Operands::EMPTY,
                },
            ],
            false,
        );
        assert_eq!(single_forwarded_target(&ir_sget, &syms), None);

        // Negative 3: Non-empty catch table -> must return `None`!
        let ir_catch = build_ir(
            vec![Op::Invoke {
                dst: Some(ValueId(2)),
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(lam_mid),
                args: Operands::EMPTY,
            }],
            true,
        );
        assert_eq!(single_forwarded_target(&ir_catch, &syms), None);
    }

    #[test]
    fn align_captures_to_params_reorders_distinct_types_and_preserves_duplicates() {
        let path = dexrs_testkit::fixtures_dir().join("java-arith.dex");
        let bytes = std::fs::read(&path).expect("read java-arith.dex");
        let dex = dexrs_format::Dex::open(&bytes).expect("open dex");
        let mut prog = dexrs_model::Program::new();
        prog.add_dex("arith.dex", dex, dexrs_model::Role::Primary)
            .expect("add_dex");
        prog.finish().expect("finish");

        let syms = prog.symbols();
        let int_ty = syms.lookup_type("I").unwrap();
        let long_ty = syms.lookup_type("J").unwrap();
        let obj_ty = prog.object_type();

        // Positive: distinct types `[Int, Long, Object]` aligned to `[Object, Int, Long]`.
        assert_eq!(
            align_captures_by_erased_types(
                &prog,
                &[LocalId(0), LocalId(1), LocalId(2)],
                &[Some(int_ty), Some(long_ty), Some(obj_ty)],
                &[obj_ty, int_ty, long_ty],
            ),
            vec![LocalId(2), LocalId(0), LocalId(1)]
        );
        // Negative 1: duplicate types `[Int(0), Int(3)]` keep exact relative order `[0, 3]`.
        assert_eq!(
            align_captures_by_erased_types(
                &prog,
                &[LocalId(0), LocalId(3)],
                &[Some(int_ty), Some(int_ty)],
                &[int_ty, int_ty],
            ),
            vec![LocalId(0), LocalId(3)]
        );
        // Negative 2: incompatible expected types return original capture order unchanged.
        assert_eq!(
            align_captures_by_erased_types(
                &prog,
                &[LocalId(0), LocalId(1)],
                &[Some(int_ty), Some(long_ty)],
                &[obj_ty, obj_ty],
            ),
            vec![LocalId(0), LocalId(1)]
        );
    }
}
