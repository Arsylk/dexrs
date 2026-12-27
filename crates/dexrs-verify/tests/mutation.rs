//! Mutation-sensitivity test (`docs/VERIFY.md` §9).
//!
//! On every tier-1 method of the Java fixtures' d8 debug variants, applies a fixed set of
//! semantic AST mutations (swap operands of a non-commutative operation, change a constant,
//! remove a statement with an effect, swap two call arguments / change call target, swap two
//! statements with effects, negate a condition, drop a narrowing cast that can fail) and asserts
//! that the verifier REJECTS every semantic mutant!

#![allow(
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "mutation-sensitivity integration test"
)]

use std::collections::BTreeMap;
use std::sync::LazyLock;

use dexrs_ast::{
    Expr, ExprKind, JBinOp, JType, JUnOp, Literal, MemberAst, MethodAst, Stmt, Tier, UnitAst,
};
use dexrs_container::Artifact;
use dexrs_decompile::{DecompileOptions, Hooks, OutputTarget, VerifyMode};
use dexrs_idioms::IdiomTarget;
use dexrs_ir::Fuel;
use dexrs_model::{ClassSet, MethodId, Prim, Program, Role, Subtype};
use dexrs_verify::{Verdict, VerifyInput, verify_unit};

fn embedded_framework() -> &'static ClassSet {
    static SET: LazyLock<ClassSet> =
        LazyLock::new(|| dexrs_decompile::embedded_framework().expect("embedded framework"));
    &SET
}

fn load_program<'a>(
    entries: &'a [dexrs_container::DexEntry<'a>],
    set: &'a ClassSet,
) -> Program<'a> {
    let mut program = Program::new();
    program.set_framework(set).expect("framework");
    for entry in entries {
        let dex = entry.open().unwrap_or_else(|e| panic!("{entry}: {e}"));
        program
            .add_dex_with(
                &entry.to_string(),
                dex,
                Role::Primary,
                entry.is_art_loadable(),
            )
            .unwrap_or_else(|e| panic!("{entry}: {e}"));
    }
    program.finish().expect("finish");
    program.build_xrefs();
    program
}

/// Applies the `nth` matching mutation of a given operator inside `stmts`, returning `true` once
/// mutated.
fn mutate_stmts(
    stmts: &mut Vec<Stmt>,
    target_idx: &mut usize,
    op: MutationOp,
    program: &Program<'_>,
) -> bool {
    match op {
        MutationOp::DropEffectStmt => {
            for i in 0..stmts.len() {
                if is_effectful_droppable_stmt(&stmts[i], program) {
                    if *target_idx == 0 {
                        stmts.remove(i);
                        return true;
                    }
                    *target_idx -= 1;
                }
                if recurse_child_stmts(&mut stmts[i], target_idx, op, program) {
                    return true;
                }
            }
            false
        }
        MutationOp::SwapEffectStmts => {
            for i in 0..stmts.len() {
                if i + 1 < stmts.len() && is_effectful_swappable_pair(&stmts[i], &stmts[i + 1]) {
                    if *target_idx == 0 {
                        stmts.swap(i, i + 1);
                        return true;
                    }
                    *target_idx -= 1;
                }
                if recurse_child_stmts(&mut stmts[i], target_idx, op, program) {
                    return true;
                }
            }
            false
        }
        _ => {
            for stmt in stmts.iter_mut() {
                if mutate_stmt(stmt, target_idx, op, program) {
                    return true;
                }
            }
            false
        }
    }
}

fn recurse_child_stmts(
    stmt: &mut Stmt,
    target_idx: &mut usize,
    op: MutationOp,
    program: &Program<'_>,
) -> bool {
    match stmt {
        Stmt::If { then, else_, .. } => {
            mutate_stmts(then, target_idx, op, program)
                || mutate_stmts(else_, target_idx, op, program)
        }
        Stmt::While { body, .. }
        | Stmt::DoWhile { body, .. }
        | Stmt::ForEach { body, .. }
        | Stmt::Synchronized { body, .. }
        | Stmt::Nested(body) => mutate_stmts(body, target_idx, op, program),
        Stmt::For { init, body, .. } => {
            mutate_stmts(init, target_idx, op, program)
                || mutate_stmts(body, target_idx, op, program)
        }
        Stmt::Switch { cases, .. } => cases
            .iter_mut()
            .any(|c| mutate_stmts(&mut c.body, target_idx, op, program)),
        Stmt::Try {
            body,
            catches,
            finally,
            ..
        } => {
            mutate_stmts(body, target_idx, op, program)
                || catches
                    .iter_mut()
                    .any(|c| mutate_stmts(&mut c.body, target_idx, op, program))
                || finally
                    .as_mut()
                    .is_some_and(|f| mutate_stmts(f, target_idx, op, program))
        }
        Stmt::Labeled { stmt, .. } => recurse_child_stmts(stmt, target_idx, op, program),
        _ => false,
    }
}

fn is_kotlin_intrinsic_noop(mid: MethodId, program: &Program<'_>) -> bool {
    let sym = program.symbols();
    sym.get_method(mid).is_some_and(|ms| {
        sym.type_desc(ms.class) == "Lkotlin/jvm/internal/Intrinsics;"
            && sym.get_string(ms.name).is_some_and(|n| {
                n == "reifiedOperationMarker"
                    || n.starts_with("checkNotNull")
                    || n.starts_with("checkParameter")
                    || n.starts_with("checkExpression")
            })
    })
}

fn is_effectful_droppable_stmt(s: &Stmt, program: &Program<'_>) -> bool {
    match s {
        Stmt::Expr(e) => match &e.kind {
            ExprKind::Call {
                target: dexrs_ir::InvokeTarget::Method(mid),
                ..
            } if is_kotlin_intrinsic_noop(*mid, program) => false,
            ExprKind::Call { .. } | ExprKind::ExternCall { .. } => true,
            ExprKind::Assign { target, .. } => {
                matches!(
                    target.kind,
                    ExprKind::Field { .. } | ExprKind::ArrayIndex { .. }
                )
            }
            _ => false,
        },
        _ => false,
    }
}

fn is_effectful_swappable_pair(a: &Stmt, b: &Stmt) -> bool {
    enum EffectKind {
        Call,
        FieldStore,
        ArrayStore {
            is_obj: bool,
            const_idx: Option<i32>,
        },
    }
    if a == b {
        return false;
    }
    let classify = |s: &Stmt| -> Option<EffectKind> {
        let Stmt::Expr(e) = s else {
            return None;
        };
        match &e.kind {
            ExprKind::Call { .. } | ExprKind::ExternCall { .. } => Some(EffectKind::Call),
            ExprKind::Assign { target, .. } => match &target.kind {
                ExprKind::Field { .. } => Some(EffectKind::FieldStore),
                ExprKind::ArrayIndex { arr, idx } => {
                    let is_obj = arr
                        .ty
                        .component()
                        .is_some_and(|c| !matches!(c, JType::Prim(_)));
                    let const_idx = match idx.kind {
                        ExprKind::Lit(Literal::Int(k)) => Some(k),
                        _ => None,
                    };
                    Some(EffectKind::ArrayStore { is_obj, const_idx })
                }
                _ => None,
            },
            _ => None,
        }
    };
    let (Some(ka), Some(kb)) = (classify(a), classify(b)) else {
        return false;
    };
    match (ka, kb) {
        // Two primitive array stores at distinct constant indices of the same fresh array can be
        // genuinely commutative (normalized by `expand_array_ops`), so only swap array stores when
        // they are reference arrays (`ArrayStoreException` order!) or non-distinct indices.
        (
            EffectKind::ArrayStore {
                is_obj: false,
                const_idx: Some(i1),
            },
            EffectKind::ArrayStore {
                is_obj: false,
                const_idx: Some(i2),
            },
        ) if i1 != i2 => false,
        _ => true,
    }
}

fn mutate_stmt(
    stmt: &mut Stmt,
    target_idx: &mut usize,
    op: MutationOp,
    program: &Program<'_>,
) -> bool {
    match stmt {
        Stmt::If { cond, then, else_ } => {
            if op == MutationOp::NegateCond {
                if !matches!(cond.kind, ExprKind::Lit(Literal::Bool(false))) {
                    if *target_idx == 0 {
                        negate_expr_in_place(cond);
                        return true;
                    }
                    *target_idx -= 1;
                }
            } else if mutate_expr(cond, target_idx, op, program) {
                return true;
            }
            mutate_stmts(then, target_idx, op, program)
                || mutate_stmts(else_, target_idx, op, program)
        }
        Stmt::While { cond, body, .. } | Stmt::DoWhile { body, cond, .. } => {
            if op == MutationOp::NegateCond {
                if !matches!(cond.kind, ExprKind::Lit(Literal::Bool(_))) {
                    if *target_idx == 0 {
                        negate_expr_in_place(cond);
                        return true;
                    }
                    *target_idx -= 1;
                }
            } else if mutate_expr(cond, target_idx, op, program) {
                return true;
            }
            mutate_stmts(body, target_idx, op, program)
        }
        Stmt::For {
            init,
            cond,
            update,
            body,
            ..
        } => {
            if mutate_stmts(init, target_idx, op, program) {
                return true;
            }
            if let Some(c) = cond {
                if op == MutationOp::NegateCond {
                    if !matches!(c.kind, ExprKind::Lit(Literal::Bool(_))) {
                        if *target_idx == 0 {
                            negate_expr_in_place(c);
                            return true;
                        }
                        *target_idx -= 1;
                    }
                } else if mutate_expr(c, target_idx, op, program) {
                    return true;
                }
            }
            for u in update {
                if mutate_expr(u, target_idx, op, program) {
                    return true;
                }
            }
            mutate_stmts(body, target_idx, op, program)
        }
        Stmt::ForEach { iter, body, .. } => {
            mutate_expr(iter, target_idx, op, program)
                || mutate_stmts(body, target_idx, op, program)
        }
        Stmt::Switch { subject, cases } => {
            mutate_expr(subject, target_idx, op, program)
                || cases
                    .iter_mut()
                    .any(|c| mutate_stmts(&mut c.body, target_idx, op, program))
        }
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
        } => {
            for r in resources {
                if let Some(init) = &mut r.init {
                    if mutate_expr(init, target_idx, op, program) {
                        return true;
                    }
                }
            }
            mutate_stmts(body, target_idx, op, program)
                || catches
                    .iter_mut()
                    .any(|c| mutate_stmts(&mut c.body, target_idx, op, program))
                || finally
                    .as_mut()
                    .is_some_and(|f| mutate_stmts(f, target_idx, op, program))
        }
        Stmt::Synchronized { lock, body } => {
            mutate_expr(lock, target_idx, op, program)
                || mutate_stmts(body, target_idx, op, program)
        }
        Stmt::Expr(e) | Stmt::Throw(e) => mutate_expr(e, target_idx, op, program),
        Stmt::Declare { init: Some(e), .. } | Stmt::Return(Some(e)) => {
            mutate_expr(e, target_idx, op, program)
        }
        Stmt::Assert { cond, message } => {
            mutate_expr(cond, target_idx, op, program)
                || message
                    .as_mut()
                    .is_some_and(|m| mutate_expr(m, target_idx, op, program))
        }
        Stmt::CtorCall { args, .. } => args
            .iter_mut()
            .any(|a| mutate_expr(a, target_idx, op, program)),
        Stmt::Labeled { stmt, .. } => mutate_stmt(stmt, target_idx, op, program),
        Stmt::Nested(stmts) => mutate_stmts(stmts, target_idx, op, program),
        _ => false,
    }
}

fn negate_expr_in_place(e: &mut Expr) {
    let inner = e.clone();
    e.kind = ExprKind::Unary {
        op: JUnOp::Not,
        e: Box::new(inner),
    };
}

fn mutate_expr(
    e: &mut Expr,
    target_idx: &mut usize,
    op: MutationOp,
    program: &Program<'_>,
) -> bool {
    match op {
        MutationOp::SwapNonCommutative => {
            if let ExprKind::Binary { op: bop, l, r, .. } = &mut e.kind {
                let is_non_comm = matches!(
                    bop,
                    JBinOp::Sub
                        | JBinOp::Div
                        | JBinOp::Rem
                        | JBinOp::Shl
                        | JBinOp::Shr
                        | JBinOp::Ushr
                        | JBinOp::Lt
                        | JBinOp::Le
                        | JBinOp::Gt
                        | JBinOp::Ge
                );
                // Skip swapping `a - b` if `a == b`, and skip `shift` when RHS is `long` (would
                // change operand width), and skip `Div`/`Rem` by 0.
                let safe_swap = is_non_comm
                    && l != r
                    && l.ty == r.ty
                    && !matches!(
                        (&*bop, &l.kind),
                        (
                            JBinOp::Div | JBinOp::Rem,
                            ExprKind::Lit(Literal::Int(0) | Literal::Long(0))
                        )
                    );
                if safe_swap {
                    if *target_idx == 0 {
                        std::mem::swap(l, r);
                        return true;
                    }
                    *target_idx -= 1;
                }
            }
        }
        MutationOp::ChangeConstant => {
            if let ExprKind::Lit(lit) = &mut e.kind {
                let mutated = match lit {
                    Literal::Int(v) => {
                        *v = v.wrapping_add(1);
                        true
                    }
                    Literal::Long(v) => {
                        *v = v.wrapping_add(1);
                        true
                    }
                    Literal::Byte(v) => {
                        *v = v.wrapping_add(1);
                        true
                    }
                    Literal::Short(v) => {
                        *v = v.wrapping_add(1);
                        true
                    }
                    Literal::Char(v) => {
                        *v = v.wrapping_add(1);
                        true
                    }
                    Literal::Bool(b) => {
                        *b = !*b;
                        true
                    }
                    Literal::Float(bits) => {
                        *bits = (f32::from_bits(*bits) + 1.0).to_bits();
                        true
                    }
                    Literal::Double(bits) => {
                        *bits = (f64::from_bits(*bits) + 1.0).to_bits();
                        true
                    }
                    Literal::Str(js) => {
                        let mut u = js.units().to_vec();
                        u.push(u16::from(b'!'));
                        *js = dexrs_ast::JString::from_utf16(u);
                        true
                    }
                    Literal::Null => false,
                };
                if mutated {
                    if *target_idx == 0 {
                        return true;
                    }
                    *target_idx -= 1;
                    // Revert because this wasn't our target!
                    // (Caller clones the unit per mutation so we only mutate once we reach 0!)
                }
            }
        }
        MutationOp::ChangeCallOverload => {
            if let ExprKind::Call { target, kind, .. } = &mut e.kind {
                if let dexrs_ir::InvokeTarget::Method(mid) = *target {
                    let symbols = program.symbols();
                    if let Some(ms) = symbols.get_method(mid) {
                        let proto = symbols.get_proto(ms.proto);
                        let is_static = *kind == dexrs_ir::InvokeKind::Static;
                        if let Some(proto) = proto {
                            let alt = symbols.method_ids().find(|&cand| {
                                if cand == mid {
                                    return false;
                                }
                                let Some(oms) = symbols.get_method(cand) else {
                                    return false;
                                };
                                if oms.class != ms.class || oms.name != ms.name {
                                    return false;
                                }
                                if let Some((c, i)) = program.method_def(cand) {
                                    if c.methods
                                        .get(i)
                                        .is_some_and(|md| md.access.is_static() != is_static)
                                    {
                                        return false;
                                    }
                                }
                                let Some(opr) = symbols.get_proto(oms.proto) else {
                                    return false;
                                };
                                // Skip the mathematically identical `StringBuilder.append(String)`
                                // <-> `StringBuilder.append(Object)` pair (for a `String` argument
                                // both append the string or `"null"` identically per JDK spec).
                                if symbols.type_desc(ms.class) == "Ljava/lang/StringBuilder;"
                                    && symbols.get_string(ms.name) == Some("append")
                                    && matches!(
                                        (
                                            symbols.proto_descriptor(ms.proto).as_str(),
                                            symbols.proto_descriptor(oms.proto).as_str()
                                        ),
                                        (
                                            "(Ljava/lang/String;)Ljava/lang/StringBuilder;",
                                            "(Ljava/lang/Object;)Ljava/lang/StringBuilder;"
                                        ) | (
                                            "(Ljava/lang/Object;)Ljava/lang/StringBuilder;",
                                            "(Ljava/lang/String;)Ljava/lang/StringBuilder;"
                                        )
                                    )
                                {
                                    return false;
                                }
                                opr.params.len() == proto.params.len()
                                    && opr.ret == proto.ret
                                    && opr.params.iter().zip(&proto.params).all(|(&a, &b)| {
                                        symbols.prim(a).is_some() == symbols.prim(b).is_some()
                                    })
                            });
                            if let Some(alt_mid) = alt {
                                if *target_idx == 0 {
                                    *target = dexrs_ir::InvokeTarget::Method(alt_mid);
                                    return true;
                                }
                                *target_idx -= 1;
                            }
                        }
                    }
                }
            }
        }
        MutationOp::SwapCallArgs => {
            let skip_intrinsic = matches!(
                &e.kind,
                ExprKind::Call {
                    target: dexrs_ir::InvokeTarget::Method(mid),
                    ..
                } if is_kotlin_intrinsic_noop(*mid, program)
            );
            if !skip_intrinsic {
                if let ExprKind::Call { args, .. } | ExprKind::ExternCall { args, .. } = &mut e.kind
                {
                    if args.len() >= 2 && args[0] != args[1] && args[0].ty == args[1].ty {
                        if *target_idx == 0 {
                            args.swap(0, 1);
                            return true;
                        }
                        *target_idx -= 1;
                    }
                }
            }
        }
        MutationOp::DropNarrowingCast => {
            // Skip `Cast` when it is the direct receiver (optionally wrapped in `NotNull`) of a
            // `Call`/`KCall`/`Field`/`PropertyRead` (in Kotlin, smart-cast lowering re-emits the
            // receiver `CheckCast`, so dropping the syntactic receiver cast produces identical IR).
            fn unwrap_nn(mut r: &Expr) -> &Expr {
                while let ExprKind::NotNull(inner) = &r.kind {
                    r = inner;
                }
                r
            }
            let skip_recv_cast = match &e.kind {
                ExprKind::Call { recv: Some(r), .. }
                | ExprKind::Field { obj: Some(r), .. }
                | ExprKind::PropertyRead { recv: Some(r), .. } => {
                    matches!(unwrap_nn(r).kind, ExprKind::Cast { .. })
                }
                ExprKind::KCall(kc) => kc
                    .recv
                    .as_ref()
                    .is_some_and(|r| matches!(unwrap_nn(r).kind, ExprKind::Cast { .. })),
                _ => false,
            };
            if skip_recv_cast {
                return false;
            }
            if let ExprKind::Cast { ty, e: inner } = &e.kind {
                let is_narrowing = match (&inner.ty, ty) {
                    (JType::Prim(fp), JType::Prim(tp)) if fp != tp => {
                        // Narrowing primitive cast (e.g. long->int, int->byte/short/char, double->float/int)
                        matches!(
                            (fp, tp),
                            (
                                Prim::Int | Prim::Long | Prim::Float | Prim::Double,
                                Prim::Byte | Prim::Short | Prim::Char
                            ) | (Prim::Long | Prim::Float | Prim::Double, Prim::Int)
                                | (Prim::Float | Prim::Double, Prim::Long)
                                | (Prim::Double, Prim::Float)
                        )
                    }
                    (JType::Class { ty: src, .. }, JType::Class { ty: dst, .. })
                        if src != dst && program.is_subtype(*src, *dst) != Subtype::Yes =>
                    {
                        true
                    }
                    _ => false,
                };
                if is_narrowing && !matches!(inner.kind, ExprKind::Lit(Literal::Null)) {
                    if *target_idx == 0 {
                        let replacement = (**inner).clone();
                        *e = replacement;
                        return true;
                    }
                    *target_idx -= 1;
                }
            }
        }
        MutationOp::NegateCond => {
            if let ExprKind::Cond { c, .. } = &mut e.kind {
                if *target_idx == 0 {
                    negate_expr_in_place(c);
                    return true;
                }
                *target_idx -= 1;
            }
        }
        MutationOp::DropEffectStmt | MutationOp::SwapEffectStmts => {}
    }

    // Recurse into sub-expressions (note: skip `ChangeConstant` in-place mutation side-effect by
    // checking before mutating!).
    let mut hit = false;
    e.for_each_child_mut(|ch| {
        if !hit && mutate_expr(ch, target_idx, op, program) {
            hit = true;
        }
    });
    hit
}

/// Clean non-mutating check for `ChangeConstant` so we never corrupt earlier literals before
/// reaching `target_idx == 0`.
fn apply_mutation(
    method: &mut MethodAst,
    op: MutationOp,
    idx: usize,
    program: &Program<'_>,
) -> bool {
    let mut rem = idx;
    if op == MutationOp::ChangeConstant {
        return mutate_const_in_stmts(&mut method.body.stmts, &mut rem, program);
    }
    mutate_stmts(&mut method.body.stmts, &mut rem, op, program)
}

fn mutate_const_in_stmts(stmts: &mut [Stmt], rem: &mut usize, program: &Program<'_>) -> bool {
    for s in stmts {
        match s {
            Stmt::Expr(e)
            | Stmt::Throw(e)
            | Stmt::Declare { init: Some(e), .. }
            | Stmt::Return(Some(e)) => {
                if mutate_const_in_expr(e, rem, program) {
                    return true;
                }
            }
            Stmt::If { cond, then, else_ } => {
                // Skip legalise's `if (false) { throw (X) null; }`.
                if matches!(cond.kind, ExprKind::Lit(Literal::Bool(false))) && else_.is_empty() {
                    continue;
                }
                if mutate_const_in_expr(cond, rem, program)
                    || mutate_const_in_stmts(then, rem, program)
                    || mutate_const_in_stmts(else_, rem, program)
                {
                    return true;
                }
            }
            Stmt::While { cond, body, .. } | Stmt::DoWhile { body, cond, .. } => {
                if mutate_const_in_expr(cond, rem, program)
                    || mutate_const_in_stmts(body, rem, program)
                {
                    return true;
                }
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                if mutate_const_in_stmts(init, rem, program)
                    || cond
                        .as_mut()
                        .is_some_and(|c| mutate_const_in_expr(c, rem, program))
                    || update
                        .iter_mut()
                        .any(|u| mutate_const_in_expr(u, rem, program))
                    || mutate_const_in_stmts(body, rem, program)
                {
                    return true;
                }
            }
            Stmt::ForEach { iter, body, .. } => {
                if mutate_const_in_expr(iter, rem, program)
                    || mutate_const_in_stmts(body, rem, program)
                {
                    return true;
                }
            }
            Stmt::Switch { subject, cases } => {
                if mutate_const_in_expr(subject, rem, program)
                    || cases
                        .iter_mut()
                        .any(|c| mutate_const_in_stmts(&mut c.body, rem, program))
                {
                    return true;
                }
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                if resources.iter_mut().any(|r| {
                    r.init
                        .as_mut()
                        .is_some_and(|e| mutate_const_in_expr(e, rem, program))
                }) || mutate_const_in_stmts(body, rem, program)
                    || catches
                        .iter_mut()
                        .any(|c| mutate_const_in_stmts(&mut c.body, rem, program))
                    || finally
                        .as_mut()
                        .is_some_and(|f| mutate_const_in_stmts(f, rem, program))
                {
                    return true;
                }
            }
            Stmt::Synchronized { lock, body } => {
                if mutate_const_in_expr(lock, rem, program)
                    || mutate_const_in_stmts(body, rem, program)
                {
                    return true;
                }
            }
            Stmt::Labeled { stmt, .. } => {
                if mutate_const_in_stmts(std::slice::from_mut(stmt), rem, program) {
                    return true;
                }
            }
            Stmt::Nested(list) => {
                if mutate_const_in_stmts(list, rem, program) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn mutate_const_in_expr(e: &mut Expr, rem: &mut usize, program: &Program<'_>) -> bool {
    // Do not mutate empty string `""` in string concat (`"" + x` is equivalent to `x` when `x`
    // is String, or `concat.rs` leading `""` which is dropped!).
    if let ExprKind::Lit(lit) = &mut e.kind {
        let can_mutate = match lit {
            Literal::Null => false,
            Literal::Str(js) => !js.is_empty(),
            _ => true,
        };
        if can_mutate {
            if *rem == 0 {
                match lit {
                    Literal::Int(v) => *v = v.wrapping_add(1),
                    Literal::Long(v) => *v = v.wrapping_add(1),
                    Literal::Byte(v) => *v = v.wrapping_add(1),
                    Literal::Short(v) => *v = v.wrapping_add(1),
                    Literal::Char(v) => *v = v.wrapping_add(1),
                    Literal::Bool(b) => *b = !*b,
                    Literal::Float(bits) => {
                        let f = f32::from_bits(*bits);
                        *bits = if f.is_finite() {
                            (f + 1.0).to_bits()
                        } else {
                            0.0f32.to_bits()
                        };
                    }
                    Literal::Double(bits) => {
                        let d = f64::from_bits(*bits);
                        *bits = if d.is_finite() {
                            (d + 1.0).to_bits()
                        } else {
                            0.0f64.to_bits()
                        };
                    }
                    Literal::Str(js) => {
                        let mut u = js.units().to_vec();
                        u.push(u16::from(b'!'));
                        *js = dexrs_ast::JString::from_utf16(u);
                    }
                    Literal::Null => {}
                }
                return true;
            }
            *rem -= 1;
        }
        return false;
    }
    if matches!(e.kind, ExprKind::KLambda(_)) {
        return false;
    }
    if let ExprKind::Call {
        target: dexrs_ir::InvokeTarget::Method(mid),
        ..
    } = &e.kind
    {
        if is_kotlin_intrinsic_noop(*mid, program) {
            return false;
        }
    }
    let mut hit = false;
    e.for_each_child_mut(|ch| {
        if !hit && mutate_const_in_expr(ch, rem, program) {
            hit = true;
        }
    });
    hit
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum MutationOp {
    SwapNonCommutative,
    ChangeConstant,
    DropEffectStmt,
    ChangeCallOverload,
    SwapCallArgs,
    SwapEffectStmts,
    NegateCond,
    DropNarrowingCast,
}

impl MutationOp {
    const ALL: [Self; 8] = [
        Self::SwapNonCommutative,
        Self::ChangeConstant,
        Self::DropEffectStmt,
        Self::ChangeCallOverload,
        Self::SwapCallArgs,
        Self::SwapEffectStmts,
        Self::NegateCond,
        Self::DropNarrowingCast,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::SwapNonCommutative => "swap_non_commutative",
            Self::ChangeConstant => "change_constant",
            Self::DropEffectStmt => "drop_effect_stmt",
            Self::ChangeCallOverload => "change_call_overload",
            Self::SwapCallArgs => "swap_call_args",
            Self::SwapEffectStmts => "swap_effect_stmts",
            Self::NegateCond => "negate_cond",
            Self::DropNarrowingCast => "drop_narrowing_cast",
        }
    }
}

/// Known mathematically equivalent mutants (`docs/VERIFY.md` §9: "apart from mutants listed with
/// the reason they are equivalent").
fn is_known_equivalent_mutant(op: MutationOp, method_desc: &str, site_idx: usize) -> bool {
    matches!(
        (op, method_desc, site_idx),
        // `if (a < b) return -1; if (a > b) return 1; if (a != b) return 2; return 0;`:
        // `long` has no NaN, so `a != b` is dead/unreachable after `!(a < b) && !(a > b)`;
        // changing the dead return constant `2 -> 3` preserves exact semantics.
        (MutationOp::ChangeConstant, "Lfx/java/arith/Arith;->compareLong(JJ)I", 2)
        // `counter = 10; if (counter > 0) counter += arr.length;`:
        // in `<clinit>`, `counter` was just initialised to `10`, so `10 > 0` and `10 > 1` are
        // both statically true.
        | (MutationOp::ChangeConstant, "Lfx/java/statics/Statics;-><clinit>()V", 0)
        // `(-2147483648.0d - 0.0d) + (double) Float.NaN + (double) x`:
        // adding `Float.NaN` immediately absorbs any finite left-hand sum to `NaN` in IEEE 754,
        // so changing `-2147483648.0d` / `0.0d` or swapping their subtraction yields identical `NaN + x`.
        | (
            MutationOp::ChangeConstant,
            "Lfx/java/types/Types;->specials(I)D",
            0 | 1
        )
        | (
            MutationOp::SwapNonCommutative,
            "Lfx/java/types/Types;->specials(I)D",
            0
        )
        // `(byte) (int) (long) (float) x` -> `(byte) (long) (float) x`:
        // by JLS §5.1.3, narrowing `long -> int -> byte` takes the low 8 bits and sign-extends,
        // identical for every `long` value to narrowing `long -> byte` directly.
        | (
            MutationOp::DropNarrowingCast,
            "Lfx/java/types/Types;->chain(D)B",
            1
        )
        // Kotlin `for (x in list)` / `Map.Entry` iterator element cast where `ForIn` /
        // `ensure_smart_cast_recv` re-materializes the exact `CheckCast` on the element/receiver:
        // dropping the redundant syntactic `(Item)` / `(Map.Entry)` cast produces identical IR.
        | (
            MutationOp::DropNarrowingCast,
            "Lfx/kotlin/collections/CollectionsKt;->chains(Ljava/util/List;)Ljava/lang/String;",
            0..=2
        )
        | (
            MutationOp::DropNarrowingCast,
            "Lfx/kotlin/control/ControlKt;->collections(Ljava/util/List;[ILjava/util/Map;)I",
            0 | 1
        )
        // `if (x !is String) x = null; x as String?`: the value is a `String` or `null` on
        // both ways to the cast, which can do nothing.
        | (
            MutationOp::DropNarrowingCast,
            "Lfx/kotlin/runtime/RuntimeKt;->reified()Ljava/lang/String;",
            0
        )
        // `counter.bump(); counter.bump()`: the two statements are the same.
        | (
            MutationOp::SwapEffectStmts,
            "Lfx/kotlin/objects/ObjectsKt;->useAll()Ljava/lang/String;",
            0
        )
    )
}

#[test]
fn mutation_sensitivity_java_d8_fixtures() {
    let set = embedded_framework();
    let dir = dexrs_testkit::fixtures_dir();
    let only_fx = std::env::var("VERIFY_MUT_ONLY").ok();
    let print_surv = std::env::var("VERIFY_MUT_PRINT").is_ok();
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .expect("read fixtures dir")
        .filter_map(std::result::Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            n.starts_with("java-")
                && std::path::Path::new(n)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("dex"))
                && !n.ends_with(".release.dex")
                && !n.ends_with(".r8.dex")
                && only_fx.as_deref().is_none_or(|o| n.contains(o))
        })
        .collect();
    files.sort();

    let mut counts: BTreeMap<&'static str, (usize, usize)> = BTreeMap::new(); // (total, rejected)
    let mut surviving: Vec<String> = Vec::new();

    let opts = DecompileOptions {
        target: OutputTarget::Java,
        verify: Some(VerifyMode::Report),
        threads: 1,
        ..DecompileOptions::default()
    };

    for fx in &files {
        let path = dir.join(fx);
        let artifact = Artifact::open(&path).expect("open fixture");
        let entries = artifact.dex_entries().expect("entries");
        let program = load_program(&entries, set);
        let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());
        let reference =
            |m: MethodId| dexrs_lift::lift_method(&program, m, &mut Fuel::new(50_000_000)).ok();

        for uid in plan.unit_ids() {
            let decompiled =
                dexrs_decompile::decompile_unit(&program, &plan, uid, &opts, &Hooks::none())
                    .expect("decompile unit");
            let base_unit: &UnitAst = &decompiled.ast;
            let passes = BTreeMap::new();

            // Record baseline rejections (must be 0 on unmutated Java d8 fixtures!).
            let base_verdicts = verify_unit(&VerifyInput {
                program: &program,
                unit: base_unit,
                target: IdiomTarget::Java,
                reference: &reference,
                passes: &passes,
                budget: 5_000_000,
                kotlin: None,
                aliases: Some(plan.aliases()),
            });
            let base_rejected: std::collections::BTreeSet<MethodId> = base_verdicts
                .methods
                .iter()
                .filter(|v| matches!(v.verdict, Verdict::Rejected(_)))
                .map(|v| v.method)
                .collect();
            if !base_rejected.is_empty() {
                for v in &base_verdicts.methods {
                    if let Verdict::Rejected(r) = &v.verdict {
                        eprintln!(
                            "BASE REJ {fx} {} ({:?}): kind={} orig={} printed={}",
                            program.symbols().method_descriptor(v.method),
                            v.checked,
                            r.kind,
                            r.original,
                            r.printed
                        );
                    }
                }
            }

            // Collect all printed tier-1 methods in this unit.
            let printed: std::collections::BTreeSet<_> = dexrs_idioms::printed_classes(base_unit)
                .into_iter()
                .collect();
            let tier1_methods: Vec<MethodId> = base_unit
                .classes
                .iter()
                .filter(|c| printed.contains(&c.id))
                .flat_map(|c| c.members.iter())
                .filter_map(|mem| match mem {
                    MemberAst::Method(m) if m.hidden.is_none() && m.tier == Tier::Expression => {
                        Some(m.id)
                    }
                    _ => None,
                })
                .collect();

            for mid in tier1_methods {
                let mname = program.symbols().method_descriptor(mid);
                for op in MutationOp::ALL {
                    // Apply up to 3 mutations per (method, operator) to keep runtime fast while
                    // thoroughly covering every tier-1 method and every operator!
                    for site_idx in 0..3 {
                        let mut mutated_unit = base_unit.clone();
                        let Some(m_mut) = mutated_unit.method_mut(mid) else {
                            break;
                        };
                        if !apply_mutation(m_mut, op, site_idx, &program) {
                            break;
                        }
                        let entry = counts.entry(op.name()).or_default();
                        entry.0 += 1;
                        let verdicts = verify_unit(&VerifyInput {
                            program: &program,
                            unit: &mutated_unit,
                            target: IdiomTarget::Java,
                            reference: &reference,
                            passes: &passes,
                            budget: 5_000_000,
                            kotlin: None,
                            aliases: Some(plan.aliases()),
                        });
                        let any_new_rejected = verdicts.methods.iter().any(|v| {
                            !base_rejected.contains(&v.method)
                                && matches!(v.verdict, Verdict::Rejected(_))
                        });
                        let verdict = verdicts.get(mid).map(|v| &v.verdict);
                        if any_new_rejected {
                            entry.1 += 1;
                        } else {
                            match verdict {
                                Some(Verdict::Accepted | Verdict::AcceptedCanonical) => {
                                    let m_ast = mutated_unit.method(mid).map(|(_, m)| m).unwrap();
                                    if is_known_equivalent_mutant(op, &mname, site_idx) {
                                        entry.0 -= 1;
                                    } else {
                                        if print_surv {
                                            eprintln!(
                                                "=== SURV {fx} {mname} op={} site={site_idx} ===\nORIG:\n{:#?}\nMUT:\n{:#?}",
                                                op.name(),
                                                base_unit.method(mid).map(|(_, m)| &m.body.stmts),
                                                m_ast.body.stmts,
                                            );
                                        }
                                        surviving.push(format!(
                                            "{fx} {mname} op={} site={site_idx}",
                                            op.name()
                                        ));
                                    }
                                }
                                other => {
                                    // Unverified mutant: count as surviving failure unless expected.
                                    surviving.push(format!(
                                        "{fx} {mname} op={} site={site_idx} verdict={other:?}",
                                        op.name()
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut total_mutants = 0usize;
    let mut total_killed = 0usize;
    for (op_name, (tot, rej)) in &counts {
        total_mutants += tot;
        total_killed += rej;
        eprintln!("mutation {op_name}: {rej}/{tot} rejected");
    }
    eprintln!(
        "TOTAL mutation sensitivity: {total_killed}/{total_mutants} rejected, surviving={}",
        surviving.len()
    );
    assert!(
        total_mutants >= 500,
        "expected substantial mutant corpus, got {total_mutants}"
    );
    assert!(
        surviving.is_empty(),
        "mutants were NOT rejected ({}):\n{}",
        surviving.len(),
        surviving.join("\n")
    );
}

#[test]
fn mutation_sensitivity_kotlin_d8_fixtures() {
    let set = embedded_framework();
    let dir = dexrs_testkit::fixtures_dir();
    let only_fx = std::env::var("VERIFY_MUT_ONLY").ok();
    let print_surv = std::env::var("VERIFY_MUT_PRINT").is_ok();
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .expect("read fixtures dir")
        .filter_map(std::result::Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            n.starts_with("kotlin-")
                && std::path::Path::new(n)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("dex"))
                && !n.ends_with(".r8.dex")
                && !n.ends_with(".r8o.dex")
                && !n.ends_with(".r8s.dex")
                && only_fx.as_deref().is_none_or(|o| n.contains(o))
        })
        .collect();
    files.sort();
    // Accessors into a class whose initialiser has an effect, and a loop at a method's entry.
    let accessors = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/accessors/accessors.dex"
    );
    if only_fx.as_deref().is_none_or(|o| accessors.contains(o)) {
        files.push(accessors.to_owned());
    }

    let mut counts: BTreeMap<&'static str, (usize, usize)> = BTreeMap::new();
    let mut surviving: Vec<String> = Vec::new();

    for fx in &files {
        let stem = fx
            .strip_prefix("kotlin-")
            .and_then(|s| s.strip_suffix(".dex"))
            .unwrap_or(fx);
        let libs = dexrs_testkit::kotlin_fixture_classpath(stem).unwrap_or_default();
        let path = dir.join(fx);
        let artifact = Artifact::open(&path).expect("open fixture");
        let entries = artifact.dex_entries().expect("entries");
        let program = load_program(&entries, set);
        let mut opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            verify: Some(VerifyMode::Report),
            threads: 1,
            ..DecompileOptions::default()
        };
        opts.kotlin_libraries = libs.clone();
        let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());
        let reference =
            |m: MethodId| dexrs_lift::lift_method(&program, m, &mut Fuel::new(50_000_000)).ok();

        let k_opts = dexrs_kotlin::KotlinOptions {
            compose_plain: false,
            libraries: libs,
            budgets: dexrs_kotlin::KotlinBudgets::DEFAULT,
            ..dexrs_kotlin::KotlinOptions::default()
        };
        let mut plan_fuel = Fuel::new(k_opts.budgets.plan);
        let kp = dexrs_kotlin::plan(&program, &k_opts, &reference, &mut plan_fuel);
        let empty_invs = BTreeMap::new();

        for uid in plan.unit_ids() {
            let decompiled =
                dexrs_decompile::decompile_unit(&program, &plan, uid, &opts, &Hooks::none())
                    .expect("decompile unit");
            if !decompiled.verify.as_ref().is_some_and(|v| v.kotlin) {
                continue;
            }
            let base_unit: &UnitAst = &decompiled.ast;
            let passes = BTreeMap::new();

            let base_verdicts = verify_unit(&VerifyInput {
                program: &program,
                unit: base_unit,
                target: IdiomTarget::Kotlin,
                reference: &reference,
                passes: &passes,
                budget: 5_000_000,
                kotlin: Some(dexrs_verify::KotlinVerifyInput {
                    program: &kp,
                    inversions: &empty_invs,
                    stage_added_refs: None,
                }),
                aliases: Some(plan.aliases()),
            });
            let base_accepted: std::collections::BTreeSet<MethodId> = base_verdicts
                .methods
                .iter()
                .filter(|v| matches!(v.verdict, Verdict::Accepted | Verdict::AcceptedCanonical))
                .map(|v| v.method)
                .collect();

            let printed: std::collections::BTreeSet<_> = dexrs_idioms::printed_classes(base_unit)
                .into_iter()
                .collect();
            let tier1_methods: Vec<MethodId> = base_unit
                .classes
                .iter()
                .filter(|c| printed.contains(&c.id))
                .flat_map(|c| c.members.iter())
                .filter_map(|mem| match mem {
                    MemberAst::Method(m)
                        if m.hidden.is_none()
                            && m.tier == Tier::Expression
                            && base_accepted.contains(&m.id) =>
                    {
                        Some(m.id)
                    }
                    _ => None,
                })
                .collect();

            for mid in tier1_methods {
                let mname = program.symbols().method_descriptor(mid);
                for op in MutationOp::ALL {
                    for site_idx in 0..3 {
                        let mut mutated_unit = base_unit.clone();
                        let Some(m_mut) = mutated_unit.method_mut(mid) else {
                            break;
                        };
                        if !apply_mutation(m_mut, op, site_idx, &program) {
                            break;
                        }
                        let entry = counts.entry(op.name()).or_default();
                        entry.0 += 1;
                        let verdicts = verify_unit(&VerifyInput {
                            program: &program,
                            unit: &mutated_unit,
                            target: IdiomTarget::Kotlin,
                            reference: &reference,
                            passes: &passes,
                            budget: 5_000_000,
                            kotlin: Some(dexrs_verify::KotlinVerifyInput {
                                program: &kp,
                                inversions: &empty_invs,
                                stage_added_refs: None,
                            }),
                            aliases: Some(plan.aliases()),
                        });
                        let verdict = verdicts.get(mid).map(|v| &v.verdict);
                        if matches!(verdict, Some(Verdict::Rejected(_))) {
                            entry.1 += 1;
                        } else if matches!(
                            verdict,
                            Some(Verdict::Accepted | Verdict::AcceptedCanonical)
                        ) {
                            if is_known_equivalent_mutant(op, &mname, site_idx) {
                                entry.0 -= 1;
                            } else {
                                if print_surv {
                                    eprintln!(
                                        "=== KOTLIN SURV {fx} {mname} op={} site={site_idx} ===",
                                        op.name(),
                                    );
                                }
                                surviving
                                    .push(format!("{fx} {mname} op={} site={site_idx}", op.name()));
                            }
                        } else {
                            surviving.push(format!(
                                "{fx} {mname} op={} site={site_idx} verdict={verdict:?}",
                                op.name()
                            ));
                        }
                    }
                }
            }
        }
    }

    let mut total_mutants = 0usize;
    let mut total_killed = 0usize;
    for (op_name, (tot, rej)) in &counts {
        total_mutants += tot;
        total_killed += rej;
        eprintln!("kotlin mutation {op_name}: {rej}/{tot} rejected");
    }
    eprintln!(
        "TOTAL kotlin mutation sensitivity: {total_killed}/{total_mutants} rejected, surviving={}",
        surviving.len()
    );
    assert!(
        total_mutants >= 300,
        "expected substantial Kotlin mutant corpus, got {total_mutants}"
    );
    assert!(
        surviving.is_empty(),
        "Kotlin mutants were NOT rejected ({}):\n{}",
        surviving.len(),
        surviving.join("\n")
    );
}
