//! Kotlin statement, block, and method-entry lowering (`docs/VERIFY.md` §2.2).

use std::collections::BTreeSet;

use dexrs_ast::{
    ClassAst, Expr, ExprKind, JType, KBlock, KFlags, KInit, KNull, KParam, KVisibility, LabelId,
    LocalId, MemberAst, MethodAst, MethodKind, RangeKind, Stmt,
};
use dexrs_ir::{
    BinOp, Cond, ConstValue, ExternMethod, Fuel, InvokeKind, InvokeTarget, NumKind, TypeHint,
};
use dexrs_kotlin::{KotlinProgram, RuntimeRole};
use dexrs_model::{FieldId, MethodId, Prim, TypeId};

use crate::Unverified;
use crate::canon::{PSEUDO_COMPOSE_MARKER, PSEUDO_CONT_OF, PSEUDO_MOVABLE_KEYS};
use crate::java::expr::{lower_expr, lower_expr_to_type, lower_expr_to_type_id};
use crate::java::lower::{JumpTarget, MethodLowerer};
use crate::java::{
    elem_kind_of_jtype, erase_jtype, field_elem_kind, jdk_invoke_target, ssa_to_unverified,
    type_hint_of_jtype,
};
use crate::ssa::{DraftOp, DraftVal, VarKey};

/// Lowers a Kotlin `KBlock { stmts, value }`, returning `Some(val)` when `value` is present
/// (and `expected_ty` is not `void`).
pub(crate) fn lower_kblock<'a>(
    low: &mut MethodLowerer<'a, '_>,
    block: &'a KBlock,
    expected_ty: Option<&JType>,
    fuel: &mut Fuel,
) -> Result<Option<DraftVal>, Unverified> {
    low.lower_stmts(&block.stmts, fuel)?;
    if low.ssa.current_block().is_none() {
        return Ok(None);
    }
    let Some(val_expr) = &block.value else {
        return Ok(None);
    };
    let v = match expected_ty {
        Some(ty) if !ty.is_void() => lower_expr_to_type(low, val_expr, ty, fuel)?,
        _ => lower_expr(low, val_expr, expected_ty.is_some(), fuel)?,
    };
    Ok(Some(v))
}

/// Lowers `Stmt::ForIn { var, range, body, label }` (`docs/VERIFY.md` §2.2).
pub(crate) fn lower_for_in<'a>(
    low: &mut MethodLowerer<'a, '_>,
    var: LocalId,
    range: &'a Expr,
    body: &'a [Stmt],
    label: Option<LabelId>,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    // Special case: `for (i in from..to [step s])` / `until` / `downTo` over primitive `int`/`long`/`char`
    // compiles to kotlinc's counted loop!
    if let ExprKind::Range {
        from,
        to,
        kind,
        step,
    } = &range.kind
    {
        if matches!(
            from.ty,
            JType::Prim(Prim::Int | Prim::Long | Prim::Char | Prim::Byte | Prim::Short)
        ) {
            return lower_for_in_range(
                low,
                var,
                from,
                to,
                *kind,
                step.as_deref(),
                body,
                label,
                fuel,
            );
        }
    }
    // General `for (x in iterable_or_array)`: lower identically to `Stmt::ForEach`!
    let fake_fe = Stmt::ForEach {
        var,
        iter: range.clone(),
        body: body.to_vec(),
        label,
    };
    // Lower using `ForEach`'s array/iterator logic directly without cloning into `&'a`:
    lower_for_in_iterable(low, var, range, body, label, fuel, &fake_fe)
}

#[allow(clippy::too_many_arguments)]
fn lower_for_in_range<'a>(
    low: &mut MethodLowerer<'a, '_>,
    var: LocalId,
    from: &'a Expr,
    to: &'a Expr,
    kind: RangeKind,
    step: Option<&'a Expr>,
    body: &'a [Stmt],
    label: Option<LabelId>,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    let is_long =
        matches!(from.ty, JType::Prim(Prim::Long)) || matches!(to.ty, JType::Prim(Prim::Long));
    let elem_ty = if is_long { JType::LONG } else { JType::INT };
    let num_kind = if is_long { NumKind::Long } else { NumKind::Int };
    let hint = if is_long {
        TypeHint::Wide
    } else {
        TypeHint::Int32
    };
    let elem_tid = erase_jtype(low.cx.symbols(), &elem_ty);

    let start_v = lower_expr_to_type(low, from, &elem_ty, fuel)?;
    let end_v = lower_expr_to_type(low, to, &elem_ty, fuel)?;
    let step_v = if let Some(s) = step {
        lower_expr_to_type(low, s, &elem_ty, fuel)?
    } else {
        let one = if is_long {
            ConstValue::I64(1)
        } else {
            ConstValue::I32(1)
        };
        low.ssa
            .emit_const(one, hint, elem_tid, from.prov, fuel)
            .map_err(ssa_to_unverified)?
    };

    let idx_vk = low.var_of(var);
    low.ssa.write_var(idx_vk, start_v);
    let end_vk = low.ssa.fresh_temp();
    low.ssa.write_var(end_vk, end_v);
    let step_vk = low.ssa.fresh_temp();
    low.ssa.write_var(step_vk, step_v);

    // Kotlinc lowers `for (i in start..end)` (closed int range with unit step and non-constant
    // `end`) as overflow-safe `if (start <= end) { i = start; do { body; if (i == end) break; i++ } }`
    // so `end == Int.MAX_VALUE` does not wrap around into an infinite loop!
    if kind == RangeKind::Closed
        && step.is_none()
        && !is_long
        && !matches!(to.kind, ExprKind::Lit(_))
    {
        let body_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let step_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let inc_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let exit_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;

        let cur0 = low.ssa.read_var(idx_vk, fuel).map_err(ssa_to_unverified)?;
        let lim0 = low.ssa.read_var(end_vk, fuel).map_err(ssa_to_unverified)?;
        low.ssa
            .terminate_if(Cond::Le, cur0, Some(lim0), body_b, exit_b, from.prov)
            .map_err(ssa_to_unverified)?;

        low.ssa.switch_to(body_b);
        let cleanup_depth = low.cleanup_stack.len();
        low.jump_stack.push(JumpTarget {
            label,
            break_target: exit_b,
            continue_target: Some(step_b),
            cleanup_depth,
            is_loop_or_switch: true,
            is_loop: true,
        });
        low.lower_stmts(body, fuel)?;
        low.jump_stack.pop();

        if low.ssa.current_block().is_some() {
            low.ssa
                .terminate_goto(step_b, None)
                .map_err(ssa_to_unverified)?;
        }
        low.ssa
            .seal_block(step_b, fuel)
            .map_err(ssa_to_unverified)?;
        low.ssa.switch_to(step_b);
        let cur_end = low.ssa.read_var(idx_vk, fuel).map_err(ssa_to_unverified)?;
        let lim_end = low.ssa.read_var(end_vk, fuel).map_err(ssa_to_unverified)?;
        low.ssa
            .terminate_if(Cond::Eq, cur_end, Some(lim_end), exit_b, inc_b, None)
            .map_err(ssa_to_unverified)?;

        low.ssa.seal_block(inc_b, fuel).map_err(ssa_to_unverified)?;
        low.ssa.switch_to(inc_b);
        let cur2 = low.ssa.read_var(idx_vk, fuel).map_err(ssa_to_unverified)?;
        let stp = low.ssa.read_var(step_vk, fuel).map_err(ssa_to_unverified)?;
        let next = low
            .ssa
            .emit_val(hint, elem_tid, None, fuel, |dst| DraftOp::Binary {
                dst,
                op: BinOp::Add,
                kind: num_kind,
                lhs: cur2,
                rhs: stp,
            })
            .map_err(ssa_to_unverified)?;
        low.ssa.write_var(idx_vk, next);
        low.ssa
            .terminate_goto(body_b, None)
            .map_err(ssa_to_unverified)?;

        low.ssa
            .seal_block(body_b, fuel)
            .map_err(ssa_to_unverified)?;
        low.ssa
            .seal_block(exit_b, fuel)
            .map_err(ssa_to_unverified)?;
        low.ssa.switch_to(exit_b);
        return Ok(());
    }

    let header = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let body_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let step_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let exit_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;

    low.ssa
        .terminate_goto(header, from.prov)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(header);

    let cur = low.ssa.read_var(idx_vk, fuel).map_err(ssa_to_unverified)?;
    let lim = low.ssa.read_var(end_vk, fuel).map_err(ssa_to_unverified)?;
    let cond = match kind {
        RangeKind::Closed => Cond::Le,
        RangeKind::Until => Cond::Lt,
        RangeKind::DownTo => Cond::Ge,
    };
    if is_long {
        let cmp = low
            .ssa
            .emit_val(
                TypeHint::Int32,
                low.cx.symbols().lookup_type("I"),
                from.prov,
                fuel,
                |dst| DraftOp::Compare {
                    dst,
                    op: dexrs_ir::CmpOp::CmpLong,
                    lhs: cur,
                    rhs: lim,
                },
            )
            .map_err(ssa_to_unverified)?;
        low.ssa
            .terminate_if(cond, cmp, None, body_b, exit_b, from.prov)
            .map_err(ssa_to_unverified)?;
    } else {
        low.ssa
            .terminate_if(cond, cur, Some(lim), body_b, exit_b, from.prov)
            .map_err(ssa_to_unverified)?;
    }

    low.ssa
        .seal_block(body_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(body_b);
    let cleanup_depth = low.cleanup_stack.len();
    low.jump_stack.push(JumpTarget {
        label,
        break_target: exit_b,
        continue_target: Some(step_b),
        cleanup_depth,
        is_loop_or_switch: true,
        is_loop: true,
    });
    low.lower_stmts(body, fuel)?;
    low.jump_stack.pop();

    if low.ssa.current_block().is_some() {
        low.ssa
            .terminate_goto(step_b, None)
            .map_err(ssa_to_unverified)?;
    }

    low.ssa
        .seal_block(step_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(step_b);
    let cur2 = low.ssa.read_var(idx_vk, fuel).map_err(ssa_to_unverified)?;
    let stp = low.ssa.read_var(step_vk, fuel).map_err(ssa_to_unverified)?;
    let bin_op = match kind {
        RangeKind::DownTo => BinOp::Sub,
        RangeKind::Closed | RangeKind::Until => BinOp::Add,
    };
    let next = low
        .ssa
        .emit_val(hint, elem_tid, None, fuel, |dst| DraftOp::Binary {
            dst,
            op: bin_op,
            kind: num_kind,
            lhs: cur2,
            rhs: stp,
        })
        .map_err(ssa_to_unverified)?;
    low.ssa.write_var(idx_vk, next);
    low.ssa
        .terminate_goto(header, None)
        .map_err(ssa_to_unverified)?;

    low.ssa
        .seal_block(header, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa
        .seal_block(exit_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(exit_b);
    Ok(())
}

fn lower_for_in_iterable<'a>(
    low: &mut MethodLowerer<'a, '_>,
    var: LocalId,
    iter: &'a Expr,
    body: &'a [Stmt],
    label: Option<LabelId>,
    fuel: &mut Fuel,
    _unused: &Stmt,
) -> Result<(), Unverified> {
    let symbols = low.cx.symbols();
    let arr_val = lower_expr(low, iter, true, fuel)?;

    if let JType::Array(elem_ty) = &iter.ty {
        let arr_vk = low.ssa.fresh_temp();
        low.ssa.write_var(arr_vk, arr_val);
        let len_v = low
            .ssa
            .emit_val(
                TypeHint::Int32,
                symbols.lookup_type("I"),
                iter.prov,
                fuel,
                |dst| DraftOp::ArrayLength {
                    dst,
                    array: arr_val,
                },
            )
            .map_err(ssa_to_unverified)?;
        let len_vk = low.ssa.fresh_temp();
        low.ssa.write_var(len_vk, len_v);
        let zero = low
            .ssa
            .emit_const(
                ConstValue::I32(0),
                TypeHint::Int32,
                symbols.lookup_type("I"),
                iter.prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        let idx_vk = low.ssa.fresh_temp();
        low.ssa.write_var(idx_vk, zero);

        let header = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let body_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let step_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let exit_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;

        low.ssa
            .terminate_goto(header, iter.prov)
            .map_err(ssa_to_unverified)?;
        low.ssa.switch_to(header);
        let idx = low.ssa.read_var(idx_vk, fuel).map_err(ssa_to_unverified)?;
        let len = low.ssa.read_var(len_vk, fuel).map_err(ssa_to_unverified)?;
        low.ssa
            .terminate_if(Cond::Lt, idx, Some(len), body_b, exit_b, iter.prov)
            .map_err(ssa_to_unverified)?;

        low.ssa
            .seal_block(body_b, fuel)
            .map_err(ssa_to_unverified)?;
        low.ssa.switch_to(body_b);
        let arr_r = low.ssa.read_var(arr_vk, fuel).map_err(ssa_to_unverified)?;
        let idx_r = low.ssa.read_var(idx_vk, fuel).map_err(ssa_to_unverified)?;
        let elem = low
            .ssa
            .emit_val(
                type_hint_of_jtype(symbols, elem_ty),
                erase_jtype(symbols, elem_ty),
                iter.prov,
                fuel,
                |dst| DraftOp::ArrayGet {
                    dst,
                    kind: elem_kind_of_jtype(elem_ty),
                    array: arr_r,
                    index: idx_r,
                },
            )
            .map_err(ssa_to_unverified)?;
        let var_vk = low.var_of(var);
        low.ssa.write_var(var_vk, elem);

        let cleanup_depth = low.cleanup_stack.len();
        low.jump_stack.push(JumpTarget {
            label,
            break_target: exit_b,
            continue_target: Some(step_b),
            cleanup_depth,
            is_loop_or_switch: true,
            is_loop: true,
        });
        low.lower_stmts(body, fuel)?;
        low.jump_stack.pop();

        if low.ssa.current_block().is_some() {
            low.ssa
                .terminate_goto(step_b, None)
                .map_err(ssa_to_unverified)?;
        }
        low.ssa
            .seal_block(step_b, fuel)
            .map_err(ssa_to_unverified)?;
        low.ssa.switch_to(step_b);
        let i_cur = low.ssa.read_var(idx_vk, fuel).map_err(ssa_to_unverified)?;
        let one = low
            .ssa
            .emit_const(
                ConstValue::I32(1),
                TypeHint::Int32,
                symbols.lookup_type("I"),
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        let i_next = low
            .ssa
            .emit_val(
                TypeHint::Int32,
                symbols.lookup_type("I"),
                None,
                fuel,
                |dst| DraftOp::Binary {
                    dst,
                    op: BinOp::Add,
                    kind: NumKind::Int,
                    lhs: i_cur,
                    rhs: one,
                },
            )
            .map_err(ssa_to_unverified)?;
        low.ssa.write_var(idx_vk, i_next);
        low.ssa
            .terminate_goto(header, None)
            .map_err(ssa_to_unverified)?;
        low.ssa
            .seal_block(header, fuel)
            .map_err(ssa_to_unverified)?;
        low.ssa
            .seal_block(exit_b, fuel)
            .map_err(ssa_to_unverified)?;
        low.ssa.switch_to(exit_b);
        return Ok(());
    }

    // Iterable path: `Iterator it = iter.iterator(); while (it.hasNext()) { var = it.next(); body }`
    let it_target = jdk_invoke_target(
        low.cx,
        &mut low.ssa,
        "Ljava/lang/Iterable;",
        "iterator",
        "()Ljava/util/Iterator;",
    )
    .ok_or_else(|| Unverified::NoLowering("Iterable.iterator".into()))?;
    let has_next_target = jdk_invoke_target(
        low.cx,
        &mut low.ssa,
        "Ljava/util/Iterator;",
        "hasNext",
        "()Z",
    )
    .ok_or_else(|| Unverified::NoLowering("Iterator.hasNext".into()))?;
    let next_target = jdk_invoke_target(
        low.cx,
        &mut low.ssa,
        "Ljava/util/Iterator;",
        "next",
        "()Ljava/lang/Object;",
    )
    .ok_or_else(|| Unverified::NoLowering("Iterator.next".into()))?;

    let it_ty = symbols.lookup_type("Ljava/util/Iterator;");
    let it_val = low
        .ssa
        .emit_val(
            it_ty.map_or(TypeHint::Ref, TypeHint::Exact),
            it_ty,
            iter.prov,
            fuel,
            |dst| DraftOp::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Interface,
                target: it_target,
                args: vec![arr_val],
            },
        )
        .map_err(ssa_to_unverified)?;
    let it_vk = low.ssa.fresh_temp();
    low.ssa.write_var(it_vk, it_val);

    let header = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let body_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let exit_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;

    low.ssa
        .terminate_goto(header, iter.prov)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(header);
    let it_r = low.ssa.read_var(it_vk, fuel).map_err(ssa_to_unverified)?;
    let has_next = low
        .ssa
        .emit_val(
            TypeHint::Prim(Prim::Boolean),
            symbols.lookup_type("Z"),
            iter.prov,
            fuel,
            |dst| DraftOp::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Interface,
                target: has_next_target,
                args: vec![it_r],
            },
        )
        .map_err(ssa_to_unverified)?;
    low.ssa
        .terminate_if(Cond::Ne, has_next, None, body_b, exit_b, iter.prov)
        .map_err(ssa_to_unverified)?;

    low.ssa
        .seal_block(body_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(body_b);
    let it_r2 = low.ssa.read_var(it_vk, fuel).map_err(ssa_to_unverified)?;
    let obj_ty = symbols.lookup_type("Ljava/lang/Object;");
    let mut elem = low
        .ssa
        .emit_val(
            obj_ty.map_or(TypeHint::Ref, TypeHint::Exact),
            obj_ty,
            iter.prov,
            fuel,
            |dst| DraftOp::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Interface,
                target: next_target,
                args: vec![it_r2],
            },
        )
        .map_err(ssa_to_unverified)?;
    if let Some(decl) = low.local_decl(var) {
        let var_ty = decl.ty.clone();
        if let JType::Prim(p) = var_ty {
            elem = crate::kotlin::expr::cast_and_unbox_from_obj(low, elem, p, iter.prov, fuel)?;
        } else if let Some(tid) = erase_jtype(symbols, &var_ty) {
            if Some(tid) != obj_ty {
                elem = low
                    .ssa
                    .emit_val(TypeHint::Exact(tid), Some(tid), iter.prov, fuel, |dst| {
                        DraftOp::CheckCast {
                            dst,
                            obj: elem,
                            ty: tid,
                        }
                    })
                    .map_err(ssa_to_unverified)?;
            }
        }
    }
    let var_vk = low.var_of(var);
    low.ssa.write_var(var_vk, elem);

    let cleanup_depth = low.cleanup_stack.len();
    low.jump_stack.push(JumpTarget {
        label,
        break_target: exit_b,
        continue_target: Some(header),
        cleanup_depth,
        is_loop_or_switch: true,
        is_loop: true,
    });
    low.lower_stmts(body, fuel)?;
    low.jump_stack.pop();

    if low.ssa.current_block().is_some() {
        low.ssa
            .terminate_goto(header, None)
            .map_err(ssa_to_unverified)?;
    }
    low.ssa
        .seal_block(header, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa
        .seal_block(exit_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(exit_b);
    Ok(())
}

/// Lowers `Stmt::ComposeKey { keys, body }` (`docs/VERIFY.md` §2.2 & §6.3).
pub(crate) fn lower_compose_key<'a>(
    low: &mut MethodLowerer<'a, '_>,
    keys: &'a [Expr],
    body: &'a [Stmt],
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    let mut key_vals = Vec::with_capacity(keys.len());
    for k in keys {
        let obj_ty = JType::class(low.cx.program.object_type());
        let v = lower_expr_to_type(low, k, &obj_ty, fuel)?;
        key_vals.push(v);
    }
    let em = low.ssa.add_extern(ExternMethod {
        class: low.cx.program.object_type(),
        name: PSEUDO_MOVABLE_KEYS.into(),
        descriptor: "()V".into(),
    });
    low.ssa
        .emit(
            DraftOp::Invoke {
                dst: None,
                kind: InvokeKind::Static,
                target: InvokeTarget::Extern(em),
                args: key_vals,
            },
            keys.first().and_then(|k| k.prov),
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    low.lower_stmts(body, fuel)
}

/// Emits Kotlin method-entry checks & pseudo-values (`docs/VERIFY.md` §2.2):
/// - `CONT = ContinuationOf(completion)` for `suspend` functions (`CONT = this` for suspend lambdas)
/// - `COMPOSE = ComposeMarker()` for `@Composable` functions
/// - `checkNotNullParameter(p, name)` for each non-null reference Kotlin parameter (stripped and
///   counted as `param_check_added` by §3.10 D6(a) if R8 removed it!)
/// - Composable parameter default blocks `if (($default & (1 << i)) != 0) p = e`.
pub(crate) fn emit_kotlin_entry<'a>(
    low: &mut MethodLowerer<'a, '_>,
    kp: &KotlinProgram,
    class: &'a ClassAst,
    m: &'a MethodAst,
    params_vals: &[DraftVal],
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    let is_suspend = m
        .kotlin
        .as_deref()
        .is_some_and(|kd| kd.modifiers.flags.contains(KFlags::SUSPEND));
    let is_composable = m
        .kotlin
        .as_deref()
        .is_some_and(|kd| kd.modifiers.flags.contains(KFlags::COMPOSABLE))
        || m.compose.is_some()
        || kp.facts().is_composable(m.id);

    low.is_suspend = is_suspend;
    low.is_composable = is_composable;

    // A `suspend fun(): Unit` has JVM return type `Ljava/lang/Object;`, so `low.ret_ty` starts as
    // `Object`. Set `low.ret_ty = Void` so bare early `return` (`Stmt::Return(None)`) emits
    // `return Unit.INSTANCE;` (matching `lower_return` in `java/lower.rs:2380`), while tail-call
    // `return f()` (`Stmt::Return(Some(e))`) keeps its `Object` value via `convert_value`'s
    // `to_ty.is_void()` no-op.
    let unit_ty = kp.runtime().types(RuntimeRole::Unit).first().copied();
    if is_suspend
        && m.kotlin.as_deref().is_some_and(|kd| {
            kd.ret.ty.is_void() || (unit_ty.is_some() && kd.ret.ty.class_id() == unit_ty)
        })
    {
        low.ret_ty = JType::Prim(Prim::Void);
    }

    if is_suspend {
        if let Some(&comp_val) = params_vals.last() {
            // §6.1: Tail-call suspend functions (no `Inversion` with a `Prologue`) pass their
            // completion parameter directly as `CONT`; inverted state-machine functions use
            // `CONT = ContinuationOf(completion)`. When an open/interface `suspend` method inlined
            // its static `$suspendImpl` helper, its inversion is keyed by that absorbed helper.
            let inv_has_prologue = |id: MethodId| {
                low.cx
                    .inversions
                    .and_then(|invs| invs.get(&id))
                    .is_some_and(|inv| {
                        inv.deleted_insts
                            .iter()
                            .any(|(_, r)| *r == dexrs_kotlin::DeletedRole::Prologue)
                    })
            };
            let absorbed_impl = (low.cx.reference)(m.id)
                .and_then(|ref_ir| super::absorbed_suspend_impl(class, m.id, &ref_ir));
            let has_prologue =
                inv_has_prologue(m.id) || absorbed_impl.is_some_and(inv_has_prologue);
            if has_prologue {
                let em = low.ssa.add_extern(ExternMethod {
                    class: low.cx.program.object_type(),
                    name: PSEUDO_CONT_OF.into(),
                    descriptor: "(Ljava/lang/Object;)Ljava/lang/Object;".into(),
                });
                let cont = low
                    .ssa
                    .emit_val(TypeHint::Ref, None, None, fuel, |dst| DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Static,
                        target: InvokeTarget::Extern(em),
                        args: vec![comp_val],
                    })
                    .map_err(ssa_to_unverified)?;
                low.cont_val = Some(cont);
            } else {
                low.cont_val = Some(comp_val);
            }
        }
    }

    if is_composable {
        let em = low.ssa.add_extern(ExternMethod {
            class: low.cx.program.object_type(),
            name: PSEUDO_COMPOSE_MARKER.into(),
            descriptor: "()Ljava/lang/Object;".into(),
        });
        let comp = low
            .ssa
            .emit_val(TypeHint::Ref, None, None, fuel, |dst| DraftOp::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Static,
                target: InvokeTarget::Extern(em),
                args: Vec::new(),
            })
            .map_err(ssa_to_unverified)?;
        low.compose_val = Some(comp);
    }

    // Emit parameter non-null checks for Kotlin parameters printed non-null (§2.2, §4.8).
    // (Skip private/synthetic methods where kotlinc does not emit checks; D6(a) handles R8!)
    // The visibility is the printed one: an `@InlineOnly` function is `private` in the class
    // file but is declared, prints and recompiles as a public `inline fun` with its checks.
    let is_private = m.kotlin.as_deref().map_or_else(
        || m.access.is_private(),
        |kd| kd.modifiers.visibility == KVisibility::Private,
    );
    let emit_checks = !is_private && !m.access.is_synthetic();
    if emit_checks {
        if let Some(kd) = m.kotlin.as_deref() {
            // Extension receiver check.
            if let (Some(recv_ty), Some(recv_loc)) = (&kd.receiver, kd.receiver_local) {
                let loc_not_null = m
                    .body
                    .local(recv_loc)
                    .and_then(|d| d.kotlin.as_ref())
                    .is_some_and(|kl| {
                        kl.ty.null() == KNull::NotNull && !matches!(kl.ty.ty, JType::Prim(_))
                    });
                if (recv_ty.null() == KNull::NotNull && !matches!(recv_ty.ty, JType::Prim(_)))
                    || loc_not_null
                {
                    let vk = low.var_of(recv_loc);
                    let pv = low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)?;
                    emit_param_null_check(low, kp, pv, "<this>", fuel)?;
                }
            }
            for p in &kd.params {
                emit_kparam_null_check(low, kp, m, p, fuel)?;
            }
        } else if m.kind == MethodKind::Constructor
            && class
                .kotlin
                .as_deref()
                .and_then(|kc| kc.primary.as_ref())
                .is_some_and(|pc| pc.ctor == m.id)
        {
            if let Some(primary) = class
                .kotlin
                .as_deref()
                .and_then(|kc| kc.primary.as_ref())
                .filter(|pc| pc.ctor == m.id)
            {
                for p in &primary.params {
                    emit_kparam_null_check(low, kp, m, p, fuel)?;
                }
            }
        } else {
            // Methods without `m.kotlin` (secondary constructors, un-folded property setters,
            // synthetic/bridge methods) carry parameter nullability on `m.body.local(jp.local).kotlin`.
            for jp in &m.params {
                let not_null = m
                    .body
                    .local(jp.local)
                    .and_then(|d| d.kotlin.as_ref())
                    .is_some_and(|kl| {
                        kl.ty.null() == KNull::NotNull && !matches!(kl.ty.ty, JType::Prim(_))
                    });
                if not_null {
                    let vk = low.var_of(jp.local);
                    let pv = low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)?;
                    emit_param_null_check(low, kp, pv, "p", fuel)?;
                }
            }
        }
    }

    // Composable defaults at entry (§2.2): `if (($default & (1 << i)) != 0) p = default_expr`.
    if is_composable {
        if let Some(kd) = m.kotlin.as_deref() {
            let has_defaults = kd.params.iter().any(|p| p.default.is_some());
            if has_defaults {
                // Find the `$default` mask parameter (last `int` param after Composer & `$changed`).
                if let Some(&default_mask_val) = params_vals.last() {
                    let mask_vk = low.ssa.fresh_temp();
                    low.ssa.write_var(mask_vk, default_mask_val);
                    for (pi, p) in kd.params.iter().enumerate() {
                        let Some(def_expr) = &p.default else {
                            continue;
                        };
                        let bit = 1i32.wrapping_shl((pi % 32) as u32);
                        let mv = low.ssa.read_var(mask_vk, fuel).map_err(ssa_to_unverified)?;
                        let bit_v = low
                            .ssa
                            .emit_const(
                                ConstValue::I32(bit),
                                TypeHint::Int32,
                                low.cx.symbols().lookup_type("I"),
                                def_expr.prov,
                                fuel,
                            )
                            .map_err(ssa_to_unverified)?;
                        let masked = low
                            .ssa
                            .emit_val(
                                TypeHint::Int32,
                                low.cx.symbols().lookup_type("I"),
                                def_expr.prov,
                                fuel,
                                |dst| DraftOp::Binary {
                                    dst,
                                    op: BinOp::And,
                                    kind: NumKind::Int,
                                    lhs: mv,
                                    rhs: bit_v,
                                },
                            )
                            .map_err(ssa_to_unverified)?;
                        let then_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
                        let join_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
                        low.ssa
                            .terminate_if(Cond::Ne, masked, None, then_b, join_b, def_expr.prov)
                            .map_err(ssa_to_unverified)?;
                        low.ssa
                            .seal_block(then_b, fuel)
                            .map_err(ssa_to_unverified)?;
                        low.ssa.switch_to(then_b);
                        let pv = lower_expr_to_type(low, def_expr, &p.ty.ty, fuel)?;
                        let pvk = low.var_of(p.local);
                        low.ssa.write_var(pvk, pv);
                        if low.ssa.current_block().is_some() {
                            low.ssa
                                .terminate_goto(join_b, def_expr.prov)
                                .map_err(ssa_to_unverified)?;
                        }
                        low.ssa
                            .seal_block(join_b, fuel)
                            .map_err(ssa_to_unverified)?;
                        low.ssa.switch_to(join_b);
                    }
                }
            }
        }
    }

    Ok(())
}

fn emit_kparam_null_check(
    low: &mut MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    m: &MethodAst,
    p: &KParam,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    let loc_not_null = m
        .body
        .local(p.local)
        .and_then(|d| d.kotlin.as_ref())
        .is_some_and(|kl| kl.ty.null() == KNull::NotNull && !matches!(kl.ty.ty, JType::Prim(_)));
    // The type of a `vararg` parameter is its element's; the array itself is never nullable.
    let param_not_null =
        p.vararg || (p.ty.null() == KNull::NotNull && !matches!(p.ty.ty, JType::Prim(_)));
    if !param_not_null && !loc_not_null {
        return Ok(());
    }
    let vk = low.var_of(p.local);
    let pv = low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)?;
    emit_param_null_check(low, kp, pv, &p.name, fuel)
}

/// Emits `Intrinsics.checkNotNullParameter(val, name)` (canonicalised to `NullCheck(val)` by §3.10).
pub(crate) fn emit_param_null_check(
    low: &mut MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    val: DraftVal,
    name: &str,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    let target = kp
        .runtime()
        .methods(RuntimeRole::CheckNotNullParameter)
        .first()
        .copied()
        .or_else(|| {
            kp.runtime()
                .methods(RuntimeRole::CheckParameterIsNotNull)
                .first()
                .copied()
        })
        .map_or_else(
            || {
                let cls = low
                    .cx
                    .symbols()
                    .lookup_type("Lkotlin/jvm/internal/Intrinsics;")
                    .unwrap_or_else(|| low.cx.program.object_type());
                let em = low.ssa.add_extern(ExternMethod {
                    class: cls,
                    name: "checkNotNullParameter".into(),
                    descriptor: "(Ljava/lang/Object;Ljava/lang/String;)V".into(),
                });
                InvokeTarget::Extern(em)
            },
            InvokeTarget::Method,
        );
    let str_ty = low.cx.symbols().lookup_type("Ljava/lang/String;");
    let tid = low.ssa.add_str(name);
    let name_v = low
        .ssa
        .emit_const(
            ConstValue::Text(tid),
            str_ty.map_or(TypeHint::Ref, TypeHint::Exact),
            str_ty,
            None,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    let is_reversed = match target {
        InvokeTarget::Method(mid) => low
            .cx
            .symbols()
            .get_method(mid)
            .and_then(|ms| low.cx.symbols().get_proto(ms.proto))
            .is_some_and(|pr| {
                pr.params.len() == 2
                    && pr
                        .params
                        .first()
                        .is_some_and(|&t| low.cx.symbols().type_desc(t) == "Ljava/lang/String;")
                    && pr
                        .params
                        .get(1)
                        .is_some_and(|&t| low.cx.symbols().type_desc(t) == "Ljava/lang/Object;")
            }),
        _ => false,
    };
    let args = if is_reversed {
        vec![name_v, val]
    } else {
        vec![val, name_v]
    };
    low.ssa
        .emit(
            DraftOp::Invoke {
                dst: None,
                kind: InvokeKind::Static,
                target,
                args,
            },
            None,
            fuel,
        )
        .map_err(ssa_to_unverified)
}

/// Emits class-level `init_order` (property initialisers, property delegates, and `init { .. }`
/// blocks) for a Kotlin primary constructor (`docs/KOTLIN.md` §4.9).
pub(crate) fn emit_kotlin_class_inits<'a>(
    low: &mut MethodLowerer<'a, '_>,
    class: &'a ClassAst,
    ctor_id: MethodId,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    let Some(kc) = class.kotlin.as_deref() else {
        return Ok(());
    };
    let is_primary = kc.primary.as_ref().is_some_and(|p| p.ctor == ctor_id);
    if !is_primary {
        return Ok(());
    }
    let Some(this_v) = low.this_val else {
        return Ok(());
    };
    let mut emitted_fields: BTreeSet<FieldId> = BTreeSet::new();
    // First store primary constructor property parameters (`val`/`var` in header).
    if let Some(primary) = &kc.primary {
        for (p, prop_opt) in primary.params.iter().zip(&primary.property) {
            if let Some(pidx) = prop_opt {
                if let Some(prop) = kc.properties.get(*pidx as usize) {
                    if let Some(fid) = prop.field {
                        let pvk = low.var_of(p.local);
                        let pv = low.ssa.read_var(pvk, fuel).map_err(ssa_to_unverified)?;
                        let ek = field_elem_kind(low.cx.symbols(), fid);
                        low.ssa
                            .emit(
                                DraftOp::InstancePut {
                                    kind: ek,
                                    obj: this_v,
                                    field: fid,
                                    value: pv,
                                },
                                None,
                                fuel,
                            )
                            .map_err(ssa_to_unverified)?;
                        emitted_fields.insert(fid);
                    }
                }
            }
        }
    }
    // Then run `init_order` (property initialisers/delegates and `init` blocks).
    for item in &kc.init_order {
        if low.ssa.current_block().is_none() {
            break;
        }
        match item {
            KInit::Property(pidx) => {
                if let Some(prop) = kc.properties.get(*pidx as usize) {
                    if let Some(fid) = prop.field {
                        let init_and_is_delegate = match (&prop.delegate, &prop.init) {
                            (Some(del), _) => Some((del, true)),
                            (None, Some(init)) => Some((init, false)),
                            (None, None) => None,
                        };
                        if let Some((init_e, is_delegate)) = init_and_is_delegate {
                            let val = if is_delegate {
                                if let Some(ftid) = low.cx.symbols().get_field(fid).map(|f| f.ty) {
                                    lower_expr_to_type_id(low, init_e, ftid, fuel)?
                                } else {
                                    lower_expr(low, init_e, true, fuel)?
                                }
                            } else {
                                lower_expr_to_type(low, init_e, &prop.ty.ty, fuel)?
                            };
                            let ek = field_elem_kind(low.cx.symbols(), fid);
                            low.ssa
                                .emit(
                                    DraftOp::InstancePut {
                                        kind: ek,
                                        obj: this_v,
                                        field: fid,
                                        value: val,
                                    },
                                    init_e.prov,
                                    fuel,
                                )
                                .map_err(ssa_to_unverified)?;
                            emitted_fields.insert(fid);
                        }
                    }
                }
            }
            KInit::Block(stmts) => {
                low.lower_stmts(stmts, fuel)?;
            }
        }
    }
    // Emit any instance field initialisers folded by `FieldInitPass` (e.g. `@JvmField` properties
    // whose `fa.init` was copied before `fold_primary_constructor`) that were not in `init_order`.
    if low.ssa.current_block().is_some() {
        if let Some(inits) = low.cx.field_inits_for.get(&ctor_id) {
            for &fid in inits {
                if low.ssa.current_block().is_none() {
                    break;
                }
                if emitted_fields.contains(&fid) {
                    continue;
                }
                let init_e = low
                    .cx
                    .field_by_id
                    .get(&fid)
                    .and_then(|(_, fa)| fa.init.as_ref())
                    .or_else(|| {
                        kc.properties
                            .iter()
                            .find(|p| p.field == Some(fid))
                            .and_then(|p| p.init.as_ref())
                    });
                if let Some(init_e) = init_e {
                    let fty = low.cx.symbols().get_field(fid).map(|f| f.ty);
                    let val = if let Some(t) = fty {
                        lower_expr_to_type_id(low, init_e, t, fuel)?
                    } else {
                        lower_expr(low, init_e, true, fuel)?
                    };
                    let ek = field_elem_kind(low.cx.symbols(), fid);
                    low.ssa
                        .emit(
                            DraftOp::InstancePut {
                                kind: ek,
                                obj: this_v,
                                field: fid,
                                value: val,
                            },
                            init_e.prov,
                            fuel,
                        )
                        .map_err(ssa_to_unverified)?;
                    emitted_fields.insert(fid);
                }
            }
        }
    }
    // Emit any remaining visible non-static `MemberAst::Field` with an attached literal initialiser
    // (moved from the primary constructor body by `fold_primary_constructor` for unfolded fields).
    if low.ssa.current_block().is_some() {
        for member in &class.members {
            if low.ssa.current_block().is_none() {
                break;
            }
            let MemberAst::Field(fa) = member else {
                continue;
            };
            if fa.hidden.is_some() || fa.access.is_static() || emitted_fields.contains(&fa.id) {
                continue;
            }
            let Some(init_e) = &fa.init else {
                continue;
            };
            let fty = low.cx.symbols().get_field(fa.id).map(|f| f.ty);
            let val = if let Some(t) = fty {
                lower_expr_to_type_id(low, init_e, t, fuel)?
            } else {
                lower_expr(low, init_e, true, fuel)?
            };
            let ek = field_elem_kind(low.cx.symbols(), fa.id);
            low.ssa
                .emit(
                    DraftOp::InstancePut {
                        kind: ek,
                        obj: this_v,
                        field: fa.id,
                        value: val,
                    },
                    init_e.prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            emitted_fields.insert(fa.id);
        }
    }
    Ok(())
}

/// Emits `return Unit.INSTANCE;` when a Kotlin method returning `Lkotlin/Unit;` falls off the end.
pub(crate) fn emit_unit_return(
    low: &mut MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    unit_ty: TypeId,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    if let Some(unit_field) = kp.runtime().fields(RuntimeRole::Unit).first().copied() {
        let u = low
            .ssa
            .emit_val(TypeHint::Exact(unit_ty), Some(unit_ty), None, fuel, |dst| {
                DraftOp::StaticGet {
                    dst,
                    kind: dexrs_ir::ElemKind::Object,
                    field: dexrs_ir::FieldTarget::Field(unit_field),
                }
            })
            .map_err(ssa_to_unverified)?;
        low.ssa
            .terminate_return(Some(u), None)
            .map_err(ssa_to_unverified)
    } else {
        let u = low
            .ssa
            .emit_const(ConstValue::I32(0), TypeHint::Null, None, None, fuel)
            .map_err(ssa_to_unverified)?;
        low.ssa
            .terminate_return(Some(u), None)
            .map_err(ssa_to_unverified)
    }
}

/// Allocates a dummy `VarKey` placeholder helper for expression statements.
#[allow(dead_code)]
pub(crate) fn dummy_var(low: &mut MethodLowerer<'_, '_>) -> VarKey {
    low.ssa.fresh_temp()
}
