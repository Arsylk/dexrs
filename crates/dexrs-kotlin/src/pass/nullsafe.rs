//! `docs/KOTLIN.md` §4.13, Safe calls, elvis, `as?`, smart casts:
//! - `safe call` (`a?.f(..)`, `a?.x`, chains `a?.f()?.g()`)
//! - `elvis` (`x ?: d`, including `return`, `throw`, `break`, `continue`)
//! - `as?` (`x instanceof T ? (T) x : null` -> `x as? T`)
//! - `smart cast` (omit redundant `check-cast` and `!!` on stable smart-cast locals)

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ElvisDefault, Expr, ExprKind, JBinOp, JType, JUnOp, KBlock, KLog, KType, LambdaBody, Literal,
    LocalDecl, LocalId, MemberAst, Stmt, UnitAst, WhenCond,
};
use dexrs_idioms::{IdiomTarget, Pass, UnitFacts, walk};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_model::{MethodId, Prim, Program, Subtype, Symbols};
use dexrs_types::Nullability;

use crate::pass::exprs::{
    local_reads_in, local_writes_in, stmt_for_each_child_list_mut, stmt_for_each_expr_mut,
    type_desc,
};
use crate::pass::{KotlinRow, RowScope};
use crate::plan::KotlinPlanned;

struct SafeCallPass;
struct ElvisPass;
struct SafeCastPass;
struct SmartCastPass;

static SAFE_CALL: SafeCallPass = SafeCallPass;
static ELVIS: ElvisPass = ElvisPass;
static SAFE_CAST: SafeCastPass = SafeCastPass;
static SMART_CAST: SmartCastPass = SmartCastPass;

/// This section's rows, in the order of `docs/KOTLIN.md` §4.13's table.
pub(crate) static ROWS: &[KotlinRow] = &[
    KotlinRow::late(&SAFE_CALL, RowScope::Body, "4.13"),
    KotlinRow::late(&ELVIS, RowScope::Body, "4.13"),
    KotlinRow::late(&SAFE_CAST, RowScope::Body, "4.13"),
    KotlinRow::late(&SMART_CAST, RowScope::Body, "4.13"),
];

const MAX_WALK: usize = walk::WALK_DEPTH;

fn kotlin_planned<'a>(facts: &'a UnitFacts<'a>) -> Option<&'a KotlinPlanned> {
    facts
        .plan
        .kotlin()?
        .as_any()
        .downcast_ref::<KotlinPlanned>()
}

fn clear_refusals(log: &mut Vec<(&'static str, KLog)>, pass: &'static str) {
    log.retain(|(p, k)| !(*p == pass && matches!(k, KLog::Refused(_))));
}

fn snapshot_log(tracking: bool, log: &[(&'static str, KLog)]) -> Option<Vec<(&'static str, KLog)>> {
    (tracking && !log.is_empty()).then(|| log.to_vec())
}

fn log_changed(before: Option<&[(&'static str, KLog)]>, after: &[(&'static str, KLog)]) -> bool {
    before.map_or(!after.is_empty(), |prev| prev != after)
}

fn method_name(symbols: &Symbols, m: MethodId) -> Option<&str> {
    symbols.get_string(symbols.get_method(m)?.name)
}

/// Matches `x != null` (`Some((x, true))`) or `x == null` (`Some((x, false))`) for a local `x`.
fn match_local_null_test(e: &Expr) -> Option<(LocalId, bool)> {
    let ExprKind::Binary { op, l, r } = &e.kind else {
        return None;
    };
    let is_ne = match op {
        JBinOp::Ne => true,
        JBinOp::Eq => false,
        _ => return None,
    };
    if matches!(r.kind, ExprKind::Lit(Literal::Null)) {
        walk::as_local(l).map(|x| (x, is_ne))
    } else if matches!(l.kind, ExprKind::Lit(Literal::Null)) {
        walk::as_local(r).map(|x| (x, is_ne))
    } else {
        None
    }
}

/// Unwraps `Box.valueOf(inner)` (e.g. `Integer.valueOf(s.length())`), returning `Some(inner)`.
fn unwrap_box_value_of<'a>(symbols: &Symbols, e: &'a Expr) -> Option<&'a Expr> {
    let ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(m),
        args,
        ..
    } = &e.kind
    else {
        return None;
    };
    let [arg] = args.as_slice() else {
        return None;
    };
    if method_name(symbols, *m) != Some("valueOf") {
        return None;
    }
    let sym = symbols.get_method(*m)?;
    let desc = type_desc(symbols, sym.class)?;
    let proto = symbols.get_proto(sym.proto)?;
    let [p0] = &*proto.params else {
        return None;
    };
    let p_desc = type_desc(symbols, *p0)?;
    let expected_prim = match (desc, p_desc) {
        ("Ljava/lang/Boolean;", "Z") => Prim::Boolean,
        ("Ljava/lang/Byte;", "B") => Prim::Byte,
        ("Ljava/lang/Short;", "S") => Prim::Short,
        ("Ljava/lang/Character;", "C") => Prim::Char,
        ("Ljava/lang/Integer;", "I") => Prim::Int,
        ("Ljava/lang/Long;", "J") => Prim::Long,
        ("Ljava/lang/Float;", "F") => Prim::Float,
        ("Ljava/lang/Double;", "D") => Prim::Double,
        _ => return None,
    };
    (arg.ty == JType::Prim(expected_prim)).then_some(arg)
}

/// Strips a `NotNull` wrapper if present.
fn strip_not_null(e: &Expr) -> &Expr {
    match &e.kind {
        ExprKind::NotNull(inner) => inner,
        _ => e,
    }
}

/// If `access` is a direct member access (`Call`, `KCall`, `ExternCall`, `SynthCall`, `Field`,
/// `PropertyRead`) whose receiver is `local` (optionally wrapped in `NotNull`), returns a clone
/// of `access` with its receiver slot cleared to `None` (the exact invariant `verify_kotlin`
/// requires for `ExprKind::SafeCall`).
fn detach_receiver_for_safe_call(access: &Expr, local: LocalId) -> Option<(Expr, Expr)> {
    let mut cloned = access.clone();
    match &mut cloned.kind {
        ExprKind::Call { recv, kind, .. } | ExprKind::ExternCall { recv, kind, .. }
            if !matches!(kind, InvokeKind::Static | InvokeKind::Super) =>
        {
            let r = recv.as_deref()?;
            if walk::as_local(strip_not_null(r)) != Some(local) {
                return None;
            }
            let recv_expr = strip_not_null(r).clone();
            *recv = None;
            Some((recv_expr, cloned))
        }
        ExprKind::KCall(kc) if !matches!(kc.kind, InvokeKind::Static | InvokeKind::Super) => {
            let r = kc.recv.as_ref()?;
            if walk::as_local(strip_not_null(r)) != Some(local) {
                return None;
            }
            let recv_expr = strip_not_null(r).clone();
            kc.recv = None;
            Some((recv_expr, cloned))
        }
        ExprKind::SynthCall { recv, .. }
        | ExprKind::Field { obj: recv, .. }
        | ExprKind::PropertyRead { recv, .. } => {
            let r = recv.as_deref()?;
            if walk::as_local(strip_not_null(r)) != Some(local) {
                return None;
            }
            let recv_expr = strip_not_null(r).clone();
            *recv = None;
            Some((recv_expr, cloned))
        }
        _ => None,
    }
}

/// Checks if `e` is `a != null ? a.f(..) : null` (or with `Box.valueOf`), returning `SafeCall`.
fn try_build_safe_call(
    symbols: &Symbols,
    cond: &Expr,
    then: &Expr,
    else_: &Expr,
    res_ty: &JType,
    prov: Option<dexrs_ast::Provenance>,
) -> Option<Expr> {
    let (local, is_ne) = match_local_null_test(cond)?;
    let (access_e, null_e) = if is_ne { (then, else_) } else { (else_, then) };
    if !matches!(null_e.kind, ExprKind::Lit(Literal::Null)) {
        return None;
    }
    let unwrapped = unwrap_box_value_of(symbols, access_e).unwrap_or(access_e);
    let (recv_expr, call_without_recv) = detach_receiver_for_safe_call(unwrapped, local)?;
    Some(Expr::new(
        ExprKind::SafeCall {
            recv: Box::new(recv_expr),
            call: Box::new(call_without_recv),
        },
        res_ty.clone(),
        prov,
    ))
}

fn local_has_explicit_type(body_locals: &[LocalDecl], local: LocalId) -> bool {
    body_locals
        .get(local.index())
        .and_then(|d| d.kotlin.as_ref())
        .is_some_and(|k| k.explicit_type)
}

fn rewrite_safe_call_stmts(
    symbols: &Symbols,
    body_locals: &[LocalDecl],
    stmts: &mut Vec<Stmt>,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_expr_mut(s, |e| {
            changed |= rewrite_safe_call_expr(symbols, body_locals, e, fuel, log, depth + 1);
        });
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |= rewrite_safe_call_stmts(symbols, body_locals, list, fuel, log, depth + 1);
        });
    }

    let mut i = 0;
    while i < stmts.len() {
        // Statement form 1: `if (a != null) { a.f(..) }` (single void call, no else).
        if let Some(Stmt::If { cond, then, else_ }) = stmts.get(i) {
            if else_.is_empty() {
                if let (Some((local, true)), [Stmt::Expr(call_e)]) =
                    (match_local_null_test(cond), then.as_slice())
                {
                    if call_e.ty.is_void() {
                        if let Some((recv_expr, call_no_recv)) =
                            detach_receiver_for_safe_call(call_e, local)
                        {
                            let prov = call_e.prov.or(cond.prov);
                            if let Some(slot) = stmts.get_mut(i) {
                                *slot = Stmt::Expr(Expr::new(
                                    ExprKind::SafeCall {
                                        recv: Box::new(recv_expr),
                                        call: Box::new(call_no_recv),
                                    },
                                    JType::VOID,
                                    prov,
                                ));
                            }
                            log.push(("safe call", KLog::Rewrite));
                            changed = true;
                            i += 1;
                            continue;
                        }
                    }
                }
            }
            // Statement form 2: `if (a != null) { r = a.f(..) } else { r = null }` (or inverted).
            if let Some((local, is_ne)) = match_local_null_test(cond) {
                let (val_br, null_br) = if is_ne { (then, else_) } else { (else_, then) };
                if let (
                    [
                        Stmt::Expr(Expr {
                            kind:
                                ExprKind::Assign {
                                    target: t1,
                                    op: None,
                                    value: v1,
                                },
                            ..
                        }),
                    ],
                    [
                        Stmt::Expr(Expr {
                            kind:
                                ExprKind::Assign {
                                    target: t2,
                                    op: None,
                                    value: v2,
                                },
                            ..
                        }),
                    ],
                ) = (val_br.as_slice(), null_br.as_slice())
                {
                    if walk::as_local(t1).is_some()
                        && walk::as_local(t1) == walk::as_local(t2)
                        && matches!(v2.kind, ExprKind::Lit(Literal::Null))
                    {
                        let unwrapped = unwrap_box_value_of(symbols, v1).unwrap_or(v1);
                        if let Some((recv_expr, call_no_recv)) =
                            detach_receiver_for_safe_call(unwrapped, local)
                        {
                            let target_owned = (**t1).clone();
                            let assign_ty = target_owned.ty.clone();
                            let prov = v1.prov.or(cond.prov);
                            if let Some(slot) = stmts.get_mut(i) {
                                *slot = Stmt::Expr(Expr::synth(
                                    ExprKind::Assign {
                                        target: Box::new(target_owned),
                                        op: None,
                                        value: Box::new(Expr::new(
                                            ExprKind::SafeCall {
                                                recv: Box::new(recv_expr),
                                                call: Box::new(call_no_recv),
                                            },
                                            assign_ty.clone(),
                                            prov,
                                        )),
                                    },
                                    assign_ty,
                                ));
                            }
                            log.push(("safe call", KLog::Rewrite));
                            changed = true;
                            i += 1;
                            continue;
                        }
                    }
                }
            }
        }

        // Chaining: `val t = a?.f();` followed immediately by a statement whose `SafeCall`
        // receiver is `t` (and `t` is used nowhere else in the rest of the block!).
        if i + 1 < stmts.len() {
            if let Some(Stmt::Declare {
                local: tmp,
                init: Some(init),
            }) = stmts.get(i)
            {
                let tmp = *tmp;
                if matches!(init.kind, ExprKind::SafeCall { .. })
                    && !local_has_explicit_type(body_locals, tmp)
                    && stmts
                        .get(i + 1)
                        .is_some_and(|next| stmt_has_safe_call_chain_target(next, tmp))
                {
                    if fuel.consume(1).is_err() {
                        return changed;
                    }
                    let uses_next = stmts
                        .get(i + 1)
                        .map_or(0, |s| local_reads_in(std::slice::from_ref(s), tmp));
                    let uses_later = local_reads_in(stmts.get(i + 2..).unwrap_or(&[]), tmp);
                    let writes_later = local_writes_in(stmts.get(i + 1..).unwrap_or(&[]), tmp);
                    if uses_next == 1 && uses_later == 0 && writes_later == 0 {
                        let init_clone = init.clone();
                        if stmts.get_mut(i + 1).is_some_and(|next| {
                            inline_safe_call_chain_in_stmt(next, tmp, &init_clone)
                        }) {
                            stmts.remove(i);
                            log.push(("safe call", KLog::Rewrite));
                            changed = true;
                            continue;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    changed
}

fn stmt_has_safe_call_chain_target(stmt: &Stmt, tmp: LocalId) -> bool {
    let (Stmt::Declare { init: Some(e), .. } | Stmt::Return(Some(e)) | Stmt::Expr(e)) = stmt else {
        return false;
    };
    let mut cur = e;
    for _ in 0..MAX_WALK {
        match &cur.kind {
            ExprKind::SafeCall { recv, .. } => {
                if walk::as_local(recv) == Some(tmp) {
                    return true;
                }
                cur = recv;
            }
            ExprKind::Assign {
                target,
                op: None,
                value,
            } if matches!(target.kind, ExprKind::Local(_)) => {
                cur = value;
            }
            _ => return false,
        }
    }
    false
}

fn inline_safe_call_chain_in_stmt(stmt: &mut Stmt, tmp: LocalId, replacement: &Expr) -> bool {
    match stmt {
        Stmt::Declare { init: Some(e), .. } | Stmt::Return(Some(e)) | Stmt::Expr(e) => {
            inline_safe_call_chain_in_expr(e, tmp, replacement)
        }
        _ => false,
    }
}

fn inline_safe_call_chain_in_expr(mut e: &mut Expr, tmp: LocalId, replacement: &Expr) -> bool {
    for _ in 0..MAX_WALK {
        match &mut e.kind {
            ExprKind::SafeCall { recv, .. } => {
                if walk::as_local(recv) == Some(tmp) {
                    **recv = replacement.clone();
                    return true;
                }
                e = recv;
            }
            ExprKind::Assign {
                target,
                op: None,
                value,
            } if matches!(target.kind, ExprKind::Local(_)) => {
                e = value;
            }
            _ => return false,
        }
    }
    false
}

fn rewrite_safe_call_expr(
    symbols: &Symbols,
    body_locals: &[LocalDecl],
    e: &mut Expr,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;
    e.for_each_child_mut(|c| {
        changed |= rewrite_safe_call_expr(symbols, body_locals, c, fuel, log, depth + 1);
    });
    e.for_each_block_mut(|b| {
        changed |=
            rewrite_safe_call_stmts(symbols, body_locals, &mut b.stmts, fuel, log, depth + 1);
        if let Some(v) = &mut b.value {
            changed |= rewrite_safe_call_expr(symbols, body_locals, v, fuel, log, depth + 1);
        }
    });
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &mut e.kind
    {
        changed |= rewrite_safe_call_stmts(symbols, body_locals, stmts, fuel, log, depth + 1);
    }

    if let ExprKind::Cond { c, t, e: f } = &e.kind {
        if let Some(sc) = try_build_safe_call(symbols, c, t, f, &e.ty, e.prov) {
            *e = sc;
            log.push(("safe call", KLog::Rewrite));
            return true;
        }
    }
    changed
}

impl Pass for SafeCallPass {
    fn name(&self) -> &'static str {
        "safe call"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        Self::run_inner(unit, facts, fuel, None)
    }

    fn run_tracking(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
    ) -> Option<(bool, Vec<dexrs_model::MethodId>)> {
        let mut methods = Vec::new();
        let changed = Self::run_inner(unit, facts, fuel, Some(&mut methods));
        Some((changed, methods))
    }
}

impl SafeCallPass {
    fn run_inner(
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        mut tracked: Option<&mut Vec<dexrs_model::MethodId>>,
    ) -> bool {
        let symbols = facts.symbols();
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                let log_before = snapshot_log(tracked.is_some(), &m.kotlin_log);
                let m_changed = rewrite_safe_call_stmts(
                    symbols,
                    &m.body.locals,
                    &mut m.body.stmts,
                    fuel,
                    &mut m.kotlin_log,
                    0,
                );
                if m_changed {
                    changed = true;
                }
                if let Some(t) = tracked.as_deref_mut() {
                    if m_changed || log_changed(log_before.as_deref(), &m.kotlin_log) {
                        t.push(m.id);
                    }
                }
            }
        }
        changed
    }
}

// ============================================================================
// Row 2: `elvis` (`x ?: d`, including `return`, `throw`, `break`, `continue`)
// ============================================================================

/// Whether `e`'s Kotlin type is provably `NotNull` (used to enforce §4.13's rule that
/// `if (a != null) a.f() else d` -> `a?.f() ?: d` is refused when `a.f()` may return `null`).
fn expr_is_provably_not_null(
    program: &Program<'_>,
    planned: Option<&KotlinPlanned>,
    e: &Expr,
) -> bool {
    if e.ty.is_primitive() {
        return true;
    }
    match &e.kind {
        ExprKind::Lit(Literal::Str(_))
        | ExprKind::New { .. }
        | ExprKind::NewArray { .. }
        | ExprKind::ArrayLit(_)
        | ExprKind::StringTemplate(_)
        | ExprKind::This
        | ExprKind::OuterThis(_)
        | ExprKind::NotNull(_)
        | ExprKind::ObjectRef(_) => true,
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            ..
        } => planned
            .and_then(|kp| kp.program.kotlin_decl(program, *m))
            .is_some_and(|d| d.ret.nullability == Nullability::NotNull && !d.ret.flexible),
        ExprKind::KCall(kc) => planned
            .and_then(|kp| kp.program.kotlin_decl(program, kc.target))
            .is_some_and(|d| d.ret.nullability == Nullability::NotNull && !d.ret.flexible),
        ExprKind::Field { field, .. } => planned
            .and_then(|kp| kp.program.kotlin_slot(program, *field))
            .is_some_and(|s| s.nullability == Nullability::NotNull && !s.flexible),
        _ => false,
    }
}

struct ElvisEnv<'a> {
    program: &'a Program<'a>,
    planned: Option<&'a KotlinPlanned>,
    symbols: &'a Symbols,
    body_locals: &'a [LocalDecl],
    reassigned: &'a BTreeSet<LocalId>,
    reassigned_truncated: bool,
}

/// Checks if `cond` + `then` + `else_` is `x != null ? x : d` -> `x ?: d`, OR
/// `a != null ? a.f() : d` -> `a?.f() ?: d` (only if `a.f()` is provably non-null!).
fn try_build_elvis(
    env: &ElvisEnv<'_>,
    cond: &Expr,
    then: &Expr,
    else_: &Expr,
    res_ty: &JType,
    prov: Option<dexrs_ast::Provenance>,
    log: &mut Vec<(&'static str, KLog)>,
) -> Option<Expr> {
    let (local, is_ne) = match_local_null_test(cond)?;
    let (non_null_e, default_e) = if is_ne { (then, else_) } else { (else_, then) };

    // Case 1: Direct `x != null ? x : d`.
    if walk::as_local(strip_not_null(non_null_e)) == Some(local) {
        let val_expr = strip_not_null(non_null_e).clone();
        if val_expr.ty.is_primitive() {
            return None;
        }
        return Some(Expr::new(
            ExprKind::Elvis {
                value: Box::new(val_expr),
                default: Box::new(ElvisDefault::Expr(default_e.clone())),
            },
            res_ty.clone(),
            prov,
        ));
    }

    // Case 2: Safe-call + elvis `a != null ? a.f() : d` -> `a?.f() ?: d` ONLY if `a.f()` is
    // provably non-null (§4.13: refused when last call may return null!).
    let unwrapped = unwrap_box_value_of(env.symbols, non_null_e).unwrap_or(non_null_e);
    if let Some((recv_expr, call_no_recv)) = detach_receiver_for_safe_call(unwrapped, local) {
        if !expr_is_provably_not_null(env.program, env.planned, unwrapped) {
            log.push((
                "elvis",
                KLog::Refused("nullable last call not tested".into()),
            ));
            return None;
        }
        let sc_ty = non_null_e.ty.clone();
        let safe_call = Expr::new(
            ExprKind::SafeCall {
                recv: Box::new(recv_expr),
                call: Box::new(call_no_recv),
            },
            sc_ty,
            non_null_e.prov,
        );
        return Some(Expr::new(
            ExprKind::Elvis {
                value: Box::new(safe_call),
                default: Box::new(ElvisDefault::Expr(default_e.clone())),
            },
            res_ty.clone(),
            prov,
        ));
    }

    None
}

#[derive(Clone, Copy)]
struct ElvisCtx {
    loop_depth: u32,
    in_compose_key: bool,
    in_lambda: bool,
}

fn rewrite_elvis_stmts(
    env: &ElvisEnv<'_>,
    stmts: &mut Vec<Stmt>,
    ctx: ElvisCtx,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_expr_mut(s, |e| {
            changed |= rewrite_elvis_expr(env, e, ctx, fuel, log, depth + 1);
        });
        let child_ctx = match s {
            Stmt::While { .. }
            | Stmt::DoWhile { .. }
            | Stmt::For { .. }
            | Stmt::ForEach { .. }
            | Stmt::ForIn { .. } => ElvisCtx {
                loop_depth: ctx.loop_depth + 1,
                ..ctx
            },
            Stmt::ComposeKey { .. } => ElvisCtx {
                in_compose_key: true,
                ..ctx
            },
            _ => ctx,
        };
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |= rewrite_elvis_stmts(env, list, child_ctx, fuel, log, depth + 1);
        });
    }

    let mut i = 0;
    while i < stmts.len() {
        // Statement form 1: `val x = expr; if (x == null) { return/throw/break/continue }`
        // -> `val x = expr ?: return/throw/break/continue` (when `expr` has reference type,
        // is not `null`, `x` is never reassigned anywhere in the method, and `x` is not read
        // inside the default expression).
        if i + 1 < stmts.len() {
            if let (
                Some(Stmt::Declare {
                    local: x,
                    init: Some(init),
                }),
                Some(Stmt::If { cond, then, else_ }),
            ) = (stmts.get(i), stmts.get(i + 1))
            {
                if else_.is_empty()
                    && !init.ty.is_primitive()
                    && !matches!(init.kind, ExprKind::Lit(Literal::Null))
                    && !env.reassigned_truncated
                    && !env.reassigned.contains(x)
                    && match_local_null_test(cond) == Some((*x, false))
                {
                    let default_opt: Option<ElvisDefault> = match then.as_slice() {
                        [Stmt::Return(opt)] if !ctx.in_compose_key && !ctx.in_lambda => {
                            let uses_x = opt.is_some() && local_reads_in(then, *x) > 0;
                            (!uses_x).then(|| ElvisDefault::Return(opt.clone()))
                        }
                        [Stmt::Throw(t)] => {
                            let uses_x = local_reads_in(then, *x) > 0;
                            (!uses_x).then(|| ElvisDefault::Throw(t.clone()))
                        }
                        [Stmt::Break(lbl)]
                            if !ctx.in_compose_key && (lbl.is_none() && ctx.loop_depth > 0) =>
                        {
                            Some(ElvisDefault::Break(*lbl))
                        }
                        [Stmt::Continue(lbl)]
                            if !ctx.in_compose_key && (lbl.is_none() && ctx.loop_depth > 0) =>
                        {
                            Some(ElvisDefault::Continue(*lbl))
                        }
                        _ => None,
                    };
                    if let Some(def) = default_opt {
                        let prov = cond.prov;
                        if let Some(Stmt::Declare {
                            init: Some(init_mut),
                            ..
                        }) = stmts.get_mut(i)
                        {
                            let orig =
                                std::mem::replace(init_mut, Expr::lit(Literal::Null, JType::Null));
                            let ty = orig.ty.clone();
                            *init_mut = Expr::new(
                                ExprKind::Elvis {
                                    value: Box::new(orig),
                                    default: Box::new(def),
                                },
                                ty,
                                prov,
                            );
                        }
                        stmts.remove(i + 1);
                        log.push(("elvis", KLog::Rewrite));
                        changed = true;
                        continue;
                    }
                }
            }
        }

        // Statement form 2: `if (x != null) { return x } else { return d }` -> `return x ?: d`
        // or `if (x != null) { r = x } else { r = d }` -> `r = x ?: d`.
        if let Some(Stmt::If { cond, then, else_ }) = stmts.get(i) {
            if let Some((local, is_ne)) = match_local_null_test(cond) {
                let (nn_br, def_br) = if is_ne { (then, else_) } else { (else_, then) };
                if let ([Stmt::Return(Some(r1))], [Stmt::Return(Some(r2))]) =
                    (nn_br.as_slice(), def_br.as_slice())
                {
                    if walk::as_local(strip_not_null(r1)) == Some(local) && !r1.ty.is_primitive() {
                        let val_expr = strip_not_null(r1).clone();
                        let def_expr = r2.clone();
                        let ty = r1.ty.clone();
                        let prov = cond.prov;
                        if let Some(slot) = stmts.get_mut(i) {
                            *slot = Stmt::Return(Some(Expr::new(
                                ExprKind::Elvis {
                                    value: Box::new(val_expr),
                                    default: Box::new(ElvisDefault::Expr(def_expr)),
                                },
                                ty,
                                prov,
                            )));
                        }
                        log.push(("elvis", KLog::Rewrite));
                        changed = true;
                        i += 1;
                        continue;
                    }
                }
                if let (
                    [
                        Stmt::Expr(Expr {
                            kind:
                                ExprKind::Assign {
                                    target: t1,
                                    op: None,
                                    value: v1,
                                },
                            ..
                        }),
                    ],
                    [
                        Stmt::Expr(Expr {
                            kind:
                                ExprKind::Assign {
                                    target: t2,
                                    op: None,
                                    value: v2,
                                },
                            ..
                        }),
                    ],
                ) = (nn_br.as_slice(), def_br.as_slice())
                {
                    if walk::as_local(t1).is_some()
                        && walk::as_local(t1) == walk::as_local(t2)
                        && walk::as_local(strip_not_null(v1)) == Some(local)
                        && !v1.ty.is_primitive()
                    {
                        let target_owned = (**t1).clone();
                        let assign_ty = target_owned.ty.clone();
                        let val_expr = strip_not_null(v1).clone();
                        let def_expr = (**v2).clone();
                        let prov = cond.prov;
                        if let Some(slot) = stmts.get_mut(i) {
                            *slot = Stmt::Expr(Expr::synth(
                                ExprKind::Assign {
                                    target: Box::new(target_owned),
                                    op: None,
                                    value: Box::new(Expr::new(
                                        ExprKind::Elvis {
                                            value: Box::new(val_expr),
                                            default: Box::new(ElvisDefault::Expr(def_expr)),
                                        },
                                        assign_ty.clone(),
                                        prov,
                                    )),
                                },
                                assign_ty,
                            ));
                        }
                        log.push(("elvis", KLog::Rewrite));
                        changed = true;
                        i += 1;
                        continue;
                    }
                }
            }
        }

        // Single-use temp inlining into `Elvis`: `val t = expr; ... t ?: d` -> `expr ?: d`
        // (e.g. `val t = a?.f(); return t ?: d` -> `return a?.f() ?: d`!).
        // Check O(1) whether `stmts[i + 1]` actually has an Elvis LHS referencing `tmp` before
        // scanning the tail, and never inline a local with `explicit_type: true` (expression check).
        if i + 1 < stmts.len() {
            if let Some(Stmt::Declare {
                local: tmp,
                init: Some(init),
            }) = stmts.get(i)
            {
                let tmp = *tmp;
                if !init.ty.is_primitive()
                    && !local_has_explicit_type(env.body_locals, tmp)
                    && stmts
                        .get(i + 1)
                        .is_some_and(|next| stmt_has_elvis_lhs(next, tmp))
                {
                    if fuel.consume(1).is_err() {
                        return changed;
                    }
                    let uses_next = stmts
                        .get(i + 1)
                        .map_or(0, |s| local_reads_in(std::slice::from_ref(s), tmp));
                    let uses_later = local_reads_in(stmts.get(i + 2..).unwrap_or(&[]), tmp);
                    let writes_later = local_writes_in(stmts.get(i + 1..).unwrap_or(&[]), tmp);
                    if uses_next == 1 && uses_later == 0 && writes_later == 0 {
                        let init_clone = init.clone();
                        if stmts
                            .get_mut(i + 1)
                            .is_some_and(|next| inline_elvis_lhs_in_stmt(next, tmp, &init_clone))
                        {
                            stmts.remove(i);
                            log.push(("elvis", KLog::Rewrite));
                            changed = true;
                            continue;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    changed
}

fn stmt_has_elvis_lhs(stmt: &Stmt, tmp: LocalId) -> bool {
    let (Stmt::Declare { init: Some(e), .. } | Stmt::Return(Some(e)) | Stmt::Expr(e)) = stmt else {
        return false;
    };
    let mut cur = e;
    for _ in 0..MAX_WALK {
        match &cur.kind {
            ExprKind::Elvis { value, .. } => {
                if walk::as_local(value) == Some(tmp) {
                    return true;
                }
                cur = value;
            }
            ExprKind::Assign {
                target,
                op: None,
                value,
            } if matches!(target.kind, ExprKind::Local(_)) => {
                cur = value;
            }
            _ => return false,
        }
    }
    false
}

fn inline_elvis_lhs_in_stmt(stmt: &mut Stmt, tmp: LocalId, replacement: &Expr) -> bool {
    match stmt {
        Stmt::Declare { init: Some(e), .. } | Stmt::Return(Some(e)) | Stmt::Expr(e) => {
            inline_elvis_lhs_in_expr(e, tmp, replacement)
        }
        _ => false,
    }
}

fn inline_elvis_lhs_in_expr(mut e: &mut Expr, tmp: LocalId, replacement: &Expr) -> bool {
    for _ in 0..MAX_WALK {
        match &mut e.kind {
            ExprKind::Elvis { value, .. } => {
                if walk::as_local(value) == Some(tmp) {
                    **value = replacement.clone();
                    return true;
                }
                e = value;
            }
            ExprKind::Assign {
                target,
                op: None,
                value,
            } if matches!(target.kind, ExprKind::Local(_)) => {
                e = value;
            }
            _ => return false,
        }
    }
    false
}

fn rewrite_elvis_expr(
    env: &ElvisEnv<'_>,
    e: &mut Expr,
    ctx: ElvisCtx,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;
    e.for_each_child_mut(|c| {
        changed |= rewrite_elvis_expr(env, c, ctx, fuel, log, depth + 1);
    });
    let block_ctx = match &e.kind {
        ExprKind::KLambda(_) => ElvisCtx {
            loop_depth: 0,
            in_compose_key: false,
            in_lambda: true,
        },
        ExprKind::Remember { .. } => ElvisCtx {
            loop_depth: 0,
            in_compose_key: false,
            in_lambda: ctx.in_lambda,
        },
        _ => ctx,
    };
    e.for_each_block_mut(|b| {
        changed |= rewrite_elvis_stmts(env, &mut b.stmts, block_ctx, fuel, log, depth + 1);
        if let Some(v) = &mut b.value {
            changed |= rewrite_elvis_expr(env, v, block_ctx, fuel, log, depth + 1);
        }
    });
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &mut e.kind
    {
        let lam_ctx = ElvisCtx {
            loop_depth: 0,
            in_compose_key: false,
            in_lambda: true,
        };
        changed |= rewrite_elvis_stmts(env, stmts, lam_ctx, fuel, log, depth + 1);
    }

    if let ExprKind::Cond { c, t, e: f } = &e.kind {
        if let Some(elvis) = try_build_elvis(env, c, t, f, &e.ty, e.prov, log) {
            *e = elvis;
            log.push(("elvis", KLog::Rewrite));
            return true;
        }
    }
    changed
}

impl Pass for ElvisPass {
    fn name(&self) -> &'static str {
        "elvis"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        Self::run_inner(unit, facts, fuel, None)
    }

    fn run_tracking(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
    ) -> Option<(bool, Vec<dexrs_model::MethodId>)> {
        let mut methods = Vec::new();
        let changed = Self::run_inner(unit, facts, fuel, Some(&mut methods));
        Some((changed, methods))
    }
}

impl ElvisPass {
    fn run_inner(
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        mut tracked: Option<&mut Vec<dexrs_model::MethodId>>,
    ) -> bool {
        let planned = kotlin_planned(facts);
        let symbols = facts.symbols();
        let mut changed = false;
        let ctx = ElvisCtx {
            loop_depth: 0,
            in_compose_key: false,
            in_lambda: false,
        };
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                let log_before = snapshot_log(tracked.is_some(), &m.kotlin_log);
                clear_refusals(&mut m.kotlin_log, "elvis");
                let (reassigned, _, reassigned_truncated) =
                    collect_mutated_locals(&m.body.stmts, fuel);
                let env = ElvisEnv {
                    program: facts.program,
                    planned,
                    symbols,
                    body_locals: &m.body.locals,
                    reassigned: &reassigned,
                    reassigned_truncated,
                };
                let m_changed =
                    rewrite_elvis_stmts(&env, &mut m.body.stmts, ctx, fuel, &mut m.kotlin_log, 0);
                if m_changed {
                    changed = true;
                }
                if let Some(t) = tracked.as_deref_mut() {
                    if m_changed || log_changed(log_before.as_deref(), &m.kotlin_log) {
                        t.push(m.id);
                    }
                }
            }
        }
        changed
    }
}

// ============================================================================
// Row 3: `as?` (`x instanceof T ? (T) x : null`)
// ============================================================================

/// Matches `x is T` (`Some((x, T, false))`) or `!(x is T)` (`Some((x, T, true))`).
fn match_local_instanceof(e: &Expr) -> Option<(LocalId, &JType, bool)> {
    match &e.kind {
        ExprKind::InstanceOf { e: inner, ty } if !ty.is_primitive() => {
            walk::as_local(inner).map(|x| (x, ty, false))
        }
        ExprKind::Unary {
            op: JUnOp::Not,
            e: inner,
        } => {
            if let ExprKind::InstanceOf { e: x, ty } = &inner.kind {
                if !ty.is_primitive() {
                    return walk::as_local(x).map(|l| (l, ty, true));
                }
            }
            None
        }
        _ => None,
    }
}

/// Checks whether `e` is `(T) x` (possibly wrapped in `NotNull`), returning `true` when `e` casts
/// `local` to `expected_ty` (or is already `local` of type `expected_ty`).
fn is_cast_of_local_to(e: &Expr, local: LocalId, expected_ty: &JType) -> bool {
    let e = strip_not_null(e);
    match &e.kind {
        ExprKind::Cast { ty, e: inner } => {
            ty == expected_ty && walk::as_local(strip_not_null(inner)) == Some(local)
        }
        ExprKind::Local(l) => *l == local && &e.ty == expected_ty,
        _ => false,
    }
}

fn try_build_safe_cast(
    cond: &Expr,
    then: &Expr,
    else_: &Expr,
    prov: Option<dexrs_ast::Provenance>,
) -> Option<Expr> {
    let (local, ty, negated) = match_local_instanceof(cond)?;
    let (cast_e, null_e) = if negated {
        (else_, then)
    } else {
        (then, else_)
    };
    if !matches!(null_e.kind, ExprKind::Lit(Literal::Null)) {
        return None;
    }
    if !is_cast_of_local_to(cast_e, local, ty) {
        return None;
    }
    let subj_ty = match &cond.kind {
        ExprKind::InstanceOf { e, .. } => e.ty.clone(),
        ExprKind::Unary { e, .. } => match &e.kind {
            ExprKind::InstanceOf { e: inner, .. } => inner.ty.clone(),
            _ => JType::Null,
        },
        _ => JType::Null,
    };
    Some(Expr::new(
        ExprKind::SafeCast {
            e: Box::new(Expr::local(local, subj_ty)),
            ty: Box::new(KType::not_null(ty.clone())),
        },
        ty.clone(),
        prov,
    ))
}

fn rewrite_safe_cast_stmts(
    stmts: &mut [Stmt],
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_expr_mut(s, |e| {
            changed |= rewrite_safe_cast_expr(e, fuel, log, depth + 1);
        });
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |= rewrite_safe_cast_stmts(list, fuel, log, depth + 1);
        });
    }

    for s in stmts.iter_mut() {
        let Stmt::If { cond, then, else_ } = s else {
            continue;
        };
        let Some((local, ty, negated)) = match_local_instanceof(cond) else {
            continue;
        };
        let ty = ty.clone();
        let (cast_br, null_br) = if negated {
            (else_, then)
        } else {
            (then, else_)
        };
        let subj_ty = match &cond.kind {
            ExprKind::InstanceOf { e, .. } => e.ty.clone(),
            ExprKind::Unary { e, .. } => match &e.kind {
                ExprKind::InstanceOf { e: inner, .. } => inner.ty.clone(),
                _ => JType::Null,
            },
            _ => JType::Null,
        };
        if let ([Stmt::Return(Some(r1))], [Stmt::Return(Some(r2))]) =
            (cast_br.as_slice(), null_br.as_slice())
        {
            if is_cast_of_local_to(r1, local, &ty)
                && matches!(r2.kind, ExprKind::Lit(Literal::Null))
            {
                let prov = cond.prov;
                *s = Stmt::Return(Some(Expr::new(
                    ExprKind::SafeCast {
                        e: Box::new(Expr::local(local, subj_ty)),
                        ty: Box::new(KType::not_null(ty.clone())),
                    },
                    ty,
                    prov,
                )));
                log.push(("as?", KLog::Rewrite));
                changed = true;
                continue;
            }
        }
        if let (
            [
                Stmt::Expr(Expr {
                    kind:
                        ExprKind::Assign {
                            target: t1,
                            op: None,
                            value: v1,
                        },
                    ..
                }),
            ],
            [
                Stmt::Expr(Expr {
                    kind:
                        ExprKind::Assign {
                            target: t2,
                            op: None,
                            value: v2,
                        },
                    ..
                }),
            ],
        ) = (cast_br.as_slice(), null_br.as_slice())
        {
            if walk::as_local(t1).is_some()
                && walk::as_local(t1) == walk::as_local(t2)
                && is_cast_of_local_to(v1, local, &ty)
                && matches!(v2.kind, ExprKind::Lit(Literal::Null))
            {
                let target_owned = (**t1).clone();
                let assign_ty = target_owned.ty.clone();
                let prov = cond.prov;
                *s = Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(target_owned),
                        op: None,
                        value: Box::new(Expr::new(
                            ExprKind::SafeCast {
                                e: Box::new(Expr::local(local, subj_ty)),
                                ty: Box::new(KType::not_null(ty.clone())),
                            },
                            ty,
                            prov,
                        )),
                    },
                    assign_ty,
                ));
                log.push(("as?", KLog::Rewrite));
                changed = true;
            }
        }
    }
    changed
}

fn rewrite_safe_cast_expr(
    e: &mut Expr,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;
    e.for_each_child_mut(|c| {
        changed |= rewrite_safe_cast_expr(c, fuel, log, depth + 1);
    });
    e.for_each_block_mut(|b| {
        changed |= rewrite_safe_cast_stmts(&mut b.stmts, fuel, log, depth + 1);
        if let Some(v) = &mut b.value {
            changed |= rewrite_safe_cast_expr(v, fuel, log, depth + 1);
        }
    });
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &mut e.kind
    {
        changed |= rewrite_safe_cast_stmts(stmts, fuel, log, depth + 1);
    }

    if let ExprKind::Cond { c, t, e: f } = &e.kind {
        if let Some(sc) = try_build_safe_cast(c, t, f, e.prov) {
            *e = sc;
            log.push(("as?", KLog::Rewrite));
            return true;
        }
    }
    changed
}

impl Pass for SafeCastPass {
    fn name(&self) -> &'static str {
        "as?"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, _facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                changed |= rewrite_safe_cast_stmts(&mut m.body.stmts, fuel, &mut m.kotlin_log, 0);
            }
        }
        changed
    }
}

// ============================================================================
// Row 4: `smart cast` (omit redundant casts & `!!` on stable smart-cast locals)
// ============================================================================

#[derive(Clone, Debug)]
struct SmartFact {
    not_null: bool,
    narrowed: Vec<JType>,
}

impl SmartFact {
    fn not_null_only() -> Self {
        Self {
            not_null: true,
            narrowed: Vec::new(),
        }
    }

    fn narrow(ty: JType) -> Self {
        Self {
            not_null: true,
            narrowed: vec![ty],
        }
    }

    fn merge_with(&mut self, other: &Self) {
        self.not_null |= other.not_null;
        for t in &other.narrowed {
            if !self.narrowed.contains(t) {
                self.narrowed.push(t.clone());
            }
        }
    }
}

/// Collects locals mutated inside any lambda or written anywhere in `stmts`, bounded by
/// `MAX_WALK` and `fuel`. Returns `(all_written, lambda_written, truncated)`.
fn collect_mutated_locals(
    stmts: &[Stmt],
    fuel: &mut Fuel,
) -> (BTreeSet<LocalId>, BTreeSet<LocalId>, bool) {
    fn walk_stmts(
        stmts: &[Stmt],
        in_lambda: bool,
        all: &mut BTreeSet<LocalId>,
        lam: &mut BTreeSet<LocalId>,
        truncated: &mut bool,
        fuel: &mut Fuel,
        depth: usize,
    ) {
        if depth >= MAX_WALK {
            *truncated = true;
            return;
        }
        for s in stmts {
            if fuel.consume(1).is_err() {
                *truncated = true;
                return;
            }
            walk::stmt_parts(s, &mut |part| match part {
                walk::Part::Expr(e) => {
                    walk_expr(e, in_lambda, all, lam, truncated, fuel, depth + 1);
                }
                walk::Part::Stmts(list) => {
                    walk_stmts(list, in_lambda, all, lam, truncated, fuel, depth + 1);
                }
            });
        }
    }

    fn walk_expr(
        e: &Expr,
        in_lambda: bool,
        all: &mut BTreeSet<LocalId>,
        lam: &mut BTreeSet<LocalId>,
        truncated: &mut bool,
        fuel: &mut Fuel,
        depth: usize,
    ) {
        if depth >= MAX_WALK || fuel.consume(1).is_err() {
            *truncated = true;
            return;
        }
        match &e.kind {
            ExprKind::Assign { target, .. } => {
                if let Some(l) = walk::as_local(target) {
                    all.insert(l);
                    if in_lambda {
                        lam.insert(l);
                    }
                }
            }
            ExprKind::Unary { op, e: inner } if op.is_increment() => {
                if let Some(l) = walk::as_local(inner) {
                    all.insert(l);
                    if in_lambda {
                        lam.insert(l);
                    }
                }
            }
            _ => {}
        }
        let child_in_lam =
            in_lambda || matches!(e.kind, ExprKind::Lambda { .. } | ExprKind::KLambda(_));
        walk::expr_parts(e, &mut |part| match part {
            walk::Part::Expr(c) => {
                walk_expr(c, child_in_lam, all, lam, truncated, fuel, depth + 1);
            }
            walk::Part::Stmts(list) => {
                walk_stmts(list, child_in_lam, all, lam, truncated, fuel, depth + 1);
            }
        });
    }

    let mut all_written = BTreeSet::new();
    let mut lambda_written = BTreeSet::new();
    let mut truncated = false;
    walk_stmts(
        stmts,
        false,
        &mut all_written,
        &mut lambda_written,
        &mut truncated,
        fuel,
        0,
    );
    (all_written, lambda_written, truncated)
}

type SmartFactPair = (Vec<(LocalId, SmartFact)>, Vec<(LocalId, SmartFact)>);

/// Extracts `(true_facts, false_facts)` implied by boolean condition `cond`.
fn cond_smart_facts(cond: &Expr, depth: usize) -> SmartFactPair {
    if depth >= 16 {
        return (Vec::new(), Vec::new());
    }
    match &cond.kind {
        ExprKind::InstanceOf { e, ty } if !ty.is_primitive() => {
            if let Some(l) = walk::as_local(e) {
                return (vec![(l, SmartFact::narrow(ty.clone()))], Vec::new());
            }
        }
        ExprKind::Binary {
            op: JBinOp::Ne,
            l,
            r,
        } => {
            if matches!(r.kind, ExprKind::Lit(Literal::Null)) {
                if let Some(x) = walk::as_local(l) {
                    return (vec![(x, SmartFact::not_null_only())], Vec::new());
                }
            } else if matches!(l.kind, ExprKind::Lit(Literal::Null)) {
                if let Some(x) = walk::as_local(r) {
                    return (vec![(x, SmartFact::not_null_only())], Vec::new());
                }
            }
        }
        ExprKind::Binary {
            op: JBinOp::Eq,
            l,
            r,
        } => {
            if matches!(r.kind, ExprKind::Lit(Literal::Null)) {
                if let Some(x) = walk::as_local(l) {
                    return (Vec::new(), vec![(x, SmartFact::not_null_only())]);
                }
            } else if matches!(l.kind, ExprKind::Lit(Literal::Null)) {
                if let Some(x) = walk::as_local(r) {
                    return (Vec::new(), vec![(x, SmartFact::not_null_only())]);
                }
            }
        }
        ExprKind::Unary {
            op: JUnOp::Not,
            e: inner,
        } => {
            let (t, f) = cond_smart_facts(inner, depth + 1);
            return (f, t);
        }
        ExprKind::Binary {
            op: JBinOp::CondAnd,
            l,
            r,
        } => {
            let (mut lt, _) = cond_smart_facts(l, depth + 1);
            let (rt, _) = cond_smart_facts(r, depth + 1);
            lt.extend(rt);
            return (lt, Vec::new());
        }
        ExprKind::Binary {
            op: JBinOp::CondOr,
            l,
            r,
        } => {
            let (_, mut lf) = cond_smart_facts(l, depth + 1);
            let (_, rf) = cond_smart_facts(r, depth + 1);
            lf.extend(rf);
            return (Vec::new(), lf);
        }
        _ => {}
    }
    (Vec::new(), Vec::new())
}

fn stmts_always_diverge(stmts: &[Stmt]) -> bool {
    matches!(
        stmts.last(),
        Some(Stmt::Return(_) | Stmt::Throw(_) | Stmt::Break(_) | Stmt::Continue(_))
    )
}

fn add_facts(env: &mut BTreeMap<LocalId, SmartFact>, facts: &[(LocalId, SmartFact)]) {
    for (l, f) in facts {
        env.entry(*l)
            .and_modify(|e| e.merge_with(f))
            .or_insert_with(|| f.clone());
    }
}

fn jtype_is_subtype_of(program: &Program<'_>, sub: &JType, sup: &JType) -> bool {
    if sub == sup {
        return true;
    }
    match (sub, sup) {
        (JType::Class { ty: a, .. }, JType::Class { ty: b, .. }) => {
            program.is_subtype(*a, *b) == Subtype::Yes
        }
        _ => false,
    }
}

/// Whether `body` contains a `break` (statement or `ElvisDefault::Break`) that could exit the
/// enclosing loop. Conservatively returns `true` if `depth >= MAX_WALK` or a labeled break is seen.
fn body_may_break_enclosing_loop(stmts: &[Stmt], depth: usize) -> bool {
    if depth >= MAX_WALK {
        return true;
    }
    for s in stmts {
        match s {
            Stmt::Break(_) => return true,
            Stmt::While { cond, body, .. } | Stmt::DoWhile { body, cond, .. } => {
                if expr_may_break_enclosing_loop(cond, false, depth + 1)
                    || body_may_break_labeled_only(body, depth + 1)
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
                if body_may_break_enclosing_loop(init, depth + 1)
                    || cond
                        .as_ref()
                        .is_some_and(|c| expr_may_break_enclosing_loop(c, false, depth + 1))
                    || update
                        .iter()
                        .any(|u| expr_may_break_enclosing_loop(u, false, depth + 1))
                    || body_may_break_labeled_only(body, depth + 1)
                {
                    return true;
                }
            }
            Stmt::ForEach { iter, body, .. }
            | Stmt::ForIn {
                range: iter, body, ..
            } => {
                if expr_may_break_enclosing_loop(iter, false, depth + 1)
                    || body_may_break_labeled_only(body, depth + 1)
                {
                    return true;
                }
            }
            Stmt::Switch { subject, cases } => {
                if expr_may_break_enclosing_loop(subject, false, depth + 1)
                    || cases
                        .iter()
                        .any(|c| body_may_break_labeled_only(&c.body, depth + 1))
                {
                    return true;
                }
            }
            _ => {
                let mut hit = false;
                walk::stmt_parts(s, &mut |part| {
                    if hit {
                        return;
                    }
                    match part {
                        walk::Part::Expr(e) => {
                            hit = expr_may_break_enclosing_loop(e, false, depth + 1);
                        }
                        walk::Part::Stmts(list) => {
                            hit = body_may_break_enclosing_loop(list, depth + 1);
                        }
                    }
                });
                if hit {
                    return true;
                }
            }
        }
    }
    false
}

fn body_may_break_labeled_only(stmts: &[Stmt], depth: usize) -> bool {
    if depth >= MAX_WALK {
        return true;
    }
    for s in stmts {
        if matches!(s, Stmt::Break(Some(_))) {
            return true;
        }
        let mut hit = false;
        walk::stmt_parts(s, &mut |part| {
            if hit {
                return;
            }
            match part {
                walk::Part::Expr(e) => {
                    hit = expr_may_break_enclosing_loop(e, true, depth + 1);
                }
                walk::Part::Stmts(list) => {
                    hit = body_may_break_labeled_only(list, depth + 1);
                }
            }
        });
        if hit {
            return true;
        }
    }
    false
}

fn expr_may_break_enclosing_loop(e: &Expr, labeled_only: bool, depth: usize) -> bool {
    if depth >= MAX_WALK {
        return true;
    }
    if let ExprKind::Elvis { default, .. } = &e.kind {
        match &**default {
            ElvisDefault::Break(Some(_)) => return true,
            ElvisDefault::Break(None) if !labeled_only => return true,
            _ => {}
        }
    }
    let mut hit = false;
    walk::expr_parts(e, &mut |part| {
        if hit {
            return;
        }
        match part {
            walk::Part::Expr(c) => {
                hit = expr_may_break_enclosing_loop(c, labeled_only, depth + 1);
            }
            walk::Part::Stmts(list) => {
                hit = if labeled_only {
                    body_may_break_labeled_only(list, depth + 1)
                } else {
                    body_may_break_enclosing_loop(list, depth + 1)
                };
            }
        }
    });
    hit
}

struct SmartCastCx<'a> {
    program: &'a Program<'a>,
    all_written: &'a BTreeSet<LocalId>,
    lambda_written: &'a BTreeSet<LocalId>,
    mutated_truncated: bool,
    fuel: &'a mut Fuel,
    log: &'a mut Vec<(&'static str, KLog)>,
    changed: bool,
}

impl SmartCastCx<'_> {
    fn is_stable(&self, l: LocalId) -> bool {
        !self.mutated_truncated && !self.lambda_written.contains(&l)
    }

    fn rewrite_stmts(
        &mut self,
        stmts: &mut [Stmt],
        env: &mut BTreeMap<LocalId, SmartFact>,
        depth: usize,
    ) {
        if depth >= MAX_WALK || self.fuel.is_exhausted() {
            return;
        }
        for s in stmts {
            if self.fuel.consume(1).is_err() {
                return;
            }
            self.rewrite_stmt(s, env, depth);
        }
    }

    fn rewrite_stmt(&mut self, s: &mut Stmt, env: &mut BTreeMap<LocalId, SmartFact>, depth: usize) {
        if depth >= MAX_WALK || self.fuel.is_exhausted() {
            return;
        }
        match s {
            Stmt::Labeled { stmt, .. } => {
                self.rewrite_stmt(stmt, env, depth + 1);
            }
            Stmt::If { cond, then, else_ } => {
                self.rewrite_expr(cond, env, false, depth + 1);
                let (yes, no) = cond_smart_facts(cond, 0);
                let mut then_env = env.clone();
                add_facts(&mut then_env, &yes);
                self.rewrite_stmts(then, &mut then_env, depth + 1);
                let mut else_env = env.clone();
                add_facts(&mut else_env, &no);
                self.rewrite_stmts(else_, &mut else_env, depth + 1);
                // Invalidate locals written in either branch (conservatively clear on truncation).
                let (then_written, then_trunc) = written_in_stmts(then);
                let (else_written, else_trunc) = written_in_stmts(else_);
                if then_trunc || else_trunc {
                    env.clear();
                } else {
                    for l in then_written.iter().chain(else_written.iter()) {
                        env.remove(l);
                    }
                }
                // If one branch diverges, the opposite condition holds after the `if`, EXCEPT for
                // locals mutated inside the surviving branch.
                let then_div = stmts_always_diverge(then);
                let else_div = !else_.is_empty() && stmts_always_diverge(else_);
                if then_div && !else_div && !else_trunc {
                    let filtered: Vec<_> = no
                        .into_iter()
                        .filter(|(l, _)| !else_written.contains(l))
                        .collect();
                    add_facts(env, &filtered);
                } else if else_div && !then_div && !then_trunc {
                    let filtered: Vec<_> = yes
                        .into_iter()
                        .filter(|(l, _)| !then_written.contains(l))
                        .collect();
                    add_facts(env, &filtered);
                }
            }
            Stmt::While { cond, body, .. } => {
                invalidate_written_in_stmts(env, body);
                self.rewrite_expr(cond, env, false, depth + 1);
                let (yes, no) = cond_smart_facts(cond, 0);
                let mut body_env = env.clone();
                add_facts(&mut body_env, &yes);
                self.rewrite_stmts(body, &mut body_env, depth + 1);
                invalidate_written_in_stmts(env, body);
                // Condition negation only holds after the loop when `body` cannot exit via `break`.
                if !body_may_break_enclosing_loop(body, 0) {
                    let (cond_written, cond_trunc) = written_in_expr(cond);
                    if !cond_trunc {
                        let filtered: Vec<_> = no
                            .into_iter()
                            .filter(|(l, _)| !cond_written.contains(l))
                            .collect();
                        add_facts(env, &filtered);
                    }
                }
            }
            Stmt::DoWhile { body, cond, .. } => {
                invalidate_written_in_stmts(env, body);
                let mut body_env = env.clone();
                self.rewrite_stmts(body, &mut body_env, depth + 1);
                self.rewrite_expr(cond, env, false, depth + 1);
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                self.rewrite_stmts(init, env, depth + 1);
                invalidate_written_in_stmts(env, body);
                for u in update.iter() {
                    invalidate_written_in_expr(env, u);
                }
                if let Some(c) = cond {
                    self.rewrite_expr(c, env, false, depth + 1);
                }
                let mut body_env = env.clone();
                if let Some(c) = cond {
                    let (yes, _) = cond_smart_facts(c, 0);
                    add_facts(&mut body_env, &yes);
                }
                self.rewrite_stmts(body, &mut body_env, depth + 1);
                for u in update.iter_mut() {
                    self.rewrite_expr(u, env, false, depth + 1);
                }
            }
            Stmt::ForEach { iter, body, .. }
            | Stmt::ForIn {
                range: iter, body, ..
            } => {
                self.rewrite_expr(iter, env, false, depth + 1);
                invalidate_written_in_stmts(env, body);
                let mut body_env = env.clone();
                self.rewrite_stmts(body, &mut body_env, depth + 1);
            }
            Stmt::Try {
                body,
                catches,
                finally,
                ..
            } => {
                let mut body_env = env.clone();
                self.rewrite_stmts(body, &mut body_env, depth + 1);
                invalidate_written_in_stmts(env, body);
                for c in catches {
                    let mut c_env = env.clone();
                    self.rewrite_stmts(&mut c.body, &mut c_env, depth + 1);
                    invalidate_written_in_stmts(env, &c.body);
                }
                if let Some(fin) = finally {
                    self.rewrite_stmts(fin, env, depth + 1);
                }
            }
            Stmt::Declare { local, init } => {
                if let Some(e) = init {
                    self.rewrite_expr(e, env, false, depth + 1);
                }
                env.remove(local);
            }
            _ => {
                stmt_for_each_expr_mut(s, |e| self.rewrite_expr(e, env, false, depth + 1));
                stmt_for_each_child_list_mut(s, &mut |list| {
                    let mut sub = env.clone();
                    self.rewrite_stmts(list, &mut sub, depth + 1);
                    invalidate_written_in_stmts(env, list);
                });
            }
        }
    }

    fn rewrite_kblock(
        &mut self,
        block: &mut KBlock,
        env: &mut BTreeMap<LocalId, SmartFact>,
        depth: usize,
    ) {
        if depth >= MAX_WALK || self.fuel.is_exhausted() {
            return;
        }
        self.rewrite_stmts(&mut block.stmts, env, depth + 1);
        if let Some(v) = &mut block.value {
            self.rewrite_expr(v, env, false, depth + 1);
        }
    }

    fn rewrite_expr(
        &mut self,
        e: &mut Expr,
        env: &mut BTreeMap<LocalId, SmartFact>,
        in_recv_pos: bool,
        depth: usize,
    ) {
        if depth >= MAX_WALK || self.fuel.consume(1).is_err() {
            return;
        }

        // First check if `e` itself is a redundant smart-casted `Cast` or `NotNull`!
        if self.try_strip_smart_cast(e, env, in_recv_pos) {
            return;
        }

        match &mut e.kind {
            ExprKind::Binary {
                op: JBinOp::CondAnd,
                l,
                r,
            } => {
                self.rewrite_expr(l, env, false, depth + 1);
                let (yes, _) = cond_smart_facts(l, 0);
                let mut rhs_env = env.clone();
                add_facts(&mut rhs_env, &yes);
                self.rewrite_expr(r, &mut rhs_env, false, depth + 1);
                invalidate_written_in_expr(env, r);
            }
            ExprKind::Binary {
                op: JBinOp::CondOr,
                l,
                r,
            } => {
                self.rewrite_expr(l, env, false, depth + 1);
                let (_, no) = cond_smart_facts(l, 0);
                let mut rhs_env = env.clone();
                add_facts(&mut rhs_env, &no);
                self.rewrite_expr(r, &mut rhs_env, false, depth + 1);
                invalidate_written_in_expr(env, r);
            }
            ExprKind::Cond { c, t, e: f } => {
                self.rewrite_expr(c, env, false, depth + 1);
                let (yes, no) = cond_smart_facts(c, 0);
                let mut t_env = env.clone();
                add_facts(&mut t_env, &yes);
                self.rewrite_expr(t, &mut t_env, false, depth + 1);
                let mut f_env = env.clone();
                add_facts(&mut f_env, &no);
                self.rewrite_expr(f, &mut f_env, false, depth + 1);
                invalidate_written_in_expr(env, t);
                invalidate_written_in_expr(env, f);
            }
            ExprKind::IfExpr { cond, then, else_ } => {
                self.rewrite_expr(cond, env, false, depth + 1);
                let (yes, no) = cond_smart_facts(cond, 0);
                let mut t_env = env.clone();
                add_facts(&mut t_env, &yes);
                self.rewrite_kblock(then, &mut t_env, depth + 1);
                let mut f_env = env.clone();
                add_facts(&mut f_env, &no);
                self.rewrite_kblock(else_, &mut f_env, depth + 1);
                invalidate_written_in_kblock(env, then);
                invalidate_written_in_kblock(env, else_);
            }
            ExprKind::When(w) => {
                let sub_local = w.subject.as_mut().and_then(|s| {
                    self.rewrite_expr(&mut s.e, env, false, depth + 1);
                    s.binding.or_else(|| walk::as_local(&s.e))
                });
                let mut saw_null = false;
                for arm in &mut w.arms {
                    for c in &mut arm.conds {
                        match c {
                            WhenCond::Value(x) | WhenCond::In { range: x, .. } => {
                                let mut c_env = env.clone();
                                self.rewrite_expr(x, &mut c_env, false, depth + 1);
                                invalidate_written_in_expr(env, x);
                            }
                            WhenCond::Null => {
                                saw_null = true;
                            }
                            WhenCond::Is { .. } => {}
                        }
                    }
                    let mut arm_env = env.clone();
                    if let Some(sl) = sub_local {
                        if let [WhenCond::Is { ty, negated: false }] = arm.conds.as_slice() {
                            add_facts(&mut arm_env, &[(sl, SmartFact::narrow(ty.ty.clone()))]);
                        }
                    }
                    self.rewrite_kblock(&mut arm.body, &mut arm_env, depth + 1);
                    invalidate_written_in_kblock(env, &arm.body);
                }
                if let Some(el) = &mut w.else_ {
                    let mut else_env = env.clone();
                    if saw_null {
                        if let Some(sl) = sub_local {
                            add_facts(&mut else_env, &[(sl, SmartFact::not_null_only())]);
                        }
                    }
                    self.rewrite_kblock(el, &mut else_env, depth + 1);
                    invalidate_written_in_kblock(env, el);
                }
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                let mut body_env = env.clone();
                self.rewrite_kblock(body, &mut body_env, depth + 1);
                invalidate_written_in_kblock(env, body);
                for c in catches {
                    let mut c_env = env.clone();
                    self.rewrite_kblock(&mut c.body, &mut c_env, depth + 1);
                    invalidate_written_in_kblock(env, &c.body);
                }
                if let Some(fin) = finally {
                    self.rewrite_stmts(fin, env, depth + 1);
                }
            }
            ExprKind::Elvis { value, default } => {
                self.rewrite_expr(value, env, false, depth + 1);
                let mut def_env = env.clone();
                match &mut **default {
                    ElvisDefault::Expr(x)
                    | ElvisDefault::Throw(x)
                    | ElvisDefault::Return(Some(x)) => {
                        self.rewrite_expr(x, &mut def_env, false, depth + 1);
                        invalidate_written_in_expr(env, x);
                    }
                    ElvisDefault::Return(None)
                    | ElvisDefault::Break(_)
                    | ElvisDefault::Continue(_) => {}
                }
            }
            ExprKind::Call { recv, args, .. }
            | ExprKind::ExternCall { recv, args, .. }
            | ExprKind::SynthCall { recv, args, .. } => {
                if let Some(r) = recv {
                    self.rewrite_expr(r, env, true, depth + 1);
                }
                for a in args {
                    self.rewrite_expr(a, env, false, depth + 1);
                }
            }
            ExprKind::KCall(kc) => {
                if let Some(r) = &mut kc.recv {
                    self.rewrite_expr(r, env, true, depth + 1);
                }
                for a in &mut kc.args {
                    self.rewrite_expr(&mut a.value, env, false, depth + 1);
                }
            }
            ExprKind::Field { obj: Some(o), .. }
            | ExprKind::PropertyRead { recv: Some(o), .. }
            | ExprKind::ArrayLength(o) => {
                self.rewrite_expr(o, env, true, depth + 1);
            }
            ExprKind::ArrayIndex { arr, idx } => {
                self.rewrite_expr(arr, env, true, depth + 1);
                self.rewrite_expr(idx, env, false, depth + 1);
            }
            ExprKind::Assign { target, value, .. } => {
                self.rewrite_expr(value, env, false, depth + 1);
                if let Some(l) = walk::as_local(target) {
                    env.remove(&l);
                } else {
                    self.rewrite_expr(target, env, false, depth + 1);
                }
            }
            ExprKind::Unary { op, e: inner } if op.is_increment() => {
                if let Some(l) = walk::as_local(inner) {
                    env.remove(&l);
                } else {
                    self.rewrite_expr(inner, env, false, depth + 1);
                }
            }
            ExprKind::NotNull(inner) => {
                self.rewrite_expr(inner, env, false, depth + 1);
                if let Some(l) = walk::as_local(inner) {
                    if self.is_stable(l) {
                        add_facts(env, &[(l, SmartFact::not_null_only())]);
                    }
                }
            }
            ExprKind::KLambda(kl) => {
                // Inside a lambda, only never-reassigned (`val`) locals keep smart casts.
                let mut lam_env: BTreeMap<LocalId, SmartFact> = if self.mutated_truncated {
                    BTreeMap::new()
                } else {
                    env.iter()
                        .filter(|(l, _)| !self.all_written.contains(l))
                        .map(|(l, f)| (*l, f.clone()))
                        .collect()
                };
                self.rewrite_kblock(&mut kl.body, &mut lam_env, depth + 1);
            }
            ExprKind::Lambda { body, .. } => {
                let mut lam_env: BTreeMap<LocalId, SmartFact> = if self.mutated_truncated {
                    BTreeMap::new()
                } else {
                    env.iter()
                        .filter(|(l, _)| !self.all_written.contains(l))
                        .map(|(l, f)| (*l, f.clone()))
                        .collect()
                };
                match body {
                    LambdaBody::Expr(x) => self.rewrite_expr(x, &mut lam_env, false, depth + 1),
                    LambdaBody::Block(stmts) => self.rewrite_stmts(stmts, &mut lam_env, depth + 1),
                }
            }
            _ => {
                e.for_each_child_mut(|c| self.rewrite_expr(c, env, false, depth + 1));
                e.for_each_block_mut(|b| {
                    let mut b_env = env.clone();
                    self.rewrite_kblock(b, &mut b_env, depth + 1);
                    invalidate_written_in_kblock(env, b);
                });
            }
        }
    }

    fn try_strip_smart_cast(
        &mut self,
        e: &mut Expr,
        env: &BTreeMap<LocalId, SmartFact>,
        in_recv_pos: bool,
    ) -> bool {
        // Case 1: `(v as T)` or `(v as T)!!` where `v` is smart-cast to `known` matching `T`.
        let cast_match = match &e.kind {
            ExprKind::Cast { ty, e: inner } if !ty.is_primitive() => {
                walk::as_local(strip_not_null(inner))
                    .map(|l| (l, ty.clone(), strip_not_null(inner).ty.clone()))
            }
            ExprKind::NotNull(outer) => match &outer.kind {
                ExprKind::Cast { ty, e: inner } if !ty.is_primitive() => {
                    walk::as_local(strip_not_null(inner))
                        .map(|l| (l, ty.clone(), strip_not_null(inner).ty.clone()))
                }
                _ => None,
            },
            _ => None,
        };
        if let Some((local, target_ty, orig_local_ty)) = cast_match {
            if let Some(fact) = env.get(&local) {
                let matched = fact.narrowed.iter().any(|known| {
                    known == &target_ty
                        || (in_recv_pos && jtype_is_subtype_of(self.program, known, &target_ty))
                });
                if matched {
                    if !self.is_stable(local) {
                        self.log
                            .push(("smart cast", KLog::Refused("unstable local".into())));
                        return false;
                    }
                    let prov = e.prov;
                    *e = Expr::new(ExprKind::Local(local), orig_local_ty, prov);
                    self.log.push(("smart cast", KLog::Rewrite));
                    self.changed = true;
                    return true;
                }
            }
        }

        // Case 2: `v!!` where `v` is smart-cast `NotNull` and stable.
        if let ExprKind::NotNull(inner) = &e.kind {
            if let Some(local) = walk::as_local(inner) {
                if env.get(&local).is_some_and(|f| f.not_null) {
                    if !self.is_stable(local) {
                        self.log
                            .push(("smart cast", KLog::Refused("unstable local".into())));
                        return false;
                    }
                    let inner_owned = inner.as_ref().clone();
                    *e = inner_owned;
                    self.log.push(("smart cast", KLog::Rewrite));
                    self.changed = true;
                    return true;
                }
            }
        }
        false
    }
}

fn written_in_stmts(stmts: &[Stmt]) -> (BTreeSet<LocalId>, bool) {
    let mut out = BTreeSet::new();
    let walked = walk::for_each_expr(stmts, &mut |e| match &e.kind {
        ExprKind::Assign { target, .. } => {
            if let Some(l) = walk::as_local(target) {
                out.insert(l);
            }
        }
        ExprKind::Unary { op, e: inner } if op.is_increment() => {
            if let Some(l) = walk::as_local(inner) {
                out.insert(l);
            }
        }
        _ => {}
    });
    (out, walked.truncated)
}

fn written_in_expr(e: &Expr) -> (BTreeSet<LocalId>, bool) {
    let mut out = BTreeSet::new();
    let walked = walk::for_each_expr_in(e, &mut |x| match &x.kind {
        ExprKind::Assign { target, .. } => {
            if let Some(l) = walk::as_local(target) {
                out.insert(l);
            }
        }
        ExprKind::Unary { op, e: inner } if op.is_increment() => {
            if let Some(l) = walk::as_local(inner) {
                out.insert(l);
            }
        }
        _ => {}
    });
    (out, walked.truncated)
}

fn invalidate_written_in_stmts(env: &mut BTreeMap<LocalId, SmartFact>, stmts: &[Stmt]) {
    let (written, truncated) = written_in_stmts(stmts);
    if truncated {
        env.clear();
    } else {
        for l in written {
            env.remove(&l);
        }
    }
}

fn invalidate_written_in_expr(env: &mut BTreeMap<LocalId, SmartFact>, e: &Expr) {
    let (written, truncated) = written_in_expr(e);
    if truncated {
        env.clear();
    } else {
        for l in written {
            env.remove(&l);
        }
    }
}

fn invalidate_written_in_kblock(env: &mut BTreeMap<LocalId, SmartFact>, block: &KBlock) {
    invalidate_written_in_stmts(env, &block.stmts);
    if let Some(v) = &block.value {
        invalidate_written_in_expr(env, v);
    }
}

impl Pass for SmartCastPass {
    fn name(&self) -> &'static str {
        "smart cast"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        Self::run_inner(unit, facts, fuel, None)
    }

    fn run_tracking(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
    ) -> Option<(bool, Vec<dexrs_model::MethodId>)> {
        let mut methods = Vec::new();
        let changed = Self::run_inner(unit, facts, fuel, Some(&mut methods));
        Some((changed, methods))
    }
}

impl SmartCastPass {
    fn run_inner(
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        mut tracked: Option<&mut Vec<dexrs_model::MethodId>>,
    ) -> bool {
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                let log_before = snapshot_log(tracked.is_some(), &m.kotlin_log);
                clear_refusals(&mut m.kotlin_log, "smart cast");
                if !walk::any_expr(&m.body.stmts, |e| {
                    matches!(e.kind, ExprKind::Cast { .. } | ExprKind::NotNull(_))
                }) {
                    if let Some(t) = tracked.as_deref_mut() {
                        if log_changed(log_before.as_deref(), &m.kotlin_log) {
                            t.push(m.id);
                        }
                    }
                    continue;
                }
                let (all_written, lambda_written, mutated_truncated) =
                    collect_mutated_locals(&m.body.stmts, fuel);
                let mut env = BTreeMap::new();
                let mut cx = SmartCastCx {
                    program: facts.program,
                    all_written: &all_written,
                    lambda_written: &lambda_written,
                    mutated_truncated,
                    fuel,
                    log: &mut m.kotlin_log,
                    changed: false,
                };
                cx.rewrite_stmts(&mut m.body.stmts, &mut env, 0);
                if cx.changed {
                    changed = true;
                }
                if let Some(t) = tracked.as_deref_mut() {
                    if cx.changed || log_changed(log_before.as_deref(), &m.kotlin_log) {
                        t.push(m.id);
                    }
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_local_null_test_handles_both_orders_and_ops() {
        let eq = Expr::synth(
            ExprKind::Binary {
                op: JBinOp::Eq,
                l: Box::new(Expr::lit(Literal::Null, JType::Null)),
                r: Box::new(Expr::local(LocalId(2), JType::Null)),
            },
            JType::BOOLEAN,
        );
        assert_eq!(match_local_null_test(&eq), Some((LocalId(2), false)));
        let ne = Expr::synth(
            ExprKind::Binary {
                op: JBinOp::Ne,
                l: Box::new(Expr::local(LocalId(3), JType::Null)),
                r: Box::new(Expr::lit(Literal::Null, JType::Null)),
            },
            JType::BOOLEAN,
        );
        assert_eq!(match_local_null_test(&ne), Some((LocalId(3), true)));
    }
}
