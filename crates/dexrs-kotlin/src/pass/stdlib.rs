//! Kotlin standard-library internal-API and idiom recovery for kotlinc 2.x recompilation.
//!
//! kotlinc inlines several `@PublishedApi internal` stdlib helpers into bytecode
//! (`CollectionsKt.throwIndexOverflow`, `CollectionsKt.throwCountOverflow`,
//! `MapsKt.mapCapacity`, `ProgressionUtilKt.getProgressionLastElement`,
//! `CloseableKt.closeFinally`, `create{List,Map,Set}Builder`/`build`,
//! `KotlinNothingValueException`, and `kotlin.Result` inline-class `-impl` stubs).
//! External Kotlin code cannot reference those internal symbols; each rewrite here
//! replaces them with an exact, public-API Kotlin equivalent that passes both
//! `dexrs-verify` V2 (`--verify enforce`) and JVM execution equivalence.

#![allow(
    clippy::items_after_statements,
    clippy::too_many_arguments,
    reason = "local recursive AST walker helpers live beside each rewrite"
)]

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Body, CatchClause, Expr, ExprKind, JBinOp, JString, JType, JTypeArg, JUnOp, KBlock, KFunType,
    KLambda, KLocal, KNull, KType, LambdaOrigin, Literal, LocalDecl, LocalId, LocalRole, Stmt,
    TemplatePart,
};
use dexrs_idioms::Scope;
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_model::{MethodId, Prim, Program, TypeId};

use crate::plan::KotlinPlanned;

const MAX_DEPTH: usize = dexrs_ast::MAX_DEPTH;
const INT_MAX_POWER_OF_TWO: i32 = 1 << 30; // 1_073_741_824

/// Runs statement- and expression-level stdlib internal-API rewrites on `body`.
pub(crate) fn run_stdlib_rewrites(
    body: &mut Body,
    method: Option<MethodId>,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> bool {
    let mut changed = false;
    if rewrite_overflow_and_nothing_throws(body, scope, fuel) {
        changed = true;
    }
    if rewrite_map_capacity(body, scope, fuel) {
        changed = true;
    }
    if rewrite_progression_last(body, scope, fuel) {
        changed = true;
    }
    if expand_close_finally(body, scope, fuel) {
        changed = true;
    }
    if recover_collection_builders(body, method, scope, fuel) {
        changed = true;
    }
    if rewrite_result_idioms(body, scope, fuel) {
        changed = true;
    }
    if rewrite_string_concat(body, scope, fuel) {
        changed = true;
    }
    if annotate_suspend_lambda_locals(body, scope, fuel) {
        changed = true;
    }
    if inline_captured_function_aliases(body, scope, fuel) {
        changed = true;
    }
    if fix_non_null_array_lits(body, method, scope, fuel) {
        changed = true;
    }
    changed
}

fn kotlin_planned<'a>(scope: &'a Scope<'a>) -> Option<&'a KotlinPlanned> {
    scope
        .facts()
        .plan
        .kotlin()?
        .as_any()
        .downcast_ref::<KotlinPlanned>()
}

/// Returns `true` iff evaluating `e` has no observable side effects and cannot throw an exception.
fn is_pure_expr(e: &Expr, program: &Program<'_>, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    match &e.kind {
        ExprKind::Lit(_)
        | ExprKind::Local(_)
        | ExprKind::This
        | ExprKind::Super
        | ExprKind::ClassLit(_) => true,
        ExprKind::Field { obj: None, field } => program
            .field_decl(*field)
            .is_some_and(|fd| fd.access.is_static() && fd.access.is_final()),
        ExprKind::Unary { op, e: inner } => {
            matches!(op, JUnOp::Neg | JUnOp::Plus | JUnOp::Not | JUnOp::BitNot)
                && is_pure_expr(inner, program, depth + 1)
        }
        ExprKind::Binary { op, l, r } => {
            let may_throw_div0 = matches!(op, JBinOp::Div | JBinOp::Rem)
                && !matches!(e.ty, JType::Prim(Prim::Float | Prim::Double));
            !may_throw_div0
                && is_pure_expr(l, program, depth + 1)
                && is_pure_expr(r, program, depth + 1)
        }
        ExprKind::Cast { ty, e: inner } => {
            ty.is_primitive() && inner.ty.is_primitive() && is_pure_expr(inner, program, depth + 1)
        }
        _ => false,
    }
}

/// Returns true iff `mid` is a Kotlin method whose Kotlin metadata return type is `kotlin/Nothing`.
fn is_nothing_returning_method(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    mid: MethodId,
) -> bool {
    let kf = planned
        .program
        .decl_of_method(mid)
        .and_then(|d| planned.program.index().function(d))
        .or_else(|| {
            planned
                .program
                .library()
                .method(mid)
                .and_then(|d| planned.program.library().function(d))
        });
    if let Some(f) = kf {
        if matches!(
            &f.return_type.classifier,
            crate::km::KmClassifier::Class(name) if name == "kotlin/Nothing"
        ) {
            return true;
        }
    }
    // Also recognise `Ljava/lang/Void;` return type on Kotlin program methods that never return
    // only when metadata wasn't indexed (handled conservatively via metadata above).
    let _ = program;
    false
}

fn expr_calls_nothing_method(e: &Expr, program: &Program<'_>, planned: &KotlinPlanned) -> bool {
    match &e.kind {
        ExprKind::Call {
            target: InvokeTarget::Method(mid),
            ..
        } => is_nothing_returning_method(program, planned, *mid),
        ExprKind::KCall(kc) => is_nothing_returning_method(program, planned, kc.target),
        _ => false,
    }
}

fn is_throw_kotlin_nothing_value_exception(s: &Stmt, program: &Program<'_>) -> bool {
    let Stmt::Throw(e) = s else {
        return false;
    };
    let ExprKind::New { ty, args, .. } = &e.kind else {
        return false;
    };
    if !args.is_empty() {
        return false;
    }
    ty.class_id().is_some_and(|tid| {
        program.symbols().type_desc(tid) == "Lkotlin/KotlinNothingValueException;"
    })
}

fn overflow_throw_message(e: &Expr, program: &Program<'_>) -> Option<&'static str> {
    let ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(mid),
        kind: InvokeKind::Static,
        args,
        ..
    } = &e.kind
    else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    let s = program.symbols();
    let ms = s.get_method(*mid)?;
    if s.type_desc(ms.class) != "Lkotlin/collections/CollectionsKt;" {
        return None;
    }
    let pr = s.get_proto(ms.proto)?;
    if !pr.params.is_empty() || s.type_desc(pr.ret) != "V" {
        return None;
    }
    match s.get_string(ms.name)? {
        "throwIndexOverflow" => Some("Index overflow has happened."),
        "throwCountOverflow" => Some("Count overflow has happened."),
        _ => None,
    }
}

fn make_throw_arithmetic_exception(
    program: &Program<'_>,
    msg: &str,
    prov: Option<dexrs_ast::Provenance>,
) -> Option<Stmt> {
    let s = program.symbols();
    let ae_ty = s.lookup_type("Ljava/lang/ArithmeticException;")?;
    let str_ty = s.lookup_type("Ljava/lang/String;")?;
    let ctor = s
        .lookup_proto_desc("(Ljava/lang/String;)V")
        .and_then(|p| s.lookup_method(ae_ty, "<init>", p));
    let msg_expr = Expr::new(
        ExprKind::Lit(Literal::Str(JString::from(msg))),
        JType::class(str_ty),
        prov,
    );
    let exc_expr = if ctor.is_some() {
        Expr::new(
            ExprKind::New {
                ty: JType::class(ae_ty),
                outer: None,
                ctor,
                args: vec![msg_expr],
                body: None,
            },
            JType::class(ae_ty),
            prov,
        )
    } else {
        Expr::new(
            ExprKind::SynthCall {
                class: ae_ty,
                recv: None,
                name: "kotlin.ArithmeticException".into(),
                type_args: Vec::new(),
                args: vec![msg_expr],
            },
            JType::class(ae_ty),
            prov,
        )
    };
    Some(Stmt::Throw(exc_expr))
}

/// Rewrites:
/// 1. `CollectionsKt.throwIndexOverflow()` -> `throw ArithmeticException("Index overflow has happened.")`
/// 2. `CollectionsKt.throwCountOverflow()` -> `throw ArithmeticException("Count overflow has happened.")`
/// 3. Deletes redundant `throw KotlinNothingValueException()` immediately after a call to a
///    `kotlin/Nothing`-returning Kotlin method (kotlinc emits that terminator automatically).
fn rewrite_overflow_and_nothing_throws(
    body: &mut Body,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> bool {
    let program = scope.program();
    let planned = kotlin_planned(scope);
    let mut changed = false;

    fn walk_list(
        stmts: &mut Vec<Stmt>,
        program: &Program<'_>,
        planned: Option<&KotlinPlanned>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;

        // First recurse into nested statement lists and expression blocks.
        for s in stmts.iter_mut() {
            if fuel.is_exhausted() {
                break;
            }
            if walk_stmt_children(s, program, planned, fuel, depth + 1) {
                changed = true;
            }
        }

        // Rewrite `Stmt::Expr(CollectionsKt.throw{Index,Count}Overflow())` -> `Stmt::Throw(...)`.
        for s in stmts.iter_mut() {
            if let Stmt::Expr(e) = s {
                if let Some(msg) = overflow_throw_message(e, program) {
                    if let Some(throw_stmt) = make_throw_arithmetic_exception(program, msg, e.prov)
                    {
                        *s = throw_stmt;
                        changed = true;
                    }
                }
            }
        }

        // Delete `throw KotlinNothingValueException()` immediately after a `Nothing`-returning call.
        if let Some(pl) = planned {
            let mut i = 0;
            while i + 1 < stmts.len() {
                let prev_is_nothing = stmts.get(i).is_some_and(
                    |st| matches!(st, Stmt::Expr(e) if expr_calls_nothing_method(e, program, pl)),
                );
                let next_is_knve = stmts
                    .get(i + 1)
                    .is_some_and(|st| is_throw_kotlin_nothing_value_exception(st, program));
                if prev_is_nothing && next_is_knve {
                    stmts.remove(i + 1);
                    changed = true;
                    continue;
                }
                i += 1;
            }
        }

        changed
    }

    fn walk_expr(
        e: &mut Expr,
        program: &Program<'_>,
        planned: Option<&KotlinPlanned>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        match &mut e.kind {
            ExprKind::IfExpr { cond, then, else_ } => {
                changed |= walk_expr(cond, program, planned, fuel, depth + 1);
                changed |= walk_kblock(then, program, planned, fuel, depth + 1);
                changed |= walk_kblock(else_, program, planned, fuel, depth + 1);
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                changed |= walk_kblock(body, program, planned, fuel, depth + 1);
                for c in catches {
                    changed |= walk_kblock(&mut c.body, program, planned, fuel, depth + 1);
                }
                if let Some(f) = finally {
                    changed |= walk_list(f, program, planned, fuel, depth + 1);
                }
            }
            ExprKind::Run(b) => {
                changed |= walk_kblock(b, program, planned, fuel, depth + 1);
            }
            ExprKind::KLambda(kl) => {
                changed |= walk_kblock(&mut kl.body, program, planned, fuel, depth + 1);
            }
            ExprKind::Lambda { body, .. } => match body {
                dexrs_ast::LambdaBody::Expr(inner) => {
                    changed |= walk_expr(inner, program, planned, fuel, depth + 1);
                }
                dexrs_ast::LambdaBody::Block(list) => {
                    changed |= walk_list(list, program, planned, fuel, depth + 1);
                }
            },
            ExprKind::When(w) => {
                if let Some(s) = &mut w.subject {
                    changed |= walk_expr(&mut s.e, program, planned, fuel, depth + 1);
                }
                for arm in &mut w.arms {
                    changed |= walk_kblock(&mut arm.body, program, planned, fuel, depth + 1);
                }
                if let Some(el) = &mut w.else_ {
                    changed |= walk_kblock(el, program, planned, fuel, depth + 1);
                }
            }
            _ => {
                e.for_each_child_mut(|c| {
                    changed |= walk_expr(c, program, planned, fuel, depth + 1);
                });
            }
        }
        changed
    }

    fn walk_kblock(
        b: &mut KBlock,
        program: &Program<'_>,
        planned: Option<&KotlinPlanned>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        let mut changed = walk_list(&mut b.stmts, program, planned, fuel, depth + 1);
        if let Some(v) = &mut b.value {
            changed |= walk_expr(v, program, planned, fuel, depth + 1);
        }
        changed
    }

    fn walk_stmt_children(
        s: &mut Stmt,
        program: &Program<'_>,
        planned: Option<&KotlinPlanned>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        let mut changed = false;
        crate::pass::exprs::stmt_for_each_expr_mut(s, &mut |e: &mut Expr| {
            changed |= walk_expr(e, program, planned, fuel, depth + 1);
        });
        crate::pass::exprs::stmt_for_each_child_list_mut(s, &mut |list| {
            changed |= walk_list(list, program, planned, fuel, depth + 1);
        });
        changed
    }

    if walk_list(&mut body.stmts, program, planned, fuel, 0) {
        changed = true;
    }
    changed
}

/// Rewrites `MapsKt.mapCapacity(n)` into its exact Kotlin stdlib body:
/// ```kotlin
/// run {
///     var cap = n
///     if (cap < 0) cap
///     else if (cap < 3) cap + 1
///     else if (cap < 1073741824) ((cap.toFloat() / 0.75f) + 1.0f).toInt()
///     else 2147483647
/// }
/// ```
fn rewrite_map_capacity(body: &mut Body, scope: &Scope<'_>, fuel: &mut Fuel) -> bool {
    let program = scope.program();
    let s = program.symbols();
    let Some(maps_kt_ty) = s.lookup_type("Lkotlin/collections/MapsKt;") else {
        return false;
    };
    let Some(cap_proto) = s.lookup_proto_desc("(I)I") else {
        return false;
    };
    let Some(cap_mid) = s.lookup_method(maps_kt_ty, "mapCapacity", cap_proto) else {
        return false;
    };

    let mut changed = false;

    fn build_map_capacity_expr(
        arg: Expr,
        locals: &mut Vec<LocalDecl>,
        prov: Option<dexrs_ast::Provenance>,
    ) -> Option<Expr> {
        let cap_id = LocalId::from_index(locals.len())?;
        locals.push(LocalDecl::var(JType::INT));
        let cap_ref = || Expr::new(ExprKind::Local(cap_id), JType::INT, prov);
        let lit_i = |v: i32| Expr::new(ExprKind::Lit(Literal::Int(v)), JType::INT, prov);
        let lit_f = |v: f32| {
            Expr::new(
                ExprKind::Lit(Literal::Float(v.to_bits())),
                JType::Prim(Prim::Float),
                prov,
            )
        };
        let kblk = |e: Expr| {
            Box::new(KBlock {
                stmts: Vec::new(),
                value: Some(Box::new(e)),
            })
        };

        // ((cap.toFloat() / 0.75f) + 1.0f).toInt()
        let as_float = Expr::new(
            ExprKind::Cast {
                ty: JType::Prim(Prim::Float),
                e: Box::new(cap_ref()),
            },
            JType::Prim(Prim::Float),
            prov,
        );
        let div = Expr::new(
            ExprKind::Binary {
                op: JBinOp::Div,
                l: Box::new(as_float),
                r: Box::new(lit_f(0.75f32)),
            },
            JType::Prim(Prim::Float),
            prov,
        );
        let plus_one_f = Expr::new(
            ExprKind::Binary {
                op: JBinOp::Add,
                l: Box::new(div),
                r: Box::new(lit_f(1.0f32)),
            },
            JType::Prim(Prim::Float),
            prov,
        );
        let scaled = Expr::new(
            ExprKind::Cast {
                ty: JType::INT,
                e: Box::new(plus_one_f),
            },
            JType::INT,
            prov,
        );

        let branch3 = Expr::new(
            ExprKind::IfExpr {
                cond: Box::new(Expr::new(
                    ExprKind::Binary {
                        op: JBinOp::Lt,
                        l: Box::new(cap_ref()),
                        r: Box::new(lit_i(INT_MAX_POWER_OF_TWO)),
                    },
                    JType::BOOLEAN,
                    prov,
                )),
                then: kblk(scaled),
                else_: kblk(lit_i(i32::MAX)),
            },
            JType::INT,
            prov,
        );

        let branch2 = Expr::new(
            ExprKind::IfExpr {
                cond: Box::new(Expr::new(
                    ExprKind::Binary {
                        op: JBinOp::Lt,
                        l: Box::new(cap_ref()),
                        r: Box::new(lit_i(3)),
                    },
                    JType::BOOLEAN,
                    prov,
                )),
                then: kblk(Expr::new(
                    ExprKind::Binary {
                        op: JBinOp::Add,
                        l: Box::new(cap_ref()),
                        r: Box::new(lit_i(1)),
                    },
                    JType::INT,
                    prov,
                )),
                else_: kblk(branch3),
            },
            JType::INT,
            prov,
        );

        let branch1 = Expr::new(
            ExprKind::IfExpr {
                cond: Box::new(Expr::new(
                    ExprKind::Binary {
                        op: JBinOp::Lt,
                        l: Box::new(cap_ref()),
                        r: Box::new(lit_i(0)),
                    },
                    JType::BOOLEAN,
                    prov,
                )),
                then: kblk(cap_ref()),
                else_: kblk(branch2),
            },
            JType::INT,
            prov,
        );

        Some(Expr::new(
            ExprKind::Run(Box::new(KBlock {
                stmts: vec![Stmt::Declare {
                    local: cap_id,
                    init: Some(arg),
                }],
                value: Some(Box::new(branch1)),
            })),
            JType::INT,
            prov,
        ))
    }

    fn walk_expr(
        e: &mut Expr,
        cap_mid: MethodId,
        locals: &mut Vec<LocalDecl>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        match &mut e.kind {
            ExprKind::IfExpr { cond, then, else_ } => {
                changed |= walk_expr(cond, cap_mid, locals, fuel, depth + 1);
                changed |= walk_kblock(then, cap_mid, locals, fuel, depth + 1);
                changed |= walk_kblock(else_, cap_mid, locals, fuel, depth + 1);
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                changed |= walk_kblock(body, cap_mid, locals, fuel, depth + 1);
                for c in catches {
                    changed |= walk_kblock(&mut c.body, cap_mid, locals, fuel, depth + 1);
                }
                if let Some(f) = finally {
                    changed |= walk_stmts(f, cap_mid, locals, fuel, depth + 1);
                }
            }
            ExprKind::Run(b) => {
                changed |= walk_kblock(b, cap_mid, locals, fuel, depth + 1);
            }
            ExprKind::KLambda(kl) => {
                changed |= walk_kblock(&mut kl.body, cap_mid, locals, fuel, depth + 1);
            }
            ExprKind::Lambda { body, .. } => match body {
                dexrs_ast::LambdaBody::Expr(inner) => {
                    changed |= walk_expr(inner, cap_mid, locals, fuel, depth + 1);
                }
                dexrs_ast::LambdaBody::Block(list) => {
                    changed |= walk_stmts(list, cap_mid, locals, fuel, depth + 1);
                }
            },
            ExprKind::When(w) => {
                if let Some(s) = &mut w.subject {
                    changed |= walk_expr(&mut s.e, cap_mid, locals, fuel, depth + 1);
                }
                for arm in &mut w.arms {
                    changed |= walk_kblock(&mut arm.body, cap_mid, locals, fuel, depth + 1);
                }
                if let Some(el) = &mut w.else_ {
                    changed |= walk_kblock(el, cap_mid, locals, fuel, depth + 1);
                }
            }
            _ => {
                e.for_each_child_mut(|c| {
                    changed |= walk_expr(c, cap_mid, locals, fuel, depth + 1);
                });
            }
        }

        let is_cap = matches!(
            &e.kind,
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(m),
                kind: InvokeKind::Static,
                args,
                ..
            } if *m == cap_mid && args.len() == 1
        );
        if is_cap && LocalId::from_index(locals.len()).is_some() {
            let prov = e.prov;
            if let ExprKind::Call { args, .. } = &mut e.kind {
                if let Some(arg) = args.pop() {
                    if let Some(rep) = build_map_capacity_expr(arg, locals, prov) {
                        *e = rep;
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    fn walk_kblock(
        b: &mut KBlock,
        cap_mid: MethodId,
        locals: &mut Vec<LocalDecl>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        let mut changed = walk_stmts(&mut b.stmts, cap_mid, locals, fuel, depth + 1);
        if let Some(v) = &mut b.value {
            changed |= walk_expr(v, cap_mid, locals, fuel, depth + 1);
        }
        changed
    }

    fn walk_stmts(
        stmts: &mut [Stmt],
        cap_mid: MethodId,
        locals: &mut Vec<LocalDecl>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        for st in stmts {
            if fuel.is_exhausted() {
                break;
            }
            crate::pass::exprs::stmt_for_each_expr_mut(st, &mut |e: &mut Expr| {
                changed |= walk_expr(e, cap_mid, locals, fuel, depth + 1);
            });
            crate::pass::exprs::stmt_for_each_child_list_mut(st, &mut |list| {
                changed |= walk_stmts(list, cap_mid, locals, fuel, depth + 1);
            });
        }
        changed
    }

    if walk_stmts(&mut body.stmts, cap_mid, &mut body.locals, fuel, 0) {
        changed = true;
    }
    changed
}

/// Rewrites `ProgressionUtilKt.getProgressionLastElement(start, end, constStep)` (for non-zero
/// `constStep != Int.MIN_VALUE`) into its exact public-API Kotlin form using `Math.floorMod`:
/// - `step > 0`: `run { var s = start; var e = end; if (s >= e) e else e - Math.floorMod(Math.floorMod(e, step) - Math.floorMod(s, step), step) }`
/// - `step < 0`: `run { var s = start; var e = end; if (s <= e) e else e + Math.floorMod(Math.floorMod(s, -step) - Math.floorMod(e, -step), -step) }`
fn rewrite_progression_last(body: &mut Body, scope: &Scope<'_>, fuel: &mut Fuel) -> bool {
    let program = scope.program();
    let s = program.symbols();
    let Some(prog_ty) = s.lookup_type("Lkotlin/internal/ProgressionUtilKt;") else {
        return false;
    };
    let Some(int_proto) = s.lookup_proto_desc("(III)I") else {
        return false;
    };
    let Some(prog_mid) = s.lookup_method(prog_ty, "getProgressionLastElement", int_proto) else {
        return false;
    };
    let Some(math_ty) = s.lookup_type("Ljava/lang/Math;") else {
        return false;
    };

    fn floor_mod(math_ty: TypeId, a: Expr, b: Expr, prov: Option<dexrs_ast::Provenance>) -> Expr {
        Expr::new(
            ExprKind::ExternCall {
                class: math_ty,
                recv: None,
                kind: InvokeKind::Static,
                name: "floorMod".into(),
                descriptor: "(II)I".into(),
                type_args: Vec::new(),
                args: vec![a, b],
            },
            JType::INT,
            prov,
        )
    }

    fn build_prog_last_expr(
        start: Expr,
        end: Expr,
        step: i32,
        math_ty: TypeId,
        locals: &mut Vec<LocalDecl>,
        prov: Option<dexrs_ast::Provenance>,
    ) -> Option<Expr> {
        let s_id = LocalId::from_index(locals.len())?;
        let e_id = LocalId::from_index(locals.len() + 1)?;
        locals.push(LocalDecl::var(JType::INT));
        locals.push(LocalDecl::var(JType::INT));

        let s_ref = || Expr::new(ExprKind::Local(s_id), JType::INT, prov);
        let e_ref = || Expr::new(ExprKind::Local(e_id), JType::INT, prov);
        let lit_i = |v: i32| Expr::new(ExprKind::Lit(Literal::Int(v)), JType::INT, prov);
        let kblk = |e: Expr| {
            Box::new(KBlock {
                stmts: Vec::new(),
                value: Some(Box::new(e)),
            })
        };

        let (cond_op, c, combine_op, diff_lhs, diff_rhs) = if step > 0 {
            (JBinOp::Ge, step, JBinOp::Sub, e_ref(), s_ref())
        } else {
            (
                JBinOp::Le,
                step.wrapping_neg(),
                JBinOp::Add,
                s_ref(),
                e_ref(),
            )
        };
        let mod_a = floor_mod(math_ty, diff_lhs, lit_i(c), prov);
        let mod_b = floor_mod(math_ty, diff_rhs, lit_i(c), prov);
        let diff = Expr::new(
            ExprKind::Binary {
                op: JBinOp::Sub,
                l: Box::new(mod_a),
                r: Box::new(mod_b),
            },
            JType::INT,
            prov,
        );
        let diff_mod = floor_mod(math_ty, diff, lit_i(c), prov);
        let computed = Expr::new(
            ExprKind::Binary {
                op: combine_op,
                l: Box::new(e_ref()),
                r: Box::new(diff_mod),
            },
            JType::INT,
            prov,
        );
        let if_expr = Expr::new(
            ExprKind::IfExpr {
                cond: Box::new(Expr::new(
                    ExprKind::Binary {
                        op: cond_op,
                        l: Box::new(s_ref()),
                        r: Box::new(e_ref()),
                    },
                    JType::BOOLEAN,
                    prov,
                )),
                then: kblk(e_ref()),
                else_: kblk(computed),
            },
            JType::INT,
            prov,
        );

        Some(Expr::new(
            ExprKind::Run(Box::new(KBlock {
                stmts: vec![
                    Stmt::Declare {
                        local: s_id,
                        init: Some(start),
                    },
                    Stmt::Declare {
                        local: e_id,
                        init: Some(end),
                    },
                ],
                value: Some(Box::new(if_expr)),
            })),
            JType::INT,
            prov,
        ))
    }

    fn walk_expr(
        e: &mut Expr,
        prog_mid: MethodId,
        math_ty: TypeId,
        locals: &mut Vec<LocalDecl>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        match &mut e.kind {
            ExprKind::IfExpr { cond, then, else_ } => {
                changed |= walk_expr(cond, prog_mid, math_ty, locals, fuel, depth + 1);
                changed |= walk_kblock(then, prog_mid, math_ty, locals, fuel, depth + 1);
                changed |= walk_kblock(else_, prog_mid, math_ty, locals, fuel, depth + 1);
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                changed |= walk_kblock(body, prog_mid, math_ty, locals, fuel, depth + 1);
                for c in catches {
                    changed |= walk_kblock(&mut c.body, prog_mid, math_ty, locals, fuel, depth + 1);
                }
                if let Some(f) = finally {
                    changed |= walk_stmts(f, prog_mid, math_ty, locals, fuel, depth + 1);
                }
            }
            ExprKind::Run(b) => {
                changed |= walk_kblock(b, prog_mid, math_ty, locals, fuel, depth + 1);
            }
            ExprKind::KLambda(kl) => {
                changed |= walk_kblock(&mut kl.body, prog_mid, math_ty, locals, fuel, depth + 1);
            }
            ExprKind::Lambda { body, .. } => match body {
                dexrs_ast::LambdaBody::Expr(inner) => {
                    changed |= walk_expr(inner, prog_mid, math_ty, locals, fuel, depth + 1);
                }
                dexrs_ast::LambdaBody::Block(list) => {
                    changed |= walk_stmts(list, prog_mid, math_ty, locals, fuel, depth + 1);
                }
            },
            ExprKind::When(w) => {
                if let Some(s) = &mut w.subject {
                    changed |= walk_expr(&mut s.e, prog_mid, math_ty, locals, fuel, depth + 1);
                }
                for arm in &mut w.arms {
                    changed |=
                        walk_kblock(&mut arm.body, prog_mid, math_ty, locals, fuel, depth + 1);
                }
                if let Some(el) = &mut w.else_ {
                    changed |= walk_kblock(el, prog_mid, math_ty, locals, fuel, depth + 1);
                }
            }
            _ => {
                e.for_each_child_mut(|c| {
                    changed |= walk_expr(c, prog_mid, math_ty, locals, fuel, depth + 1);
                });
            }
        }

        let const_step = match &e.kind {
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(m),
                kind: InvokeKind::Static,
                args,
                ..
            } if *m == prog_mid && args.len() == 3 => match args.get(2).map(|a| &a.kind) {
                Some(ExprKind::Lit(Literal::Int(st))) if *st != 0 && *st != i32::MIN => Some(*st),
                _ => None,
            },
            _ => None,
        };
        if let Some(step) = const_step {
            if LocalId::from_index(locals.len() + 1).is_some() {
                let prov = e.prov;
                if let ExprKind::Call { args, .. } = &mut e.kind {
                    let _ = args.pop(); // step
                    if let (Some(end), Some(start)) = (args.pop(), args.pop()) {
                        if let Some(rep) =
                            build_prog_last_expr(start, end, step, math_ty, locals, prov)
                        {
                            *e = rep;
                            changed = true;
                        }
                    }
                }
            }
        }
        changed
    }

    fn walk_kblock(
        b: &mut KBlock,
        prog_mid: MethodId,
        math_ty: TypeId,
        locals: &mut Vec<LocalDecl>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        let mut changed = walk_stmts(&mut b.stmts, prog_mid, math_ty, locals, fuel, depth + 1);
        if let Some(v) = &mut b.value {
            changed |= walk_expr(v, prog_mid, math_ty, locals, fuel, depth + 1);
        }
        changed
    }

    fn walk_stmts(
        stmts: &mut [Stmt],
        prog_mid: MethodId,
        math_ty: TypeId,
        locals: &mut Vec<LocalDecl>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        for st in stmts {
            if fuel.is_exhausted() {
                break;
            }
            crate::pass::exprs::stmt_for_each_expr_mut(st, &mut |e: &mut Expr| {
                changed |= walk_expr(e, prog_mid, math_ty, locals, fuel, depth + 1);
            });
            crate::pass::exprs::stmt_for_each_child_list_mut(st, &mut |list| {
                changed |= walk_stmts(list, prog_mid, math_ty, locals, fuel, depth + 1);
            });
        }
        changed
    }

    walk_stmts(
        &mut body.stmts,
        prog_mid,
        math_ty,
        &mut body.locals,
        fuel,
        0,
    )
}

/// Extracts a non-null element `JType` from a Kotlin `Array<E>` `KmType` when `E` is non-null
/// (e.g. `Array<IntArray>` -> `IntArray`, `Array<String>` -> `String`, `Array<T>` -> `TypeVar(T)`).
fn km_array_non_null_elem(
    km_ty: &crate::km::KmType,
    type_params: &[crate::km::KmTypeParameter],
    program: &Program<'_>,
) -> Option<JType> {
    let crate::km::KmClassifier::Class(cls_name) = &km_ty.classifier else {
        return None;
    };
    if cls_name != "kotlin/Array" {
        return None;
    }
    let [crate::km::KmTypeProjection::Type { type_: elem_kt, .. }] = km_ty.arguments.as_slice()
    else {
        return None;
    };
    if elem_kt.is_nullable() || elem_kt.flexible_type_upper_bound.is_some() {
        return None;
    }
    let s = program.symbols();
    match &elem_kt.classifier {
        crate::km::KmClassifier::Class(name) => {
            if let Some(p) = match name.as_str() {
                "kotlin/IntArray" => Some(Prim::Int),
                "kotlin/LongArray" => Some(Prim::Long),
                "kotlin/ByteArray" => Some(Prim::Byte),
                "kotlin/ShortArray" => Some(Prim::Short),
                "kotlin/CharArray" => Some(Prim::Char),
                "kotlin/FloatArray" => Some(Prim::Float),
                "kotlin/DoubleArray" => Some(Prim::Double),
                "kotlin/BooleanArray" => Some(Prim::Boolean),
                _ => None,
            } {
                return Some(JType::Array(Box::new(JType::Prim(p))));
            }
            let (desc, _) = crate::pass::metadata::km_ast::kotlin_class_to_jvm(name);
            let tid = s.lookup_type(&desc)?;
            Some(JType::class(tid))
        }
        crate::km::KmClassifier::TypeParameter(tp_id) => {
            let tp = type_params.iter().find(|t| t.id == *tp_id)?;
            if !tp.flags.is_reified() {
                return None;
            }
            Some(JType::TypeVar {
                owner: dexrs_ast::JTypeVarOwner::Synth,
                index: u16::try_from(*tp_id).unwrap_or(0),
                name: tp.name.clone().into_boxed_str(),
            })
        }
        crate::km::KmClassifier::TypeAlias(_) => None,
    }
}

fn array_lit_elem_is_non_null(e: &Expr, locals: &[LocalDecl], elem_ty: &JType) -> bool {
    match &e.kind {
        ExprKind::Lit(Literal::Null) => false,
        ExprKind::Lit(_)
        | ExprKind::ArrayLit(_)
        | ExprKind::NewArray { .. }
        | ExprKind::New { .. }
        | ExprKind::KNew(_)
        | ExprKind::StringTemplate(_)
        | ExprKind::NotNull(_)
        | ExprKind::NotNullCast { .. } => true,
        ExprKind::Local(l) => locals.get(l.index()).is_some_and(|d| {
            d.ty.is_primitive()
                || matches!(
                    (&d.ty, elem_ty),
                    (
                        JType::TypeVar { name: n1, .. },
                        JType::TypeVar { name: n2, .. }
                    ) if n1 == n2
                )
                || d.kotlin.as_ref().is_some_and(|kl| {
                    !kl.ty.nullable
                        && matches!(
                            (&kl.ty.ty, elem_ty),
                            (
                                JType::TypeVar { name: n1, .. },
                                JType::TypeVar { name: n2, .. }
                            ) if n1 == n2
                        )
                })
        }),
        _ => e.ty.is_primitive(),
    }
}

fn rewrite_array_lit_to_typed(
    arg: &mut Expr,
    elem_ty: JType,
    class_ty: TypeId,
    allow_type_var: bool,
    locals: &[LocalDecl],
) -> bool {
    let (arr_ty, elems): (&JType, &[Expr]) = match &arg.kind {
        ExprKind::ArrayLit(elems) => (&arg.ty, elems.as_slice()),
        ExprKind::NewArray {
            ty,
            init: Some(elems),
            ..
        } => (ty, elems.as_slice()),
        _ => return false,
    };
    let JType::Array(arr_elem) = arr_ty else {
        return false;
    };
    if arr_elem.is_primitive() {
        return false;
    }
    let is_tv = matches!(elem_ty, JType::TypeVar { .. });
    if !is_tv {
        if **arr_elem != elem_ty {
            return false;
        }
    } else if !allow_type_var {
        return false;
    }
    if !elems
        .iter()
        .all(|el| array_lit_elem_is_non_null(el, locals, &elem_ty))
    {
        return false;
    }
    let prov = arg.prov;
    let ty = arg.ty.clone();
    let (ExprKind::ArrayLit(taken)
    | ExprKind::NewArray {
        init: Some(taken), ..
    }) = std::mem::replace(&mut arg.kind, ExprKind::Lit(Literal::Null))
    else {
        return false;
    };
    *arg = Expr::new(
        ExprKind::SynthCall {
            class: class_ty,
            recv: None,
            name: "kotlin.arrayOf".into(),
            type_args: vec![elem_ty],
            args: taken,
        },
        ty,
        prov,
    );
    true
}

/// Rewrites `ArrayLit` (which always prints as `arrayOf<E?>(...)`) into `kotlin.arrayOf<E>(...)`
/// when passed to a Kotlin parameter expecting invariant non-null `Array<E>` (e.g. `Array<IntArray>`)
/// or returned from a method expecting `Array<T>` (e.g. `inline fun <reified T> pairArray`).
fn fix_non_null_array_lits(
    body: &mut Body,
    method: Option<MethodId>,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> bool {
    let Some(planned) = kotlin_planned(scope) else {
        return false;
    };
    let program = scope.program();
    let class_ty = scope.class();

    // Enclosing method's `Array<E>` return element type (if any).
    let ret_array_elem: Option<JType> = method
        .and_then(|mid| {
            planned
                .program
                .decl_of_method(mid)
                .and_then(|d| planned.program.index().function(d))
        })
        .and_then(|km_fn| {
            km_array_non_null_elem(&km_fn.return_type, &km_fn.type_parameters, program)
        });

    fn callee_array_params(
        mid: MethodId,
        program: &Program<'_>,
        planned: &KotlinPlanned,
    ) -> Option<(usize, Vec<Option<JType>>)> {
        let km_fn = planned
            .program
            .decl_of_method(mid)
            .and_then(|d| planned.program.index().function(d))
            .or_else(|| {
                planned
                    .program
                    .library()
                    .method(mid)
                    .and_then(|d| planned.program.library().function(d))
            })?;
        let ext_off = usize::from(km_fn.receiver_parameter_type.is_some());
        let mut out = Vec::with_capacity(km_fn.value_parameters.len());
        let mut any = false;
        for vp in &km_fn.value_parameters {
            let elem = km_array_non_null_elem(&vp.type_, &km_fn.type_parameters, program)
                .filter(|t| !matches!(t, JType::TypeVar { .. }));
            if elem.is_some() {
                any = true;
            }
            out.push(elem);
        }
        any.then_some((ext_off, out))
    }

    fn walk_expr(
        e: &mut Expr,
        class_ty: TypeId,
        program: &Program<'_>,
        planned: &KotlinPlanned,
        ret_array_elem: Option<&JType>,
        locals: &[LocalDecl],
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        match &mut e.kind {
            ExprKind::IfExpr { cond, then, else_ } => {
                changed |= walk_expr(
                    cond,
                    class_ty,
                    program,
                    planned,
                    ret_array_elem,
                    locals,
                    fuel,
                    depth + 1,
                );
                changed |= walk_kblock(
                    then,
                    class_ty,
                    program,
                    planned,
                    ret_array_elem,
                    locals,
                    fuel,
                    depth + 1,
                );
                changed |= walk_kblock(
                    else_,
                    class_ty,
                    program,
                    planned,
                    ret_array_elem,
                    locals,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                changed |= walk_kblock(
                    body,
                    class_ty,
                    program,
                    planned,
                    ret_array_elem,
                    locals,
                    fuel,
                    depth + 1,
                );
                for c in catches {
                    changed |= walk_kblock(
                        &mut c.body,
                        class_ty,
                        program,
                        planned,
                        ret_array_elem,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(f) = finally {
                    changed |= walk_stmts(
                        f,
                        class_ty,
                        program,
                        planned,
                        ret_array_elem,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
            }
            ExprKind::Run(b) => {
                changed |= walk_kblock(
                    b,
                    class_ty,
                    program,
                    planned,
                    ret_array_elem,
                    locals,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::KLambda(kl) => {
                changed |= walk_kblock(
                    &mut kl.body,
                    class_ty,
                    program,
                    planned,
                    None,
                    locals,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::Lambda { body, .. } => match body {
                dexrs_ast::LambdaBody::Expr(inner) => {
                    changed |= walk_expr(
                        inner,
                        class_ty,
                        program,
                        planned,
                        None,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
                dexrs_ast::LambdaBody::Block(list) => {
                    changed |= walk_stmts(
                        list,
                        class_ty,
                        program,
                        planned,
                        None,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
            },
            ExprKind::When(w) => {
                if let Some(s) = &mut w.subject {
                    changed |= walk_expr(
                        &mut s.e,
                        class_ty,
                        program,
                        planned,
                        ret_array_elem,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
                for arm in &mut w.arms {
                    changed |= walk_kblock(
                        &mut arm.body,
                        class_ty,
                        program,
                        planned,
                        ret_array_elem,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(el) = &mut w.else_ {
                    changed |= walk_kblock(
                        el,
                        class_ty,
                        program,
                        planned,
                        ret_array_elem,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
            }
            _ => {
                e.for_each_child_mut(|c| {
                    changed |= walk_expr(
                        c,
                        class_ty,
                        program,
                        planned,
                        ret_array_elem,
                        locals,
                        fuel,
                        depth + 1,
                    );
                });
            }
        }

        match &mut e.kind {
            ExprKind::Call {
                recv,
                target: InvokeTarget::Method(mid),
                args,
                ..
            } => {
                if let Some((ext_off, elems)) = callee_array_params(*mid, program, planned) {
                    let arg_off = if recv.is_none() { ext_off } else { 0 };
                    for (i, elem_opt) in elems.into_iter().enumerate() {
                        if let (Some(elem_ty), Some(arg)) = (elem_opt, args.get_mut(arg_off + i)) {
                            changed |=
                                rewrite_array_lit_to_typed(arg, elem_ty, class_ty, false, locals);
                        }
                    }
                }
            }
            ExprKind::KCall(kc) => {
                if let Some((_, elems)) = callee_array_params(kc.target, program, planned) {
                    for arg in &mut kc.args {
                        if let Some(Some(elem_ty)) = elems.get(arg.param as usize) {
                            changed |= rewrite_array_lit_to_typed(
                                &mut arg.value,
                                elem_ty.clone(),
                                class_ty,
                                false,
                                locals,
                            );
                        }
                    }
                }
            }
            _ => {}
        }
        changed
    }

    fn walk_kblock(
        b: &mut KBlock,
        class_ty: TypeId,
        program: &Program<'_>,
        planned: &KotlinPlanned,
        ret_array_elem: Option<&JType>,
        locals: &[LocalDecl],
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        let mut changed = walk_stmts(
            &mut b.stmts,
            class_ty,
            program,
            planned,
            ret_array_elem,
            locals,
            fuel,
            depth + 1,
        );
        if let Some(v) = &mut b.value {
            changed |= walk_expr(
                v,
                class_ty,
                program,
                planned,
                ret_array_elem,
                locals,
                fuel,
                depth + 1,
            );
        }
        changed
    }

    fn walk_stmts(
        stmts: &mut [Stmt],
        class_ty: TypeId,
        program: &Program<'_>,
        planned: &KotlinPlanned,
        ret_array_elem: Option<&JType>,
        locals: &[LocalDecl],
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        for st in stmts {
            if fuel.is_exhausted() {
                break;
            }
            if let (Stmt::Return(Some(ret_e)), Some(elem_ty)) = (&mut *st, ret_array_elem) {
                changed |=
                    rewrite_array_lit_to_typed(ret_e, elem_ty.clone(), class_ty, true, locals);
            }
            crate::pass::exprs::stmt_for_each_expr_mut(st, &mut |e: &mut Expr| {
                changed |= walk_expr(
                    e,
                    class_ty,
                    program,
                    planned,
                    ret_array_elem,
                    locals,
                    fuel,
                    depth + 1,
                );
            });
            crate::pass::exprs::stmt_for_each_child_list_mut(st, &mut |list| {
                changed |= walk_stmts(
                    list,
                    class_ty,
                    program,
                    planned,
                    ret_array_elem,
                    locals,
                    fuel,
                    depth + 1,
                );
            });
        }
        changed
    }

    walk_stmts(
        &mut body.stmts,
        class_ty,
        program,
        planned,
        ret_array_elem.as_ref(),
        &body.locals,
        fuel,
        0,
    )
}

/// Rewrites deprecated 1-arg `String.toUpperCase(locale)` / `String.toLowerCase(locale)` calls
/// (whose argument is not a direct `Locale.ROOT` field, which the printer already prints as
/// `.uppercase()` / `.lowercase()`) into `ExprKind::SynthCall` `s.uppercase(locale)` /
/// `s.lowercase(locale)`. Must run AFTER `hoist_nullable_field_derefs` (which hoists `Locale.ROOT`
/// into a temporary local on nullable-field receivers like `Account.getLabel`).
pub(crate) fn rewrite_deprecated_case_calls(
    body: &mut Body,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> bool {
    let program = scope.program();
    let s = program.symbols();
    let Some(str_ty) = s.lookup_type("Ljava/lang/String;") else {
        return false;
    };
    let Some(case_proto) = s.lookup_proto_desc("(Ljava/util/Locale;)Ljava/lang/String;") else {
        return false;
    };
    let upper_m = s.lookup_method(str_ty, "toUpperCase", case_proto);
    let lower_m = s.lookup_method(str_ty, "toLowerCase", case_proto);
    if upper_m.is_none() && lower_m.is_none() {
        return false;
    }

    fn is_direct_locale_root(e: &Expr, program: &Program<'_>) -> bool {
        let ExprKind::Field { obj: None, field } = &e.kind else {
            return false;
        };
        let s = program.symbols();
        s.get_field(*field).is_some_and(|f| {
            s.type_desc(f.class) == "Ljava/util/Locale;" && s.get_string(f.name) == Some("ROOT")
        })
    }

    fn walk_expr(
        e: &mut Expr,
        str_ty: TypeId,
        upper_m: Option<MethodId>,
        lower_m: Option<MethodId>,
        program: &Program<'_>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        match &mut e.kind {
            ExprKind::IfExpr { cond, then, else_ } => {
                changed |= walk_expr(cond, str_ty, upper_m, lower_m, program, fuel, depth + 1);
                changed |= walk_kblock(then, str_ty, upper_m, lower_m, program, fuel, depth + 1);
                changed |= walk_kblock(else_, str_ty, upper_m, lower_m, program, fuel, depth + 1);
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                changed |= walk_kblock(body, str_ty, upper_m, lower_m, program, fuel, depth + 1);
                for c in catches {
                    changed |= walk_kblock(
                        &mut c.body,
                        str_ty,
                        upper_m,
                        lower_m,
                        program,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(f) = finally {
                    changed |= walk_stmts(f, str_ty, upper_m, lower_m, program, fuel, depth + 1);
                }
            }
            ExprKind::Run(b) => {
                changed |= walk_kblock(b, str_ty, upper_m, lower_m, program, fuel, depth + 1);
            }
            ExprKind::KLambda(kl) => {
                changed |= walk_kblock(
                    &mut kl.body,
                    str_ty,
                    upper_m,
                    lower_m,
                    program,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::Lambda { body, .. } => match body {
                dexrs_ast::LambdaBody::Expr(inner) => {
                    changed |= walk_expr(inner, str_ty, upper_m, lower_m, program, fuel, depth + 1);
                }
                dexrs_ast::LambdaBody::Block(list) => {
                    changed |= walk_stmts(list, str_ty, upper_m, lower_m, program, fuel, depth + 1);
                }
            },
            ExprKind::When(w) => {
                if let Some(s) = &mut w.subject {
                    changed |=
                        walk_expr(&mut s.e, str_ty, upper_m, lower_m, program, fuel, depth + 1);
                }
                for arm in &mut w.arms {
                    changed |= walk_kblock(
                        &mut arm.body,
                        str_ty,
                        upper_m,
                        lower_m,
                        program,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(el) = &mut w.else_ {
                    changed |= walk_kblock(el, str_ty, upper_m, lower_m, program, fuel, depth + 1);
                }
            }
            _ => {
                e.for_each_child_mut(|c| {
                    changed |= walk_expr(c, str_ty, upper_m, lower_m, program, fuel, depth + 1);
                });
            }
        }

        let mapped_name = match &e.kind {
            ExprKind::Call {
                recv: Some(_),
                target: InvokeTarget::Method(m),
                kind: InvokeKind::Virtual,
                args,
                ..
            } if args.len() == 1
                && !args
                    .first()
                    .is_some_and(|a| is_direct_locale_root(a, program)) =>
            {
                if upper_m == Some(*m) {
                    Some("uppercase")
                } else if lower_m == Some(*m) {
                    Some("lowercase")
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(new_name) = mapped_name {
            if let ExprKind::Call { recv, args, .. } = &mut e.kind {
                let r = recv.take();
                let a = std::mem::take(args);
                e.kind = ExprKind::SynthCall {
                    class: str_ty,
                    recv: r,
                    name: new_name.into(),
                    type_args: Vec::new(),
                    args: a,
                };
                changed = true;
            }
        }
        changed
    }

    fn walk_kblock(
        b: &mut KBlock,
        str_ty: TypeId,
        upper_m: Option<MethodId>,
        lower_m: Option<MethodId>,
        program: &Program<'_>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        let mut changed = walk_stmts(
            &mut b.stmts,
            str_ty,
            upper_m,
            lower_m,
            program,
            fuel,
            depth + 1,
        );
        if let Some(v) = &mut b.value {
            changed |= walk_expr(v, str_ty, upper_m, lower_m, program, fuel, depth + 1);
        }
        changed
    }

    fn walk_stmts(
        stmts: &mut [Stmt],
        str_ty: TypeId,
        upper_m: Option<MethodId>,
        lower_m: Option<MethodId>,
        program: &Program<'_>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        for st in stmts {
            if fuel.is_exhausted() {
                break;
            }
            crate::pass::exprs::stmt_for_each_expr_mut(st, &mut |e: &mut Expr| {
                changed |= walk_expr(e, str_ty, upper_m, lower_m, program, fuel, depth + 1);
            });
            crate::pass::exprs::stmt_for_each_child_list_mut(st, &mut |list| {
                changed |= walk_stmts(list, str_ty, upper_m, lower_m, program, fuel, depth + 1);
            });
        }
        changed
    }

    walk_stmts(&mut body.stmts, str_ty, upper_m, lower_m, program, fuel, 0)
}

/// Rewrites static calls to program Kotlin facade functions whose Kotlin metadata name differs
/// from their printed JVM/alias name (`@JvmName("sumInts") fun sum(...)`, `@JvmName("m12") fun
/// long(...)`), excluding value-class mangled functions (`name-hash`). Runs AFTER legalise Steps
/// 3–9 so argument conversions (e.g. `'\n'.code`) have already been inserted using the real
/// `MethodId`.
pub(crate) fn rewrite_jvm_name_facade_calls(
    body: &mut Body,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> bool {
    let Some(planned) = kotlin_planned(scope) else {
        return false;
    };
    let program = scope.program();
    let class_ty = scope.class();
    let aliases = scope.facts().plan.aliases();
    let plan = scope.facts().plan;

    fn type_package_dotted(s: &dexrs_model::Symbols, ty: TypeId) -> String {
        let desc = s.type_desc(ty);
        let Some(inner) = desc.strip_prefix('L').and_then(|d| d.strip_suffix(';')) else {
            return String::new();
        };
        match inner.rsplit_once('/') {
            Some((pkg, _)) => pkg.replace('/', "."),
            None => String::new(),
        }
    }

    fn walk_expr(
        e: &mut Expr,
        class_ty: TypeId,
        program: &Program<'_>,
        planned: &KotlinPlanned,
        plan: &dexrs_idioms::Plan,
        aliases: &dexrs_ast::AliasTable,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        match &mut e.kind {
            ExprKind::IfExpr { cond, then, else_ } => {
                changed |= walk_expr(
                    cond,
                    class_ty,
                    program,
                    planned,
                    plan,
                    aliases,
                    fuel,
                    depth + 1,
                );
                changed |= walk_kblock(
                    then,
                    class_ty,
                    program,
                    planned,
                    plan,
                    aliases,
                    fuel,
                    depth + 1,
                );
                changed |= walk_kblock(
                    else_,
                    class_ty,
                    program,
                    planned,
                    plan,
                    aliases,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                changed |= walk_kblock(
                    body,
                    class_ty,
                    program,
                    planned,
                    plan,
                    aliases,
                    fuel,
                    depth + 1,
                );
                for c in catches {
                    changed |= walk_kblock(
                        &mut c.body,
                        class_ty,
                        program,
                        planned,
                        plan,
                        aliases,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(f) = finally {
                    changed |= walk_stmts(
                        f,
                        class_ty,
                        program,
                        planned,
                        plan,
                        aliases,
                        fuel,
                        depth + 1,
                    );
                }
            }
            ExprKind::Run(b) => {
                changed |= walk_kblock(
                    b,
                    class_ty,
                    program,
                    planned,
                    plan,
                    aliases,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::KLambda(kl) => {
                changed |= walk_kblock(
                    &mut kl.body,
                    class_ty,
                    program,
                    planned,
                    plan,
                    aliases,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::Lambda { body, .. } => match body {
                dexrs_ast::LambdaBody::Expr(inner) => {
                    changed |= walk_expr(
                        inner,
                        class_ty,
                        program,
                        planned,
                        plan,
                        aliases,
                        fuel,
                        depth + 1,
                    );
                }
                dexrs_ast::LambdaBody::Block(list) => {
                    changed |= walk_stmts(
                        list,
                        class_ty,
                        program,
                        planned,
                        plan,
                        aliases,
                        fuel,
                        depth + 1,
                    );
                }
            },
            ExprKind::When(w) => {
                if let Some(s) = &mut w.subject {
                    changed |= walk_expr(
                        &mut s.e,
                        class_ty,
                        program,
                        planned,
                        plan,
                        aliases,
                        fuel,
                        depth + 1,
                    );
                }
                for arm in &mut w.arms {
                    changed |= walk_kblock(
                        &mut arm.body,
                        class_ty,
                        program,
                        planned,
                        plan,
                        aliases,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(el) = &mut w.else_ {
                    changed |= walk_kblock(
                        el,
                        class_ty,
                        program,
                        planned,
                        plan,
                        aliases,
                        fuel,
                        depth + 1,
                    );
                }
            }
            _ => {
                e.for_each_child_mut(|c| {
                    changed |= walk_expr(
                        c,
                        class_ty,
                        program,
                        planned,
                        plan,
                        aliases,
                        fuel,
                        depth + 1,
                    );
                });
            }
        }

        let synth_info = match &e.kind {
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(mid),
                kind: InvokeKind::Static,
                ..
            } => {
                let s = program.symbols();
                s.get_method(*mid).and_then(|msym| {
                    let mname = s.get_string(msym.name)?;
                    if mname.contains('-') || mname.contains('$') {
                        return None;
                    }
                    let kf = planned
                        .program
                        .decl_of_method(*mid)
                        .and_then(|d| planned.program.index().function(d))?;
                    if kf.receiver_parameter_type.is_some()
                        || kf.name.is_empty()
                        || kf.name.contains('$')
                    {
                        return None;
                    }
                    let printed_alias = aliases.method_name(s, *mid);
                    if kf.name == printed_alias && kf.name == mname {
                        return None;
                    }
                    let owner_ty = msym.class;
                    let cid = program.class_id(owner_ty)?;
                    let is_facade = planned.program.metadata(cid).is_some_and(|meta| {
                        matches!(
                            meta.metadata,
                            crate::metadata::KotlinMetadata::FileFacade(_)
                                | crate::metadata::KotlinMetadata::MultiFileClassFacade(_)
                                | crate::metadata::KotlinMetadata::MultiFileClassPart { .. }
                        )
                    }) && plan
                        .unit_of(cid)
                        .is_some_and(|u| planned.units.is_kotlin_unit(u));
                    if !is_facade {
                        return None;
                    }
                    let pkg = type_package_dotted(s, owner_ty);
                    let cur_pkg = type_package_dotted(s, class_ty);
                    let synth_name = if owner_ty == class_ty {
                        kf.name.clone().into_boxed_str()
                    } else if !pkg.is_empty() {
                        format!("{pkg}.{}", kf.name).into_boxed_str()
                    } else if cur_pkg.is_empty() {
                        kf.name.clone().into_boxed_str()
                    } else {
                        return None;
                    };
                    Some((owner_ty, synth_name))
                })
            }
            _ => None,
        };
        if let Some((owner_ty, synth_name)) = synth_info {
            if let ExprKind::Call { args, .. } = &mut e.kind {
                let taken = std::mem::take(args);
                e.kind = ExprKind::SynthCall {
                    class: owner_ty,
                    recv: None,
                    name: synth_name,
                    type_args: Vec::new(),
                    args: taken,
                };
                changed = true;
            }
        }
        changed
    }

    fn walk_kblock(
        b: &mut KBlock,
        class_ty: TypeId,
        program: &Program<'_>,
        planned: &KotlinPlanned,
        plan: &dexrs_idioms::Plan,
        aliases: &dexrs_ast::AliasTable,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        let mut changed = walk_stmts(
            &mut b.stmts,
            class_ty,
            program,
            planned,
            plan,
            aliases,
            fuel,
            depth + 1,
        );
        if let Some(v) = &mut b.value {
            changed |= walk_expr(
                v,
                class_ty,
                program,
                planned,
                plan,
                aliases,
                fuel,
                depth + 1,
            );
        }
        changed
    }

    fn walk_stmts(
        stmts: &mut [Stmt],
        class_ty: TypeId,
        program: &Program<'_>,
        planned: &KotlinPlanned,
        plan: &dexrs_idioms::Plan,
        aliases: &dexrs_ast::AliasTable,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        for st in stmts {
            if fuel.is_exhausted() {
                break;
            }
            crate::pass::exprs::stmt_for_each_expr_mut(st, &mut |e: &mut Expr| {
                changed |= walk_expr(
                    e,
                    class_ty,
                    program,
                    planned,
                    plan,
                    aliases,
                    fuel,
                    depth + 1,
                );
            });
            crate::pass::exprs::stmt_for_each_child_list_mut(st, &mut |list| {
                changed |= walk_stmts(
                    list,
                    class_ty,
                    program,
                    planned,
                    plan,
                    aliases,
                    fuel,
                    depth + 1,
                );
            });
        }
        changed
    }

    walk_stmts(
        &mut body.stmts,
        class_ty,
        program,
        planned,
        plan,
        aliases,
        fuel,
        0,
    )
}

/// Expands `@PublishedApi internal` `CloseableKt.closeFinally(closeable, cause)` calls (inlined
/// by kotlinc for `Closeable.use { ... }`) into their exact public-API Kotlin body:
/// - `closeFinally(c, null)` -> `if (c !== null) { c.close() }`
/// - `closeFinally(c, th)` ->
///   `if (c !== null) { if (th === null) { c.close() } else { try { c.close() } catch (e: Throwable) { if (th !== e) { th.addSuppressed(e) } } } }`
fn expand_close_finally(body: &mut Body, scope: &Scope<'_>, fuel: &mut Fuel) -> bool {
    let program = scope.program();
    let s = program.symbols();
    let Some(ck_ty) = s.lookup_type("Lkotlin/io/CloseableKt;") else {
        return false;
    };
    let Some(cf_proto) = s.lookup_proto_desc("(Ljava/io/Closeable;Ljava/lang/Throwable;)V") else {
        return false;
    };
    let Some(cf_mid) = s.lookup_method(ck_ty, "closeFinally", cf_proto) else {
        return false;
    };
    let Some(closeable_ty) = s.lookup_type("Ljava/io/Closeable;") else {
        return false;
    };
    let throwable_ty = program.throwable_type();
    let close_mid = s
        .lookup_proto_desc("()V")
        .and_then(|p| s.lookup_method(closeable_ty, "close", p));
    let add_supp_mid = s
        .lookup_proto_desc("(Ljava/lang/Throwable;)V")
        .and_then(|p| s.lookup_method(throwable_ty, "addSuppressed", p));

    fn make_close_stmt(
        c_expr: Expr,
        closeable_ty: TypeId,
        close_mid: Option<MethodId>,
        prov: Option<dexrs_ast::Provenance>,
    ) -> Stmt {
        let call = match close_mid {
            Some(mid) => Expr::new(
                ExprKind::Call {
                    recv: Some(Box::new(c_expr)),
                    target: InvokeTarget::Method(mid),
                    kind: InvokeKind::Interface,
                    type_args: Vec::new(),
                    args: Vec::new(),
                },
                JType::VOID,
                prov,
            ),
            None => Expr::new(
                ExprKind::ExternCall {
                    class: closeable_ty,
                    recv: Some(Box::new(c_expr)),
                    kind: InvokeKind::Interface,
                    name: "close".into(),
                    descriptor: "()V".into(),
                    type_args: Vec::new(),
                    args: Vec::new(),
                },
                JType::VOID,
                prov,
            ),
        };
        Stmt::Expr(call)
    }

    fn make_add_suppressed_stmt(
        th_expr: Expr,
        ex_expr: Expr,
        throwable_ty: TypeId,
        add_supp_mid: Option<MethodId>,
        prov: Option<dexrs_ast::Provenance>,
    ) -> Stmt {
        let call = match add_supp_mid {
            Some(mid) => Expr::new(
                ExprKind::Call {
                    recv: Some(Box::new(th_expr)),
                    target: InvokeTarget::Method(mid),
                    kind: InvokeKind::Virtual,
                    type_args: Vec::new(),
                    args: vec![ex_expr],
                },
                JType::VOID,
                prov,
            ),
            None => Expr::new(
                ExprKind::ExternCall {
                    class: throwable_ty,
                    recv: Some(Box::new(th_expr)),
                    kind: InvokeKind::Virtual,
                    name: "addSuppressed".into(),
                    descriptor: "(Ljava/lang/Throwable;)V".into(),
                    type_args: Vec::new(),
                    args: vec![ex_expr],
                },
                JType::VOID,
                prov,
            ),
        };
        Stmt::Expr(call)
    }

    fn extract_close_finally(
        s: &mut Stmt,
        cf_mid: MethodId,
        locals_len: usize,
    ) -> Option<(Expr, Expr, Option<dexrs_ast::Provenance>)> {
        let Stmt::Expr(e) = s else {
            return None;
        };
        let prov = e.prov;
        let needed_for = |closeable: &Expr, cause: &Expr| -> usize {
            let need_c = usize::from(!matches!(closeable.kind, ExprKind::Local(_)));
            if matches!(cause.kind, ExprKind::Lit(Literal::Null)) {
                need_c
            } else {
                let need_th = usize::from(!matches!(cause.kind, ExprKind::Local(_)));
                need_c + need_th + 1
            }
        };
        match &mut e.kind {
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(m),
                kind: InvokeKind::Static,
                args,
                ..
            } if *m == cf_mid && args.len() == 2 => {
                let [a0, a1] = args.as_slice() else {
                    return None;
                };
                let needed = needed_for(a0, a1);
                if needed > 0 && LocalId::from_index(locals_len + needed - 1).is_none() {
                    return None;
                }
                let cause = args.pop()?;
                let closeable = args.pop()?;
                Some((closeable, cause, prov))
            }
            ExprKind::KCall(kc)
                if kc.target == cf_mid && kc.recv.is_some() && kc.args.len() == 1 =>
            {
                let closeable_ref = kc.recv.as_ref()?;
                let [a0] = kc.args.as_slice() else {
                    return None;
                };
                let needed = needed_for(closeable_ref, &a0.value);
                if needed > 0 && LocalId::from_index(locals_len + needed - 1).is_none() {
                    return None;
                }
                let cause = kc.args.pop()?.value;
                let closeable = kc.recv.take()?;
                Some((closeable, cause, prov))
            }
            _ => None,
        }
    }

    fn build_close_finally_stmt(
        closeable: Expr,
        cause: Expr,
        prov: Option<dexrs_ast::Provenance>,
        closeable_ty: TypeId,
        throwable_ty: TypeId,
        close_mid: Option<MethodId>,
        add_supp_mid: Option<MethodId>,
        locals: &mut Vec<LocalDecl>,
    ) -> Option<Stmt> {
        let null_e = || Expr::new(ExprKind::Lit(Literal::Null), JType::Null, prov);
        let c_is_local = matches!(closeable.kind, ExprKind::Local(_));
        let cause_is_null = matches!(cause.kind, ExprKind::Lit(Literal::Null));
        let cause_is_local = matches!(cause.kind, ExprKind::Local(_));
        let needed = usize::from(!c_is_local)
            + if cause_is_null {
                0
            } else {
                usize::from(!cause_is_local) + 1
            };
        if needed > 0 && LocalId::from_index(locals.len() + needed - 1).is_none() {
            return None;
        }
        let mut prefix: Vec<Stmt> = Vec::new();
        let c_ref: Expr = if c_is_local {
            closeable
        } else {
            let cid = LocalId::from_index(locals.len())?;
            let cty = closeable.ty.clone();
            locals.push(LocalDecl::var(cty.clone()));
            prefix.push(Stmt::Declare {
                local: cid,
                init: Some(closeable),
            });
            Expr::new(ExprKind::Local(cid), cty, prov)
        };

        let inner = if matches!(cause.kind, ExprKind::Lit(Literal::Null)) {
            vec![make_close_stmt(
                c_ref.clone(),
                closeable_ty,
                close_mid,
                prov,
            )]
        } else {
            let th_ref: Expr = if matches!(cause.kind, ExprKind::Local(_)) {
                cause
            } else {
                let tid = LocalId::from_index(locals.len())?;
                let tty = cause.ty.clone();
                locals.push(LocalDecl::var(tty.clone()));
                prefix.push(Stmt::Declare {
                    local: tid,
                    init: Some(cause),
                });
                Expr::new(ExprKind::Local(tid), tty, prov)
            };
            let ex_id = LocalId::from_index(locals.len())?;
            locals.push(LocalDecl::var(JType::class(throwable_ty)));
            let ex_ref = Expr::new(ExprKind::Local(ex_id), JType::class(throwable_ty), prov);
            let add_supp = Stmt::If {
                cond: Expr::new(
                    ExprKind::Binary {
                        op: JBinOp::Ne,
                        l: Box::new(th_ref.clone()),
                        r: Box::new(ex_ref.clone()),
                    },
                    JType::BOOLEAN,
                    prov,
                ),
                then: vec![make_add_suppressed_stmt(
                    th_ref.clone(),
                    ex_ref,
                    throwable_ty,
                    add_supp_mid,
                    prov,
                )],
                else_: Vec::new(),
            };
            let try_close = Stmt::Try {
                resources: Vec::new(),
                body: vec![make_close_stmt(
                    c_ref.clone(),
                    closeable_ty,
                    close_mid,
                    prov,
                )],
                catches: vec![CatchClause {
                    types: vec![JType::class(throwable_ty)],
                    param: ex_id,
                    body: vec![add_supp],
                }],
                finally: None,
            };
            vec![Stmt::If {
                cond: Expr::new(
                    ExprKind::Binary {
                        op: JBinOp::Eq,
                        l: Box::new(th_ref),
                        r: Box::new(null_e()),
                    },
                    JType::BOOLEAN,
                    prov,
                ),
                then: vec![make_close_stmt(
                    c_ref.clone(),
                    closeable_ty,
                    close_mid,
                    prov,
                )],
                else_: vec![try_close],
            }]
        };

        let guarded = Stmt::If {
            cond: Expr::new(
                ExprKind::Binary {
                    op: JBinOp::Ne,
                    l: Box::new(c_ref),
                    r: Box::new(null_e()),
                },
                JType::BOOLEAN,
                prov,
            ),
            then: inner,
            else_: Vec::new(),
        };
        if prefix.is_empty() {
            Some(guarded)
        } else {
            prefix.push(guarded);
            Some(Stmt::Nested(prefix))
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_stmts(
        stmts: &mut [Stmt],
        cf_mid: MethodId,
        closeable_ty: TypeId,
        throwable_ty: TypeId,
        close_mid: Option<MethodId>,
        add_supp_mid: Option<MethodId>,
        locals: &mut Vec<LocalDecl>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        for st in stmts.iter_mut() {
            if fuel.is_exhausted() {
                break;
            }
            if let Some((closeable, cause, prov)) = extract_close_finally(st, cf_mid, locals.len())
            {
                if let Some(rep) = build_close_finally_stmt(
                    closeable,
                    cause,
                    prov,
                    closeable_ty,
                    throwable_ty,
                    close_mid,
                    add_supp_mid,
                    locals,
                ) {
                    *st = rep;
                    changed = true;
                    continue;
                }
            }
            crate::pass::exprs::stmt_for_each_child_list_mut(st, &mut |list| {
                changed |= walk_stmts(
                    list,
                    cf_mid,
                    closeable_ty,
                    throwable_ty,
                    close_mid,
                    add_supp_mid,
                    locals,
                    fuel,
                    depth + 1,
                );
            });
            crate::pass::exprs::stmt_for_each_expr_mut(st, &mut |e: &mut Expr| {
                changed |= walk_expr(
                    e,
                    cf_mid,
                    closeable_ty,
                    throwable_ty,
                    close_mid,
                    add_supp_mid,
                    locals,
                    fuel,
                    depth + 1,
                );
            });
        }
        changed
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_expr(
        e: &mut Expr,
        cf_mid: MethodId,
        closeable_ty: TypeId,
        throwable_ty: TypeId,
        close_mid: Option<MethodId>,
        add_supp_mid: Option<MethodId>,
        locals: &mut Vec<LocalDecl>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        match &mut e.kind {
            ExprKind::IfExpr { cond, then, else_ } => {
                changed |= walk_expr(
                    cond,
                    cf_mid,
                    closeable_ty,
                    throwable_ty,
                    close_mid,
                    add_supp_mid,
                    locals,
                    fuel,
                    depth + 1,
                );
                changed |= walk_kblock(
                    then,
                    cf_mid,
                    closeable_ty,
                    throwable_ty,
                    close_mid,
                    add_supp_mid,
                    locals,
                    fuel,
                    depth + 1,
                );
                changed |= walk_kblock(
                    else_,
                    cf_mid,
                    closeable_ty,
                    throwable_ty,
                    close_mid,
                    add_supp_mid,
                    locals,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                changed |= walk_kblock(
                    body,
                    cf_mid,
                    closeable_ty,
                    throwable_ty,
                    close_mid,
                    add_supp_mid,
                    locals,
                    fuel,
                    depth + 1,
                );
                for c in catches {
                    changed |= walk_kblock(
                        &mut c.body,
                        cf_mid,
                        closeable_ty,
                        throwable_ty,
                        close_mid,
                        add_supp_mid,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(f) = finally {
                    changed |= walk_stmts(
                        f,
                        cf_mid,
                        closeable_ty,
                        throwable_ty,
                        close_mid,
                        add_supp_mid,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
            }
            ExprKind::Run(b) => {
                changed |= walk_kblock(
                    b,
                    cf_mid,
                    closeable_ty,
                    throwable_ty,
                    close_mid,
                    add_supp_mid,
                    locals,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::KLambda(kl) => {
                changed |= walk_kblock(
                    &mut kl.body,
                    cf_mid,
                    closeable_ty,
                    throwable_ty,
                    close_mid,
                    add_supp_mid,
                    locals,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::Lambda { body, .. } => match body {
                dexrs_ast::LambdaBody::Expr(inner) => {
                    changed |= walk_expr(
                        inner,
                        cf_mid,
                        closeable_ty,
                        throwable_ty,
                        close_mid,
                        add_supp_mid,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
                dexrs_ast::LambdaBody::Block(list) => {
                    changed |= walk_stmts(
                        list,
                        cf_mid,
                        closeable_ty,
                        throwable_ty,
                        close_mid,
                        add_supp_mid,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
            },
            ExprKind::When(w) => {
                if let Some(s) = &mut w.subject {
                    changed |= walk_expr(
                        &mut s.e,
                        cf_mid,
                        closeable_ty,
                        throwable_ty,
                        close_mid,
                        add_supp_mid,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
                for arm in &mut w.arms {
                    changed |= walk_kblock(
                        &mut arm.body,
                        cf_mid,
                        closeable_ty,
                        throwable_ty,
                        close_mid,
                        add_supp_mid,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(el) = &mut w.else_ {
                    changed |= walk_kblock(
                        el,
                        cf_mid,
                        closeable_ty,
                        throwable_ty,
                        close_mid,
                        add_supp_mid,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
            }
            _ => {
                e.for_each_child_mut(|c| {
                    changed |= walk_expr(
                        c,
                        cf_mid,
                        closeable_ty,
                        throwable_ty,
                        close_mid,
                        add_supp_mid,
                        locals,
                        fuel,
                        depth + 1,
                    );
                });
            }
        }
        changed
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_kblock(
        b: &mut KBlock,
        cf_mid: MethodId,
        closeable_ty: TypeId,
        throwable_ty: TypeId,
        close_mid: Option<MethodId>,
        add_supp_mid: Option<MethodId>,
        locals: &mut Vec<LocalDecl>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        let mut changed = walk_stmts(
            &mut b.stmts,
            cf_mid,
            closeable_ty,
            throwable_ty,
            close_mid,
            add_supp_mid,
            locals,
            fuel,
            depth + 1,
        );
        if let Some(v) = &mut b.value {
            changed |= walk_expr(
                v,
                cf_mid,
                closeable_ty,
                throwable_ty,
                close_mid,
                add_supp_mid,
                locals,
                fuel,
                depth + 1,
            );
        }
        changed
    }

    walk_stmts(
        &mut body.stmts,
        cf_mid,
        closeable_ty,
        throwable_ty,
        close_mid,
        add_supp_mid,
        &mut body.locals,
        fuel,
        0,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BuilderKind {
    List,
    Map,
    Set,
}

impl BuilderKind {
    fn stdlib_name(self) -> &'static str {
        match self {
            Self::List => "kotlin.collections.buildList",
            Self::Map => "kotlin.collections.buildMap",
            Self::Set => "kotlin.collections.buildSet",
        }
    }

    fn iface_desc(self) -> &'static str {
        match self {
            Self::List => "Ljava/util/List;",
            Self::Map => "Ljava/util/Map;",
            Self::Set => "Ljava/util/Set;",
        }
    }

    fn type_arg_count(self) -> usize {
        match self {
            Self::List | Self::Set => 1,
            Self::Map => 2,
        }
    }
}

/// Recovers inlined `buildList { ... }` / `buildMap { ... }` / `buildSet { ... }` calls from
/// `@PublishedApi internal` `create{List,Map,Set}Builder([cap])` ... `build(builder)` spans.
fn recover_collection_builders(
    body: &mut Body,
    method: Option<MethodId>,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> bool {
    let Some(enclosing_mid) = method else {
        return false;
    };
    let program = scope.program();
    let class_ty = scope.class();

    fn classify_create(e: &Expr, program: &Program<'_>) -> Option<(BuilderKind, Option<Expr>)> {
        let ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(mid),
            kind: InvokeKind::Static,
            args,
            ..
        } = &e.kind
        else {
            return None;
        };
        if args.len() > 1 {
            return None;
        }
        let s = program.symbols();
        let ms = s.get_method(*mid)?;
        let kind = match (s.type_desc(ms.class), s.get_string(ms.name)?) {
            ("Lkotlin/collections/CollectionsKt;", "createListBuilder") => BuilderKind::List,
            ("Lkotlin/collections/MapsKt;", "createMapBuilder") => BuilderKind::Map,
            ("Lkotlin/collections/SetsKt;", "createSetBuilder") => BuilderKind::Set,
            _ => return None,
        };
        Some((kind, args.first().cloned()))
    }

    fn matches_build(e: &Expr, kind: BuilderKind, b_local: LocalId, program: &Program<'_>) -> bool {
        let ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(mid),
            kind: InvokeKind::Static,
            args,
            ..
        } = &e.kind
        else {
            return false;
        };
        if args.len() != 1 {
            return false;
        }
        if !args
            .first()
            .is_some_and(|a| matches!(dexrs_idioms::walk::strip_casts(a).kind, ExprKind::Local(l) if l == b_local))
        {
            return false;
        }
        let s = program.symbols();
        let Some(ms) = s.get_method(*mid) else {
            return false;
        };
        let expected_owner = match kind {
            BuilderKind::List => "Lkotlin/collections/CollectionsKt;",
            BuilderKind::Map => "Lkotlin/collections/MapsKt;",
            BuilderKind::Set => "Lkotlin/collections/SetsKt;",
        };
        s.type_desc(ms.class) == expected_owner && s.get_string(ms.name) == Some("build")
    }

    fn builder_method_target_name(
        kind: BuilderKind,
        mid: MethodId,
        arity: usize,
        s: &dexrs_model::Symbols,
    ) -> Option<&'static str> {
        let ms = s.get_method(mid)?;
        let mname = s.get_string(ms.name)?;
        let desc = s.proto_descriptor(ms.proto);
        match (kind, mname, desc.as_str(), arity) {
            (BuilderKind::List | BuilderKind::Set, "add", "(Ljava/lang/Object;)Z", 1)
            | (BuilderKind::List, "add", "(ILjava/lang/Object;)V", 2) => Some("add"),
            (BuilderKind::List | BuilderKind::Set, "addAll", "(Ljava/util/Collection;)Z", 1)
            | (BuilderKind::List, "addAll", "(ILjava/util/Collection;)Z", 2) => Some("addAll"),
            (BuilderKind::List | BuilderKind::Set, "remove", "(Ljava/lang/Object;)Z", 1)
            | (BuilderKind::Map, "remove", "(Ljava/lang/Object;)Ljava/lang/Object;", 1) => {
                Some("remove")
            }
            (BuilderKind::List, "remove", "(I)Ljava/lang/Object;", 1) => Some("removeAt"),
            (BuilderKind::List | BuilderKind::Set, "removeAll", "(Ljava/util/Collection;)Z", 1) => {
                Some("removeAll")
            }
            (BuilderKind::List | BuilderKind::Set, "retainAll", "(Ljava/util/Collection;)Z", 1) => {
                Some("retainAll")
            }
            (BuilderKind::List | BuilderKind::Map | BuilderKind::Set, "clear", "()V", 0) => {
                Some("clear")
            }
            (BuilderKind::List, "set", "(ILjava/lang/Object;)Ljava/lang/Object;", 2) => Some("set"),
            (
                BuilderKind::Map,
                "put",
                "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                2,
            ) => Some("put"),
            (BuilderKind::Map, "putAll", "(Ljava/util/Map;)V", 1) => Some("putAll"),
            _ => None,
        }
    }

    fn is_builder_shadow_name(name: &str) -> bool {
        matches!(
            name,
            "add"
                | "addAll"
                | "remove"
                | "removeAt"
                | "removeAll"
                | "retainAll"
                | "clear"
                | "set"
                | "put"
                | "putAll"
        )
    }

    /// Checks that every occurrence of `b_local` inside `slice` is a direct receiver of a
    /// supported builder method call (with exact JVM descriptor, never inside a nested lambda
    /// with its own receiver), that `slice` contains no `This`/`Super`, no escaping
    /// `Break`/`Continue`, no reassignment/redeclaration of `b_local`, and no unqualified/static
    /// call whose name would be shadowed by the implicit builder receiver.
    /// Returns `Some(expected_builder_call_count)` when valid.
    fn slice_is_valid_builder_body(
        slice: &[Stmt],
        kind: BuilderKind,
        b_local: LocalId,
        program: &Program<'_>,
        planned: Option<&KotlinPlanned>,
        fuel: &mut Fuel,
    ) -> Option<usize> {
        struct CheckState {
            ok: bool,
            truncated: bool,
            b_total: usize,
            b_valid_recv: usize,
        }
        fn method_has_shadow_name(
            mid: MethodId,
            s: &dexrs_model::Symbols,
            planned: Option<&KotlinPlanned>,
        ) -> bool {
            if s.get_method(mid)
                .and_then(|ms| s.get_string(ms.name))
                .is_some_and(is_builder_shadow_name)
            {
                return true;
            }
            if let Some(pl) = planned {
                let kf = pl
                    .program
                    .decl_of_method(mid)
                    .and_then(|d| pl.program.index().function(d))
                    .or_else(|| {
                        pl.program
                            .library()
                            .method(mid)
                            .and_then(|d| pl.program.library().function(d))
                    });
                if kf.is_some_and(|f| is_builder_shadow_name(&f.name)) {
                    return true;
                }
            }
            false
        }
        fn check_kblock(
            b: &KBlock,
            kind: BuilderKind,
            b_local: LocalId,
            in_recv_lambda: bool,
            s: &dexrs_model::Symbols,
            planned: Option<&KotlinPlanned>,
            st: &mut CheckState,
            fuel: &mut Fuel,
            depth: usize,
        ) {
            check_stmts(
                &b.stmts,
                kind,
                b_local,
                in_recv_lambda,
                s,
                planned,
                st,
                fuel,
                depth + 1,
            );
            if let Some(v) = &b.value {
                check_expr(
                    v,
                    kind,
                    b_local,
                    in_recv_lambda,
                    s,
                    planned,
                    st,
                    fuel,
                    depth + 1,
                );
            }
        }
        fn check_expr(
            e: &Expr,
            kind: BuilderKind,
            b_local: LocalId,
            in_recv_lambda: bool,
            s: &dexrs_model::Symbols,
            planned: Option<&KotlinPlanned>,
            st: &mut CheckState,
            fuel: &mut Fuel,
            depth: usize,
        ) {
            if !st.ok || st.truncated {
                return;
            }
            if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
                st.truncated = true;
                return;
            }
            match &e.kind {
                ExprKind::This | ExprKind::Super | ExprKind::New { body: Some(_), .. } => {
                    st.ok = false;
                    return;
                }
                ExprKind::Local(l) if *l == b_local => {
                    if in_recv_lambda {
                        st.ok = false;
                        return;
                    }
                    st.b_total += 1;
                    return;
                }
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(mid),
                    ..
                } if method_has_shadow_name(*mid, s, planned) => {
                    st.ok = false;
                    return;
                }
                ExprKind::KCall(kc)
                    if kc.recv.is_none() && method_has_shadow_name(kc.target, s, planned) =>
                {
                    st.ok = false;
                    return;
                }
                ExprKind::SynthCall {
                    recv: None, name, ..
                } if !name.contains('.') && is_builder_shadow_name(name) => {
                    st.ok = false;
                    return;
                }
                ExprKind::ExternCall {
                    recv: None, name, ..
                } if is_builder_shadow_name(name) => {
                    st.ok = false;
                    return;
                }
                ExprKind::Call {
                    recv: Some(r),
                    target: InvokeTarget::Method(mid),
                    args,
                    ..
                } if matches!(r.kind, ExprKind::Local(l) if l == b_local) => {
                    if in_recv_lambda
                        || builder_method_target_name(kind, *mid, args.len(), s).is_none()
                    {
                        st.ok = false;
                        return;
                    }
                    st.b_total += 1;
                    st.b_valid_recv += 1;
                    for a in args {
                        check_expr(
                            a,
                            kind,
                            b_local,
                            in_recv_lambda,
                            s,
                            planned,
                            st,
                            fuel,
                            depth + 1,
                        );
                    }
                    return;
                }
                ExprKind::IfExpr { cond, then, else_ } => {
                    check_expr(
                        cond,
                        kind,
                        b_local,
                        in_recv_lambda,
                        s,
                        planned,
                        st,
                        fuel,
                        depth + 1,
                    );
                    check_kblock(
                        then,
                        kind,
                        b_local,
                        in_recv_lambda,
                        s,
                        planned,
                        st,
                        fuel,
                        depth + 1,
                    );
                    check_kblock(
                        else_,
                        kind,
                        b_local,
                        in_recv_lambda,
                        s,
                        planned,
                        st,
                        fuel,
                        depth + 1,
                    );
                    return;
                }
                ExprKind::TryExpr {
                    body,
                    catches,
                    finally,
                } => {
                    check_kblock(
                        body,
                        kind,
                        b_local,
                        in_recv_lambda,
                        s,
                        planned,
                        st,
                        fuel,
                        depth + 1,
                    );
                    for c in catches {
                        check_kblock(
                            &c.body,
                            kind,
                            b_local,
                            in_recv_lambda,
                            s,
                            planned,
                            st,
                            fuel,
                            depth + 1,
                        );
                    }
                    if let Some(f) = finally {
                        check_stmts(
                            f,
                            kind,
                            b_local,
                            in_recv_lambda,
                            s,
                            planned,
                            st,
                            fuel,
                            depth + 1,
                        );
                    }
                    return;
                }
                ExprKind::Run(b) => {
                    check_kblock(
                        b,
                        kind,
                        b_local,
                        in_recv_lambda,
                        s,
                        planned,
                        st,
                        fuel,
                        depth + 1,
                    );
                    return;
                }
                ExprKind::KLambda(kl) => {
                    let child_in_recv = in_recv_lambda || kl.receiver.is_some();
                    check_kblock(
                        &kl.body,
                        kind,
                        b_local,
                        child_in_recv,
                        s,
                        planned,
                        st,
                        fuel,
                        depth + 1,
                    );
                    return;
                }
                ExprKind::Lambda { body, .. } => {
                    match body {
                        dexrs_ast::LambdaBody::Expr(inner) => check_expr(
                            inner,
                            kind,
                            b_local,
                            in_recv_lambda,
                            s,
                            planned,
                            st,
                            fuel,
                            depth + 1,
                        ),
                        dexrs_ast::LambdaBody::Block(list) => check_stmts(
                            list,
                            kind,
                            b_local,
                            in_recv_lambda,
                            s,
                            planned,
                            st,
                            fuel,
                            depth + 1,
                        ),
                    }
                    return;
                }
                ExprKind::When(w) => {
                    if let Some(subj) = &w.subject {
                        check_expr(
                            &subj.e,
                            kind,
                            b_local,
                            in_recv_lambda,
                            s,
                            planned,
                            st,
                            fuel,
                            depth + 1,
                        );
                    }
                    for arm in &w.arms {
                        for cond in &arm.conds {
                            match cond {
                                dexrs_ast::WhenCond::Value(ce)
                                | dexrs_ast::WhenCond::In { range: ce, .. } => {
                                    check_expr(
                                        ce,
                                        kind,
                                        b_local,
                                        in_recv_lambda,
                                        s,
                                        planned,
                                        st,
                                        fuel,
                                        depth + 1,
                                    );
                                }
                                dexrs_ast::WhenCond::Null | dexrs_ast::WhenCond::Is { .. } => {}
                            }
                        }
                        check_kblock(
                            &arm.body,
                            kind,
                            b_local,
                            in_recv_lambda,
                            s,
                            planned,
                            st,
                            fuel,
                            depth + 1,
                        );
                    }
                    if let Some(el) = &w.else_ {
                        check_kblock(
                            el,
                            kind,
                            b_local,
                            in_recv_lambda,
                            s,
                            planned,
                            st,
                            fuel,
                            depth + 1,
                        );
                    }
                    return;
                }
                _ => {}
            }
            e.for_each_child(|c| {
                check_expr(
                    c,
                    kind,
                    b_local,
                    in_recv_lambda,
                    s,
                    planned,
                    st,
                    fuel,
                    depth + 1,
                );
            });
        }
        fn check_stmts(
            stmts: &[Stmt],
            kind: BuilderKind,
            b_local: LocalId,
            in_recv_lambda: bool,
            s: &dexrs_model::Symbols,
            planned: Option<&KotlinPlanned>,
            st: &mut CheckState,
            fuel: &mut Fuel,
            depth: usize,
        ) {
            if !st.ok || st.truncated {
                return;
            }
            if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
                st.truncated = true;
                return;
            }
            for stmt in stmts {
                if !st.ok || st.truncated {
                    return;
                }
                match stmt {
                    Stmt::Declare { local, .. } if *local == b_local => {
                        st.ok = false;
                        return;
                    }
                    Stmt::Break(Some(_)) | Stmt::Continue(Some(_)) | Stmt::LocalClass(_) => {
                        st.ok = false;
                        return;
                    }
                    _ => {}
                }
                stmt.for_each_expr(|e| {
                    check_expr(
                        e,
                        kind,
                        b_local,
                        in_recv_lambda,
                        s,
                        planned,
                        st,
                        fuel,
                        depth + 1,
                    );
                });
                for list in stmt.child_lists() {
                    check_stmts(
                        list,
                        kind,
                        b_local,
                        in_recv_lambda,
                        s,
                        planned,
                        st,
                        fuel,
                        depth + 1,
                    );
                }
            }
        }

        let mut st = CheckState {
            ok: true,
            truncated: false,
            b_total: 0,
            b_valid_recv: 0,
        };
        check_stmts(
            slice,
            kind,
            b_local,
            false,
            program.symbols(),
            planned,
            &mut st,
            fuel,
            0,
        );
        (st.ok && !st.truncated && st.b_total == st.b_valid_recv).then_some(st.b_valid_recv)
    }

    fn collect_locals_used(stmts: &[Stmt]) -> Option<BTreeSet<LocalId>> {
        let mut used = BTreeSet::new();
        let w = dexrs_idioms::walk::for_each_expr(stmts, &mut |e| {
            if let ExprKind::Local(l) = e.kind {
                used.insert(l);
            }
        });
        (!w.truncated).then_some(used)
    }

    fn rewrite_builder_calls_in_stmts(
        stmts: &mut [Stmt],
        kind: BuilderKind,
        b_local: LocalId,
        class_ty: TypeId,
        s: &dexrs_model::Symbols,
        rewritten: &mut usize,
        truncated: &mut bool,
        fuel: &mut Fuel,
        depth: usize,
    ) {
        if *truncated {
            return;
        }
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            *truncated = true;
            return;
        }
        for st in stmts {
            if *truncated {
                return;
            }
            crate::pass::exprs::stmt_for_each_expr_mut(st, &mut |e: &mut Expr| {
                rewrite_builder_calls_in_expr(
                    e,
                    kind,
                    b_local,
                    class_ty,
                    s,
                    rewritten,
                    truncated,
                    fuel,
                    depth + 1,
                );
            });
            crate::pass::exprs::stmt_for_each_child_list_mut(st, &mut |list| {
                rewrite_builder_calls_in_stmts(
                    list,
                    kind,
                    b_local,
                    class_ty,
                    s,
                    rewritten,
                    truncated,
                    fuel,
                    depth + 1,
                );
            });
        }
    }

    fn rewrite_builder_calls_in_kblock(
        b: &mut KBlock,
        kind: BuilderKind,
        b_local: LocalId,
        class_ty: TypeId,
        s: &dexrs_model::Symbols,
        rewritten: &mut usize,
        truncated: &mut bool,
        fuel: &mut Fuel,
        depth: usize,
    ) {
        rewrite_builder_calls_in_stmts(
            &mut b.stmts,
            kind,
            b_local,
            class_ty,
            s,
            rewritten,
            truncated,
            fuel,
            depth + 1,
        );
        if let Some(v) = &mut b.value {
            rewrite_builder_calls_in_expr(
                v,
                kind,
                b_local,
                class_ty,
                s,
                rewritten,
                truncated,
                fuel,
                depth + 1,
            );
        }
    }

    fn rewrite_builder_calls_in_expr(
        e: &mut Expr,
        kind: BuilderKind,
        b_local: LocalId,
        class_ty: TypeId,
        s: &dexrs_model::Symbols,
        rewritten: &mut usize,
        truncated: &mut bool,
        fuel: &mut Fuel,
        depth: usize,
    ) {
        if *truncated {
            return;
        }
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            *truncated = true;
            return;
        }
        match &mut e.kind {
            ExprKind::IfExpr { cond, then, else_ } => {
                rewrite_builder_calls_in_expr(
                    cond,
                    kind,
                    b_local,
                    class_ty,
                    s,
                    rewritten,
                    truncated,
                    fuel,
                    depth + 1,
                );
                rewrite_builder_calls_in_kblock(
                    then,
                    kind,
                    b_local,
                    class_ty,
                    s,
                    rewritten,
                    truncated,
                    fuel,
                    depth + 1,
                );
                rewrite_builder_calls_in_kblock(
                    else_,
                    kind,
                    b_local,
                    class_ty,
                    s,
                    rewritten,
                    truncated,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                rewrite_builder_calls_in_kblock(
                    body,
                    kind,
                    b_local,
                    class_ty,
                    s,
                    rewritten,
                    truncated,
                    fuel,
                    depth + 1,
                );
                for c in catches {
                    rewrite_builder_calls_in_kblock(
                        &mut c.body,
                        kind,
                        b_local,
                        class_ty,
                        s,
                        rewritten,
                        truncated,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(f) = finally {
                    rewrite_builder_calls_in_stmts(
                        f,
                        kind,
                        b_local,
                        class_ty,
                        s,
                        rewritten,
                        truncated,
                        fuel,
                        depth + 1,
                    );
                }
            }
            ExprKind::Run(b) => {
                rewrite_builder_calls_in_kblock(
                    b,
                    kind,
                    b_local,
                    class_ty,
                    s,
                    rewritten,
                    truncated,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::KLambda(kl) => {
                if kl.receiver.is_none() {
                    rewrite_builder_calls_in_kblock(
                        &mut kl.body,
                        kind,
                        b_local,
                        class_ty,
                        s,
                        rewritten,
                        truncated,
                        fuel,
                        depth + 1,
                    );
                }
            }
            ExprKind::Lambda { body, .. } => match body {
                dexrs_ast::LambdaBody::Expr(inner) => {
                    rewrite_builder_calls_in_expr(
                        inner,
                        kind,
                        b_local,
                        class_ty,
                        s,
                        rewritten,
                        truncated,
                        fuel,
                        depth + 1,
                    );
                }
                dexrs_ast::LambdaBody::Block(list) => {
                    rewrite_builder_calls_in_stmts(
                        list,
                        kind,
                        b_local,
                        class_ty,
                        s,
                        rewritten,
                        truncated,
                        fuel,
                        depth + 1,
                    );
                }
            },
            ExprKind::When(w) => {
                if let Some(subj) = &mut w.subject {
                    rewrite_builder_calls_in_expr(
                        &mut subj.e,
                        kind,
                        b_local,
                        class_ty,
                        s,
                        rewritten,
                        truncated,
                        fuel,
                        depth + 1,
                    );
                }
                for arm in &mut w.arms {
                    for cond in &mut arm.conds {
                        match cond {
                            dexrs_ast::WhenCond::Value(ce)
                            | dexrs_ast::WhenCond::In { range: ce, .. } => {
                                rewrite_builder_calls_in_expr(
                                    ce,
                                    kind,
                                    b_local,
                                    class_ty,
                                    s,
                                    rewritten,
                                    truncated,
                                    fuel,
                                    depth + 1,
                                );
                            }
                            dexrs_ast::WhenCond::Null | dexrs_ast::WhenCond::Is { .. } => {}
                        }
                    }
                    rewrite_builder_calls_in_kblock(
                        &mut arm.body,
                        kind,
                        b_local,
                        class_ty,
                        s,
                        rewritten,
                        truncated,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(el) = &mut w.else_ {
                    rewrite_builder_calls_in_kblock(
                        el,
                        kind,
                        b_local,
                        class_ty,
                        s,
                        rewritten,
                        truncated,
                        fuel,
                        depth + 1,
                    );
                }
            }
            _ => {
                e.for_each_child_mut(|c| {
                    rewrite_builder_calls_in_expr(
                        c,
                        kind,
                        b_local,
                        class_ty,
                        s,
                        rewritten,
                        truncated,
                        fuel,
                        depth + 1,
                    );
                });
            }
        }
        let hit_name: Option<&'static str> = match &e.kind {
            ExprKind::Call {
                recv: Some(r),
                target: InvokeTarget::Method(mid),
                args,
                ..
            } if matches!(r.kind, ExprKind::Local(l) if l == b_local) => {
                builder_method_target_name(kind, *mid, args.len(), s)
            }
            _ => None,
        };
        if let Some(mname) = hit_name {
            if let ExprKind::Call { args, .. } = &mut e.kind {
                let taken = std::mem::take(args);
                e.kind = ExprKind::SynthCall {
                    class: class_ty,
                    recv: None,
                    name: mname.into(),
                    type_args: Vec::new(),
                    args: taken,
                };
                *rewritten += 1;
            }
        }
    }

    fn walk_list(
        stmts: &mut Vec<Stmt>,
        enclosing_mid: MethodId,
        class_ty: TypeId,
        program: &Program<'_>,
        planned: Option<&KotlinPlanned>,
        locals: &[LocalDecl],
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        for st in stmts.iter_mut() {
            if fuel.is_exhausted() {
                break;
            }
            crate::pass::exprs::stmt_for_each_child_list_mut(st, &mut |list| {
                changed |= walk_list(
                    list,
                    enclosing_mid,
                    class_ty,
                    program,
                    planned,
                    locals,
                    fuel,
                    depth + 1,
                );
            });
        }

        let s = program.symbols();
        let mut i = 0usize;
        while i < stmts.len() {
            if fuel.consume(1).is_err() {
                break;
            }
            let start_match = match stmts.get(i) {
                Some(Stmt::Declare {
                    local,
                    init: Some(init),
                }) => classify_create(init, program).map(|(k, cap)| (*local, k, cap)),
                _ => None,
            };
            let Some((b_local, kind, cap_opt)) = start_match else {
                i += 1;
                continue;
            };
            // Find matching `var r = build(b_local)` / `r = build(b_local)` / `return build(b_local)`.
            let end_idx = ((i + 1)..stmts.len()).find(|&j| match stmts.get(j) {
                Some(Stmt::Declare {
                    local,
                    init: Some(init),
                }) if *local != b_local => matches_build(init, kind, b_local, program),
                Some(Stmt::Return(Some(e))) => matches_build(e, kind, b_local, program),
                Some(Stmt::Expr(Expr {
                    kind:
                        ExprKind::Assign {
                            target,
                            value,
                            op: None,
                        },
                    ..
                })) if matches!(target.kind, ExprKind::Local(l) if l != b_local) => {
                    matches_build(value, kind, b_local, program)
                }
                _ => false,
            });
            let Some(end) = end_idx else {
                i += 1;
                continue;
            };
            let after_slice = stmts.get((end + 1)..).unwrap_or(&[]);
            let Some(used_after) = collect_locals_used(after_slice) else {
                i += 1;
                continue;
            };
            if used_after.contains(&b_local) {
                i += 1;
                continue;
            }
            let middle = stmts.get((i + 1)..end).unwrap_or(&[]);
            let Some(expected_uses) =
                slice_is_valid_builder_body(middle, kind, b_local, program, planned, fuel)
            else {
                i += 1;
                continue;
            };
            let Some(iface_ty) = s.lookup_type(kind.iface_desc()) else {
                i += 1;
                continue;
            };

            // Stage hoisting + builder-call rewrites on a clone and verify exact rewrite count
            // without truncation BEFORE draining `stmts[i..=end]`.
            let mut hoisted: Vec<Stmt> = Vec::new();
            let mut hoisted_set: BTreeSet<LocalId> = BTreeSet::new();
            let mut body_stmts: Vec<Stmt> = Vec::with_capacity(middle.len());
            for st in middle.iter().cloned() {
                match st {
                    Stmt::Declare { local, init } if used_after.contains(&local) => {
                        if hoisted_set.insert(local) {
                            hoisted.push(Stmt::Declare { local, init: None });
                        }
                        if let Some(init_e) = init {
                            let lty = locals
                                .get(local.index())
                                .map_or_else(|| init_e.ty.clone(), |d| d.ty.clone());
                            let prov = init_e.prov;
                            body_stmts.push(Stmt::Expr(Expr::new(
                                ExprKind::Assign {
                                    target: Box::new(Expr::new(
                                        ExprKind::Local(local),
                                        lty.clone(),
                                        prov,
                                    )),
                                    op: None,
                                    value: Box::new(init_e),
                                },
                                lty,
                                prov,
                            )));
                        }
                    }
                    other => body_stmts.push(other),
                }
            }

            let mut rewritten = 0usize;
            let mut truncated = false;
            rewrite_builder_calls_in_stmts(
                &mut body_stmts,
                kind,
                b_local,
                class_ty,
                s,
                &mut rewritten,
                &mut truncated,
                fuel,
                depth + 1,
            );
            if truncated || rewritten != expected_uses {
                i += 1;
                continue;
            }

            // Now safe to drain `stmts[i..=end]` and replace with `[hoisted decls..., buildCall]`.
            let mut span: Vec<Stmt> = stmts.drain(i..=end).collect();
            let Some(mut end_stmt) = span.pop() else {
                continue;
            };

            let any_nullable = JType::Wildcard(Box::new(JTypeArg::Any));
            let type_args = vec![any_nullable; kind.type_arg_count()];
            let recv_kty = KType {
                ty: JType::class(iface_ty),
                args: vec![dexrs_ast::KTypeArg::Star; kind.type_arg_count()],
                nullable: false,
                flexible: false,
                mutable: true,
                fun_type: None,
            };
            let lam = Expr::synth(
                ExprKind::KLambda(Box::new(KLambda {
                    params: Vec::new(),
                    body: KBlock {
                        stmts: body_stmts,
                        value: None,
                    },
                    suspend: false,
                    composable: false,
                    receiver: Some(recv_kty),
                    sam_ctor: None,
                    origin: LambdaOrigin::Impl(enclosing_mid),
                })),
                JType::class(program.object_type()),
            );
            let mut call_args = Vec::with_capacity(2);
            if let Some(cap) = cap_opt {
                call_args.push(cap);
            }
            call_args.push(lam);
            let build_expr = Expr::synth(
                ExprKind::SynthCall {
                    class: class_ty,
                    recv: None,
                    name: kind.stdlib_name().into(),
                    type_args,
                    args: call_args,
                },
                JType::class(iface_ty),
            );

            match &mut end_stmt {
                Stmt::Declare { init, .. } => {
                    *init = Some(build_expr);
                }
                Stmt::Return(val) => {
                    *val = Some(build_expr);
                }
                Stmt::Expr(Expr {
                    kind: ExprKind::Assign { value, .. },
                    ..
                }) => {
                    **value = build_expr;
                }
                _ => {}
            }

            let insert_count = hoisted.len() + 1;
            hoisted.push(end_stmt);
            stmts.splice(i..i, hoisted);
            changed = true;
            i += insert_count;
        }
        changed
    }

    let locals_snap = body.locals.clone();
    let planned = kotlin_planned(scope);
    walk_list(
        &mut body.stmts,
        enclosing_mid,
        class_ty,
        program,
        planned,
        &locals_snap,
        fuel,
        0,
    )
}

/// Rewrites `kotlin.Result` inline-class `-impl` calls (`isSuccess-impl`, `isFailure-impl`,
/// `exceptionOrNull-impl`, `constructor-impl`, `throwOnFailure`, `getOrDefault`, `getOrNull`,
/// and unbox casts in known-success branches) to valid public Kotlin APIs.
fn rewrite_result_idioms(body: &mut Body, scope: &Scope<'_>, fuel: &mut Fuel) -> bool {
    let program = scope.program();
    let s = program.symbols();
    let Some(result_ty) = s.lookup_type("Lkotlin/Result;") else {
        return false;
    };
    let Some(planned) = kotlin_planned(scope) else {
        return false;
    };
    let obj_ty = program.object_type();
    let throwable_ty = program.throwable_type();

    fn is_res_call(e: &Expr, result_ty: TypeId, name: &str, s: &dexrs_model::Symbols) -> bool {
        matches!(
            &e.kind,
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(mid),
                kind: InvokeKind::Static,
                args,
                ..
            } if args.len() == 1
                && s.get_method(*mid).is_some_and(|ms| {
                    ms.class == result_ty && s.get_string(ms.name) == Some(name)
                })
        )
    }

    fn is_throw_on_failure_call(e: &Expr, s: &dexrs_model::Symbols) -> Option<LocalId> {
        match &e.kind {
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(mid),
                kind: InvokeKind::Static,
                args,
                ..
            } if args.len() == 1
                && s.get_method(*mid).is_some_and(|ms| {
                    s.type_desc(ms.class) == "Lkotlin/ResultKt;"
                        && s.get_string(ms.name) == Some("throwOnFailure")
                }) =>
            {
                match args.first().map(|a| &a.kind) {
                    Some(ExprKind::Local(l)) => Some(*l),
                    _ => None,
                }
            }
            ExprKind::KCall(kc)
                if kc.args.is_empty()
                    && s.get_method(kc.target).is_some_and(|ms| {
                        s.type_desc(ms.class) == "Lkotlin/ResultKt;"
                            && s.get_string(ms.name) == Some("throwOnFailure")
                    }) =>
            {
                match kc.recv.as_ref().map(|r| &r.kind) {
                    Some(ExprKind::Local(l)) => Some(*l),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn result_call_local_arg(
        e: &Expr,
        result_ty: TypeId,
        name: &str,
        s: &dexrs_model::Symbols,
    ) -> Option<LocalId> {
        if !is_res_call(e, result_ty, name, s) {
            return None;
        }
        let ExprKind::Call { args, .. } = &e.kind else {
            return None;
        };
        match args.first().map(|a| &a.kind) {
            Some(ExprKind::Local(l)) => Some(*l),
            _ => None,
        }
    }

    fn method_returns_kotlin_result(mid: MethodId, planned: &KotlinPlanned) -> bool {
        let kf = planned
            .program
            .decl_of_method(mid)
            .and_then(|d| planned.program.index().function(d))
            .or_else(|| {
                planned
                    .program
                    .library()
                    .method(mid)
                    .and_then(|d| planned.program.library().function(d))
            });
        kf.is_some_and(|f| {
            matches!(
                &f.return_type.classifier,
                crate::km::KmClassifier::Class(name) if name == "kotlin/Result"
            )
        })
    }

    fn expr_produces_result(
        e: &Expr,
        result_ty: TypeId,
        res_locals: &BTreeSet<LocalId>,
        s: &dexrs_model::Symbols,
        planned: &KotlinPlanned,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH {
            return false;
        }
        match &e.kind {
            ExprKind::Local(l) => res_locals.contains(l),
            ExprKind::SynthCall { class, name, .. } => {
                *class == result_ty && matches!(&**name, "success" | "failure")
            }
            ExprKind::Call {
                target: InvokeTarget::Method(mid),
                ..
            } => {
                is_res_call(e, result_ty, "constructor-impl", s)
                    || method_returns_kotlin_result(*mid, planned)
            }
            ExprKind::KCall(kc) => method_returns_kotlin_result(kc.target, planned),
            ExprKind::IfExpr { then, else_, .. } => {
                then.value.as_deref().is_some_and(|v| {
                    expr_produces_result(v, result_ty, res_locals, s, planned, depth + 1)
                }) || else_.value.as_deref().is_some_and(|v| {
                    expr_produces_result(v, result_ty, res_locals, s, planned, depth + 1)
                })
            }
            ExprKind::TryExpr { body, catches, .. } => {
                body.value.as_deref().is_some_and(|v| {
                    expr_produces_result(v, result_ty, res_locals, s, planned, depth + 1)
                }) || catches.iter().any(|c| {
                    c.body.value.as_deref().is_some_and(|v| {
                        expr_produces_result(v, result_ty, res_locals, s, planned, depth + 1)
                    })
                })
            }
            ExprKind::Run(b) => b.value.as_deref().is_some_and(|v| {
                expr_produces_result(v, result_ty, res_locals, s, planned, depth + 1)
            }),
            _ => e.ty.class_id() == Some(result_ty),
        }
    }

    // 1. Collect all `Result`-typed locals.
    let mut res_locals: BTreeSet<LocalId> = BTreeSet::new();
    for (idx, d) in body.locals.iter().enumerate() {
        if d.ty.class_id() == Some(result_ty)
            || d.kotlin
                .as_ref()
                .is_some_and(|kl| kl.ty.ty.class_id() == Some(result_ty))
        {
            if let Some(lid) = LocalId::from_index(idx) {
                res_locals.insert(lid);
            }
        }
    }
    for _ in 0..4 {
        if fuel.consume(1).is_err() {
            return false;
        }
        let before = res_locals.len();
        let w = dexrs_idioms::walk::for_each_stmt(&body.stmts, &mut |st| {
            if let Stmt::Declare {
                local,
                init: Some(init),
            } = st
            {
                if expr_produces_result(init, result_ty, &res_locals, s, planned, 0) {
                    res_locals.insert(*local);
                }
            }
        });
        if w.truncated || res_locals.len() == before {
            break;
        }
    }
    if res_locals.is_empty() {
        return false;
    }

    fn make_result_call(
        recv: Expr,
        result_ty: TypeId,
        name: &'static str,
        args: Vec<Expr>,
        ret_ty: JType,
        prov: Option<dexrs_ast::Provenance>,
    ) -> Expr {
        Expr::new(
            ExprKind::SynthCall {
                class: result_ty,
                recv: Some(Box::new(recv)),
                name: name.into(),
                type_args: Vec::new(),
                args,
            },
            ret_ty,
            prov,
        )
    }

    /// Returns `true` iff `target` is used **exact count == 1** in `st`, **unconditionally**
    /// (not inside `If`/`IfExpr`/`When`/`Try`/`TryExpr`/loops/short-circuit RHS of `&&`/`||`/
    /// Elvis RHS/lambdas/`Run`), as the **first evaluated effect** (every subexpression evaluated
    /// before `target` is pure & non-throwing), and **never** as `Assign.target`.
    fn can_inline_result_into_stmt(st: &Stmt, target: LocalId, program: &Program<'_>) -> bool {
        if matches!(st, Stmt::Declare { local, .. } if *local == target) {
            return false;
        }
        let mut total_uses = 0usize;
        let w = dexrs_idioms::walk::for_each_expr(std::slice::from_ref(st), &mut |e| {
            if matches!(e.kind, ExprKind::Local(l) if l == target) {
                total_uses += 1;
            }
        });
        if w.truncated || total_uses != 1 {
            return false;
        }

        #[derive(Clone, Copy, PartialEq, Eq)]
        enum UseState {
            PureNotFound,
            FoundFirstEffect,
            Rejected,
        }

        fn scan_expr(
            e: &Expr,
            target: LocalId,
            program: &Program<'_>,
            state: &mut UseState,
            depth: usize,
        ) {
            if *state != UseState::PureNotFound {
                return;
            }
            if depth >= MAX_DEPTH {
                *state = UseState::Rejected;
                return;
            }
            match &e.kind {
                ExprKind::Local(l) if *l == target => {
                    *state = UseState::FoundFirstEffect;
                }
                ExprKind::Local(_)
                | ExprKind::Lit(_)
                | ExprKind::This
                | ExprKind::Super
                | ExprKind::ClassLit(_) => {}
                ExprKind::Assign {
                    target: lhs,
                    op,
                    value,
                } => {
                    if op.is_some() {
                        *state = UseState::Rejected;
                        return;
                    }
                    match &lhs.kind {
                        ExprKind::Local(l) if *l == target => {
                            *state = UseState::Rejected;
                        }
                        ExprKind::Local(_) | ExprKind::Field { obj: None, .. } => {
                            scan_expr(value, target, program, state, depth + 1);
                        }
                        ExprKind::Field { obj: Some(rv), .. } => {
                            scan_expr(rv, target, program, state, depth + 1);
                            if *state == UseState::PureNotFound {
                                scan_expr(value, target, program, state, depth + 1);
                            }
                        }
                        _ => {
                            *state = UseState::Rejected;
                        }
                    }
                }
                ExprKind::Cast { ty, e: inner } => {
                    scan_expr(inner, target, program, state, depth + 1);
                    if *state == UseState::PureNotFound
                        && !(ty.is_primitive() && inner.ty.is_primitive())
                    {
                        *state = UseState::Rejected;
                    }
                }
                ExprKind::NotNull(inner) | ExprKind::NotNullCast { e: inner, .. } => {
                    scan_expr(inner, target, program, state, depth + 1);
                    if *state == UseState::PureNotFound {
                        *state = UseState::Rejected;
                    }
                }
                ExprKind::Unary { op, e: inner } => {
                    if !matches!(op, JUnOp::Neg | JUnOp::Plus | JUnOp::Not | JUnOp::BitNot) {
                        *state = UseState::Rejected;
                        return;
                    }
                    scan_expr(inner, target, program, state, depth + 1);
                }
                ExprKind::Binary { op, l, r } => {
                    scan_expr(l, target, program, state, depth + 1);
                    if *state == UseState::PureNotFound {
                        if matches!(op, JBinOp::And | JBinOp::Or) {
                            *state = UseState::Rejected;
                            return;
                        }
                        scan_expr(r, target, program, state, depth + 1);
                        if *state == UseState::PureNotFound
                            && matches!(op, JBinOp::Div | JBinOp::Rem)
                            && !matches!(e.ty, JType::Prim(Prim::Float | Prim::Double))
                        {
                            *state = UseState::Rejected;
                        }
                    }
                }
                ExprKind::Call { recv, args, .. }
                | ExprKind::SynthCall { recv, args, .. }
                | ExprKind::ExternCall { recv, args, .. } => {
                    if let Some(rv) = recv {
                        scan_expr(rv, target, program, state, depth + 1);
                    }
                    for a in args {
                        if *state != UseState::PureNotFound {
                            break;
                        }
                        scan_expr(a, target, program, state, depth + 1);
                    }
                    if *state == UseState::PureNotFound {
                        *state = UseState::Rejected;
                    }
                }
                ExprKind::KCall(kc) => {
                    if let Some(rv) = &kc.recv {
                        scan_expr(rv, target, program, state, depth + 1);
                    }
                    for a in &kc.args {
                        if *state != UseState::PureNotFound {
                            break;
                        }
                        scan_expr(&a.value, target, program, state, depth + 1);
                    }
                    if *state == UseState::PureNotFound {
                        *state = UseState::Rejected;
                    }
                }
                ExprKind::New { outer, args, .. } => {
                    if let Some(o) = outer {
                        scan_expr(o, target, program, state, depth + 1);
                    }
                    for a in args {
                        if *state != UseState::PureNotFound {
                            break;
                        }
                        scan_expr(a, target, program, state, depth + 1);
                    }
                    if *state == UseState::PureNotFound {
                        *state = UseState::Rejected;
                    }
                }
                ExprKind::KNew(kn) => {
                    for a in &kn.args {
                        if *state != UseState::PureNotFound {
                            break;
                        }
                        scan_expr(&a.value, target, program, state, depth + 1);
                    }
                    if *state == UseState::PureNotFound {
                        *state = UseState::Rejected;
                    }
                }
                ExprKind::StringTemplate(parts) => {
                    for p in parts {
                        if *state != UseState::PureNotFound {
                            break;
                        }
                        if let TemplatePart::Expr(pe) = p {
                            scan_expr(pe, target, program, state, depth + 1);
                            if *state == UseState::PureNotFound
                                && !(pe.ty.is_primitive() || matches!(pe.kind, ExprKind::Lit(_)))
                            {
                                *state = UseState::Rejected;
                            }
                        }
                    }
                }
                ExprKind::ArrayLit(elems) => {
                    for el in elems {
                        if *state != UseState::PureNotFound {
                            break;
                        }
                        scan_expr(el, target, program, state, depth + 1);
                    }
                    if *state == UseState::PureNotFound {
                        *state = UseState::Rejected;
                    }
                }
                ExprKind::Field { obj: Some(rv), .. }
                | ExprKind::PropertyRead { recv: Some(rv), .. } => {
                    scan_expr(rv, target, program, state, depth + 1);
                    if *state == UseState::PureNotFound {
                        *state = UseState::Rejected;
                    }
                }
                ExprKind::Field { obj: None, field } => {
                    if !program
                        .field_decl(*field)
                        .is_some_and(|fd| fd.access.is_static() && fd.access.is_final())
                    {
                        *state = UseState::Rejected;
                    }
                }
                ExprKind::InstanceOf { e: inner, .. } => {
                    scan_expr(inner, target, program, state, depth + 1);
                }
                ExprKind::Elvis { value: lhs, .. } => {
                    scan_expr(lhs, target, program, state, depth + 1);
                    if *state == UseState::PureNotFound {
                        *state = UseState::Rejected;
                    }
                }
                ExprKind::IfExpr { cond, .. } => {
                    scan_expr(cond, target, program, state, depth + 1);
                    if *state == UseState::PureNotFound {
                        *state = UseState::Rejected;
                    }
                }
                ExprKind::When(w) => {
                    if let Some(subj) = &w.subject {
                        scan_expr(&subj.e, target, program, state, depth + 1);
                    }
                    if *state == UseState::PureNotFound {
                        *state = UseState::Rejected;
                    }
                }
                _ => {
                    *state = UseState::Rejected;
                }
            }
        }

        let mut state = UseState::PureNotFound;
        match st {
            Stmt::Declare { init: Some(e), .. }
            | Stmt::Expr(e)
            | Stmt::Return(Some(e))
            | Stmt::Throw(e) => {
                scan_expr(e, target, program, &mut state, 0);
            }
            Stmt::If { cond, .. } => {
                scan_expr(cond, target, program, &mut state, 0);
            }
            Stmt::Switch { subject, .. } => {
                scan_expr(subject, target, program, &mut state, 0);
            }
            _ => return false,
        }
        state == UseState::FoundFirstEffect
    }

    fn stmts_use_local(stmts: &[Stmt], target: LocalId) -> bool {
        let mut hit = false;
        let w = dexrs_idioms::walk::for_each_expr(stmts, &mut |e| {
            if matches!(e.kind, ExprKind::Local(l) if l == target) {
                hit = true;
            }
        });
        w.truncated || hit
    }

    fn replace_local_in_expr(
        e: &mut Expr,
        target: LocalId,
        rep: &Expr,
        truncated: &mut bool,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if *truncated {
            return false;
        }
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            *truncated = true;
            return false;
        }
        if matches!(e.kind, ExprKind::Local(l) if l == target) {
            *e = rep.clone();
            return true;
        }
        let mut changed = false;
        match &mut e.kind {
            ExprKind::IfExpr { cond, then, else_ } => {
                changed |= replace_local_in_expr(cond, target, rep, truncated, fuel, depth + 1);
                changed |= replace_local_in_kblock(then, target, rep, truncated, fuel, depth + 1);
                changed |= replace_local_in_kblock(else_, target, rep, truncated, fuel, depth + 1);
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                changed |= replace_local_in_kblock(body, target, rep, truncated, fuel, depth + 1);
                for c in catches {
                    changed |= replace_local_in_kblock(
                        &mut c.body,
                        target,
                        rep,
                        truncated,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(f) = finally {
                    for st in f {
                        changed |=
                            replace_local_in_stmt(st, target, rep, truncated, fuel, depth + 1);
                    }
                }
            }
            ExprKind::Run(b) => {
                changed |= replace_local_in_kblock(b, target, rep, truncated, fuel, depth + 1);
            }
            ExprKind::KLambda(kl) => {
                changed |=
                    replace_local_in_kblock(&mut kl.body, target, rep, truncated, fuel, depth + 1);
            }
            ExprKind::Lambda { body, .. } => match body {
                dexrs_ast::LambdaBody::Expr(inner) => {
                    changed |=
                        replace_local_in_expr(inner, target, rep, truncated, fuel, depth + 1);
                }
                dexrs_ast::LambdaBody::Block(list) => {
                    for st in list {
                        changed |=
                            replace_local_in_stmt(st, target, rep, truncated, fuel, depth + 1);
                    }
                }
            },
            ExprKind::When(w) => {
                if let Some(subj) = &mut w.subject {
                    changed |=
                        replace_local_in_expr(&mut subj.e, target, rep, truncated, fuel, depth + 1);
                }
                for arm in &mut w.arms {
                    changed |= replace_local_in_kblock(
                        &mut arm.body,
                        target,
                        rep,
                        truncated,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(el) = &mut w.else_ {
                    changed |= replace_local_in_kblock(el, target, rep, truncated, fuel, depth + 1);
                }
            }
            _ => {
                e.for_each_child_mut(|c| {
                    changed |= replace_local_in_expr(c, target, rep, truncated, fuel, depth + 1);
                });
            }
        }
        changed
    }

    fn replace_local_in_kblock(
        b: &mut KBlock,
        target: LocalId,
        rep: &Expr,
        truncated: &mut bool,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        let mut changed = false;
        for st in &mut b.stmts {
            changed |= replace_local_in_stmt(st, target, rep, truncated, fuel, depth + 1);
        }
        if let Some(v) = &mut b.value {
            changed |= replace_local_in_expr(v, target, rep, truncated, fuel, depth + 1);
        }
        changed
    }

    fn replace_local_in_stmt(
        st: &mut Stmt,
        target: LocalId,
        rep: &Expr,
        truncated: &mut bool,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if *truncated {
            return false;
        }
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            *truncated = true;
            return false;
        }
        let mut changed = false;
        crate::pass::exprs::stmt_for_each_expr_mut(st, &mut |e: &mut Expr| {
            changed |= replace_local_in_expr(e, target, rep, truncated, fuel, depth + 1);
        });
        crate::pass::exprs::stmt_for_each_child_list_mut(st, &mut |list| {
            for child in list {
                changed |= replace_local_in_stmt(child, target, rep, truncated, fuel, depth + 1);
            }
        });
        changed
    }

    /// Detects whether `cond` proves a `Result` local `r` is a success in the `then` branch
    /// (`Some((r, ex_opt, true))`) or in the `else` branch (`Some((r, ex_opt, false))`).
    fn cond_proves_result_success(
        cond: &Expr,
        result_ty: TypeId,
        res_locals: &BTreeSet<LocalId>,
        exc_of_result: &BTreeMap<LocalId, LocalId>,
        s: &dexrs_model::Symbols,
        depth: usize,
    ) -> Option<(LocalId, Option<LocalId>, bool)> {
        if depth >= MAX_DEPTH {
            return None;
        }
        if let Some(r) = result_call_local_arg(cond, result_ty, "isSuccess-impl", s) {
            return res_locals.contains(&r).then_some((r, None, true));
        }
        if let Some(r) = result_call_local_arg(cond, result_ty, "isFailure-impl", s) {
            return res_locals.contains(&r).then_some((r, None, false));
        }
        if let ExprKind::Unary {
            op: JUnOp::Not,
            e: inner,
        } = &cond.kind
        {
            return cond_proves_result_success(
                inner,
                result_ty,
                res_locals,
                exc_of_result,
                s,
                depth + 1,
            )
            .map(|(r, ex, in_then)| (r, ex, !in_then));
        }
        if let ExprKind::Binary { op, l, r } = &cond.kind {
            if matches!(op, JBinOp::Eq | JBinOp::Ne) {
                let is_eq = *op == JBinOp::Eq;
                let non_null_side = if matches!(r.kind, ExprKind::Lit(Literal::Null)) {
                    Some(l.as_ref())
                } else if matches!(l.kind, ExprKind::Lit(Literal::Null)) {
                    Some(r.as_ref())
                } else {
                    None
                };
                if let Some(side) = non_null_side {
                    if let Some(rl) =
                        result_call_local_arg(side, result_ty, "exceptionOrNull-impl", s)
                    {
                        return res_locals.contains(&rl).then_some((rl, None, is_eq));
                    }
                    if let ExprKind::Local(ex_l) = side.kind {
                        if let Some(&rl) = exc_of_result.get(&ex_l) {
                            return res_locals.contains(&rl).then_some((rl, Some(ex_l), is_eq));
                        }
                    }
                }
            }
        }
        None
    }

    /// Replaces `(r as T)` (where `T != Result`) with `(r.getOrThrow() as T)` inside a branch
    /// where `r` is already known to be a success.
    fn unbox_result_casts_in_expr(
        e: &mut Expr,
        r_local: LocalId,
        result_ty: TypeId,
        obj_ty: TypeId,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        if let ExprKind::Cast { ty, e: inner } | ExprKind::NotNullCast { ty, e: inner } =
            &mut e.kind
        {
            if ty.class_id() != Some(result_ty)
                && matches!(inner.kind, ExprKind::Local(l) if l == r_local)
            {
                let prov = inner.prov;
                let recv = std::mem::replace(
                    inner.as_mut(),
                    Expr::synth(ExprKind::Lit(Literal::Null), JType::Null),
                );
                **inner = make_result_call(
                    recv,
                    result_ty,
                    "getOrThrow",
                    Vec::new(),
                    JType::class(obj_ty),
                    prov,
                );
                return true;
            }
        }
        let mut changed = false;
        match &mut e.kind {
            ExprKind::IfExpr { cond, then, else_ } => {
                changed |=
                    unbox_result_casts_in_expr(cond, r_local, result_ty, obj_ty, fuel, depth + 1);
                changed |=
                    unbox_result_casts_in_kblock(then, r_local, result_ty, obj_ty, fuel, depth + 1);
                changed |= unbox_result_casts_in_kblock(
                    else_,
                    r_local,
                    result_ty,
                    obj_ty,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                changed |=
                    unbox_result_casts_in_kblock(body, r_local, result_ty, obj_ty, fuel, depth + 1);
                for c in catches {
                    changed |= unbox_result_casts_in_kblock(
                        &mut c.body,
                        r_local,
                        result_ty,
                        obj_ty,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(f) = finally {
                    for st in f {
                        changed |= unbox_result_casts_in_stmt(
                            st,
                            r_local,
                            result_ty,
                            obj_ty,
                            fuel,
                            depth + 1,
                        );
                    }
                }
            }
            ExprKind::Run(b) => {
                changed |=
                    unbox_result_casts_in_kblock(b, r_local, result_ty, obj_ty, fuel, depth + 1);
            }
            ExprKind::KLambda(kl) => {
                changed |= unbox_result_casts_in_kblock(
                    &mut kl.body,
                    r_local,
                    result_ty,
                    obj_ty,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::Lambda { body, .. } => match body {
                dexrs_ast::LambdaBody::Expr(inner) => {
                    changed |= unbox_result_casts_in_expr(
                        inner,
                        r_local,
                        result_ty,
                        obj_ty,
                        fuel,
                        depth + 1,
                    );
                }
                dexrs_ast::LambdaBody::Block(list) => {
                    for st in list {
                        changed |= unbox_result_casts_in_stmt(
                            st,
                            r_local,
                            result_ty,
                            obj_ty,
                            fuel,
                            depth + 1,
                        );
                    }
                }
            },
            ExprKind::When(w) => {
                if let Some(subj) = &mut w.subject {
                    changed |= unbox_result_casts_in_expr(
                        &mut subj.e,
                        r_local,
                        result_ty,
                        obj_ty,
                        fuel,
                        depth + 1,
                    );
                }
                for arm in &mut w.arms {
                    changed |= unbox_result_casts_in_kblock(
                        &mut arm.body,
                        r_local,
                        result_ty,
                        obj_ty,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(el) = &mut w.else_ {
                    changed |= unbox_result_casts_in_kblock(
                        el,
                        r_local,
                        result_ty,
                        obj_ty,
                        fuel,
                        depth + 1,
                    );
                }
            }
            _ => {
                e.for_each_child_mut(|c| {
                    changed |=
                        unbox_result_casts_in_expr(c, r_local, result_ty, obj_ty, fuel, depth + 1);
                });
            }
        }
        changed
    }

    fn unbox_result_casts_in_kblock(
        b: &mut KBlock,
        r_local: LocalId,
        result_ty: TypeId,
        obj_ty: TypeId,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        let mut changed = false;
        for st in &mut b.stmts {
            changed |= unbox_result_casts_in_stmt(st, r_local, result_ty, obj_ty, fuel, depth + 1);
        }
        if let Some(v) = &mut b.value {
            changed |= unbox_result_casts_in_expr(v, r_local, result_ty, obj_ty, fuel, depth + 1);
        }
        changed
    }

    fn unbox_result_casts_in_stmt(
        st: &mut Stmt,
        r_local: LocalId,
        result_ty: TypeId,
        obj_ty: TypeId,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        crate::pass::exprs::stmt_for_each_expr_mut(st, &mut |e: &mut Expr| {
            changed |= unbox_result_casts_in_expr(e, r_local, result_ty, obj_ty, fuel, depth + 1);
        });
        crate::pass::exprs::stmt_for_each_child_list_mut(st, &mut |list| {
            for child in list {
                changed |=
                    unbox_result_casts_in_stmt(child, r_local, result_ty, obj_ty, fuel, depth + 1);
            }
        });
        changed
    }

    // 2a. Statement-level patterns R1 (`getOrDefault` / `getOrNull`) and R2 (`throwOnFailure` + use).
    #[allow(clippy::too_many_arguments)]
    fn walk_r1_r2_stmts(
        stmts: &mut Vec<Stmt>,
        result_ty: TypeId,
        obj_ty: TypeId,
        res_locals: &BTreeSet<LocalId>,
        program: &Program<'_>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let s = program.symbols();
        let mut changed = false;

        let mut i = 0usize;
        while i + 1 < stmts.len() {
            if fuel.consume(1).is_err() {
                break;
            }
            // R1: `if (Result.isFailure-impl(r)) { r = def }` followed by final unconditional
            // first-effect use of `r`, with pure `def`.
            let r1_hit: Option<(LocalId, Expr)> = match stmts.get(i) {
                Some(Stmt::If { cond, then, else_ }) if else_.is_empty() && then.len() == 1 => {
                    result_call_local_arg(cond, result_ty, "isFailure-impl", s)
                        .filter(|r| res_locals.contains(r))
                        .and_then(|r| {
                            let Stmt::Expr(Expr {
                                kind:
                                    ExprKind::Assign {
                                        target,
                                        op: None,
                                        value,
                                    },
                                ..
                            }) = then.first()?
                            else {
                                return None;
                            };
                            (matches!(target.kind, ExprKind::Local(l) if l == r)
                                && is_pure_expr(value, program, 0))
                            .then(|| (r, (**value).clone()))
                        })
                }
                _ => None,
            };
            if let Some((r, def_e)) = r1_hit {
                let tail = stmts.get((i + 2)..).unwrap_or(&[]);
                let safe_next = stmts
                    .get(i + 1)
                    .is_some_and(|st| can_inline_result_into_stmt(st, r, program));
                if safe_next && !stmts_use_local(tail, r) {
                    let prov = def_e.prov;
                    let recv = Expr::new(ExprKind::Local(r), JType::class(obj_ty), prov);
                    let rep = if matches!(def_e.kind, ExprKind::Lit(Literal::Null)) {
                        make_result_call(
                            recv,
                            result_ty,
                            "getOrNull",
                            Vec::new(),
                            JType::class(obj_ty),
                            prov,
                        )
                    } else {
                        make_result_call(
                            recv,
                            result_ty,
                            "getOrDefault",
                            vec![def_e],
                            JType::class(obj_ty),
                            prov,
                        )
                    };
                    if let Some(next_st) = stmts.get_mut(i + 1) {
                        let mut staged = next_st.clone();
                        let mut truncated = false;
                        let replaced =
                            replace_local_in_stmt(&mut staged, r, &rep, &mut truncated, fuel, 0);
                        if replaced && !truncated {
                            *next_st = staged;
                            stmts.remove(i);
                            changed = true;
                            continue;
                        }
                    }
                }
            }

            // R2: `ResultKt.throwOnFailure(r)` followed by final unconditional first-effect use of `r`.
            let r2_hit: Option<LocalId> = match stmts.get(i) {
                Some(Stmt::Expr(e)) => {
                    is_throw_on_failure_call(e, s).filter(|r| res_locals.contains(r))
                }
                _ => None,
            };
            if let Some(r) = r2_hit {
                let tail = stmts.get((i + 2)..).unwrap_or(&[]);
                let safe_next = stmts
                    .get(i + 1)
                    .is_some_and(|st| can_inline_result_into_stmt(st, r, program));
                if safe_next && !stmts_use_local(tail, r) {
                    let recv = Expr::synth(ExprKind::Local(r), JType::class(obj_ty));
                    let rep = make_result_call(
                        recv,
                        result_ty,
                        "getOrThrow",
                        Vec::new(),
                        JType::class(obj_ty),
                        None,
                    );
                    if let Some(next_st) = stmts.get_mut(i + 1) {
                        let mut staged = next_st.clone();
                        let mut truncated = false;
                        let replaced =
                            replace_local_in_stmt(&mut staged, r, &rep, &mut truncated, fuel, 0);
                        if replaced && !truncated {
                            *next_st = staged;
                            stmts.remove(i);
                            changed = true;
                            continue;
                        }
                    }
                }
            }

            i += 1;
        }

        for st in stmts.iter_mut() {
            if fuel.is_exhausted() {
                break;
            }
            crate::pass::exprs::stmt_for_each_child_list_mut(st, &mut |list| {
                changed |= walk_r1_r2_stmts(
                    list,
                    result_ty,
                    obj_ty,
                    res_locals,
                    program,
                    fuel,
                    depth + 1,
                );
            });
            crate::pass::exprs::stmt_for_each_expr_mut(st, &mut |e: &mut Expr| {
                changed |=
                    walk_r1_r2_expr(e, result_ty, obj_ty, res_locals, program, fuel, depth + 1);
            });
        }
        changed
    }

    fn walk_r1_r2_kblock(
        b: &mut KBlock,
        result_ty: TypeId,
        obj_ty: TypeId,
        res_locals: &BTreeSet<LocalId>,
        program: &Program<'_>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        let mut changed = walk_r1_r2_stmts(
            &mut b.stmts,
            result_ty,
            obj_ty,
            res_locals,
            program,
            fuel,
            depth + 1,
        );
        if let Some(v) = &mut b.value {
            changed |= walk_r1_r2_expr(v, result_ty, obj_ty, res_locals, program, fuel, depth + 1);
        }
        changed
    }

    fn walk_r1_r2_expr(
        e: &mut Expr,
        result_ty: TypeId,
        obj_ty: TypeId,
        res_locals: &BTreeSet<LocalId>,
        program: &Program<'_>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        match &mut e.kind {
            ExprKind::IfExpr { cond, then, else_ } => {
                changed |= walk_r1_r2_expr(
                    cond,
                    result_ty,
                    obj_ty,
                    res_locals,
                    program,
                    fuel,
                    depth + 1,
                );
                changed |= walk_r1_r2_kblock(
                    then,
                    result_ty,
                    obj_ty,
                    res_locals,
                    program,
                    fuel,
                    depth + 1,
                );
                changed |= walk_r1_r2_kblock(
                    else_,
                    result_ty,
                    obj_ty,
                    res_locals,
                    program,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                changed |= walk_r1_r2_kblock(
                    body,
                    result_ty,
                    obj_ty,
                    res_locals,
                    program,
                    fuel,
                    depth + 1,
                );
                for c in catches {
                    changed |= walk_r1_r2_kblock(
                        &mut c.body,
                        result_ty,
                        obj_ty,
                        res_locals,
                        program,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(f) = finally {
                    changed |= walk_r1_r2_stmts(
                        f,
                        result_ty,
                        obj_ty,
                        res_locals,
                        program,
                        fuel,
                        depth + 1,
                    );
                }
            }
            ExprKind::Run(b) => {
                changed |=
                    walk_r1_r2_kblock(b, result_ty, obj_ty, res_locals, program, fuel, depth + 1);
            }
            ExprKind::KLambda(kl) => {
                changed |= walk_r1_r2_kblock(
                    &mut kl.body,
                    result_ty,
                    obj_ty,
                    res_locals,
                    program,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::Lambda { body, .. } => match body {
                dexrs_ast::LambdaBody::Expr(inner) => {
                    changed |= walk_r1_r2_expr(
                        inner,
                        result_ty,
                        obj_ty,
                        res_locals,
                        program,
                        fuel,
                        depth + 1,
                    );
                }
                dexrs_ast::LambdaBody::Block(list) => {
                    changed |= walk_r1_r2_stmts(
                        list,
                        result_ty,
                        obj_ty,
                        res_locals,
                        program,
                        fuel,
                        depth + 1,
                    );
                }
            },
            ExprKind::When(w) => {
                if let Some(subj) = &mut w.subject {
                    changed |= walk_r1_r2_expr(
                        &mut subj.e,
                        result_ty,
                        obj_ty,
                        res_locals,
                        program,
                        fuel,
                        depth + 1,
                    );
                }
                for arm in &mut w.arms {
                    changed |= walk_r1_r2_kblock(
                        &mut arm.body,
                        result_ty,
                        obj_ty,
                        res_locals,
                        program,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(el) = &mut w.else_ {
                    changed |= walk_r1_r2_kblock(
                        el,
                        result_ty,
                        obj_ty,
                        res_locals,
                        program,
                        fuel,
                        depth + 1,
                    );
                }
            }
            _ => {
                e.for_each_child_mut(|c| {
                    changed |=
                        walk_r1_r2_expr(c, result_ty, obj_ty, res_locals, program, fuel, depth + 1);
                });
            }
        }
        changed
    }

    // 2b. R3 (unbox casts in known-success branches), R4 (`constructor-impl`), R5 (`-impl` calls).
    #[allow(clippy::too_many_arguments)]
    fn walk_stmt_list(
        stmts: &mut [Stmt],
        result_ty: TypeId,
        obj_ty: TypeId,
        throwable_ty: TypeId,
        res_locals: &BTreeSet<LocalId>,
        exc_of_result: &BTreeMap<LocalId, LocalId>,
        reassigned_locals: &BTreeSet<LocalId>,
        reassigned_truncated: bool,
        s: &dexrs_model::Symbols,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;

        for st in stmts.iter_mut() {
            if fuel.is_exhausted() {
                break;
            }
            if let Stmt::If { cond, then, else_ } = st {
                if !reassigned_truncated {
                    if let Some((r, ex_opt, in_then)) =
                        cond_proves_result_success(cond, result_ty, res_locals, exc_of_result, s, 0)
                    {
                        if !reassigned_locals.contains(&r)
                            && ex_opt.is_none_or(|ex| !reassigned_locals.contains(&ex))
                        {
                            let branch = if in_then { then } else { else_ };
                            for b_st in branch {
                                changed |=
                                    unbox_result_casts_in_stmt(b_st, r, result_ty, obj_ty, fuel, 0);
                            }
                        }
                    }
                }
            }
            crate::pass::exprs::stmt_for_each_child_list_mut(st, &mut |list| {
                changed |= walk_stmt_list(
                    list,
                    result_ty,
                    obj_ty,
                    throwable_ty,
                    res_locals,
                    exc_of_result,
                    reassigned_locals,
                    reassigned_truncated,
                    s,
                    fuel,
                    depth + 1,
                );
            });
            crate::pass::exprs::stmt_for_each_expr_mut(st, &mut |e: &mut Expr| {
                changed |= walk_expr(
                    e,
                    result_ty,
                    obj_ty,
                    throwable_ty,
                    res_locals,
                    exc_of_result,
                    reassigned_locals,
                    reassigned_truncated,
                    s,
                    fuel,
                    depth + 1,
                );
            });
        }
        changed
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_expr(
        e: &mut Expr,
        result_ty: TypeId,
        obj_ty: TypeId,
        throwable_ty: TypeId,
        res_locals: &BTreeSet<LocalId>,
        exc_of_result: &BTreeMap<LocalId, LocalId>,
        reassigned_locals: &BTreeSet<LocalId>,
        reassigned_truncated: bool,
        s: &dexrs_model::Symbols,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;

        // R3: known-success branch inside `IfExpr` BEFORE rewriting `cond`'s `-impl` call.
        if let ExprKind::IfExpr { cond, then, else_ } = &mut e.kind {
            if !reassigned_truncated {
                if let Some((r, ex_opt, in_then)) =
                    cond_proves_result_success(cond, result_ty, res_locals, exc_of_result, s, 0)
                {
                    if !reassigned_locals.contains(&r)
                        && ex_opt.is_none_or(|ex| !reassigned_locals.contains(&ex))
                    {
                        let branch = if in_then { then } else { else_ };
                        changed |=
                            unbox_result_casts_in_kblock(branch, r, result_ty, obj_ty, fuel, 0);
                    }
                }
            }
        }

        match &mut e.kind {
            ExprKind::IfExpr { cond, then, else_ } => {
                changed |= walk_expr(
                    cond,
                    result_ty,
                    obj_ty,
                    throwable_ty,
                    res_locals,
                    exc_of_result,
                    reassigned_locals,
                    reassigned_truncated,
                    s,
                    fuel,
                    depth + 1,
                );
                changed |= walk_kblock(
                    then,
                    result_ty,
                    obj_ty,
                    throwable_ty,
                    res_locals,
                    exc_of_result,
                    reassigned_locals,
                    reassigned_truncated,
                    s,
                    fuel,
                    depth + 1,
                );
                changed |= walk_kblock(
                    else_,
                    result_ty,
                    obj_ty,
                    throwable_ty,
                    res_locals,
                    exc_of_result,
                    reassigned_locals,
                    reassigned_truncated,
                    s,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                changed |= walk_kblock(
                    body,
                    result_ty,
                    obj_ty,
                    throwable_ty,
                    res_locals,
                    exc_of_result,
                    reassigned_locals,
                    reassigned_truncated,
                    s,
                    fuel,
                    depth + 1,
                );
                for c in catches {
                    changed |= walk_kblock(
                        &mut c.body,
                        result_ty,
                        obj_ty,
                        throwable_ty,
                        res_locals,
                        exc_of_result,
                        reassigned_locals,
                        reassigned_truncated,
                        s,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(f) = finally {
                    changed |= walk_stmt_list(
                        f,
                        result_ty,
                        obj_ty,
                        throwable_ty,
                        res_locals,
                        exc_of_result,
                        reassigned_locals,
                        reassigned_truncated,
                        s,
                        fuel,
                        depth + 1,
                    );
                }
            }
            ExprKind::Run(b) => {
                changed |= walk_kblock(
                    b,
                    result_ty,
                    obj_ty,
                    throwable_ty,
                    res_locals,
                    exc_of_result,
                    reassigned_locals,
                    reassigned_truncated,
                    s,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::KLambda(kl) => {
                changed |= walk_kblock(
                    &mut kl.body,
                    result_ty,
                    obj_ty,
                    throwable_ty,
                    res_locals,
                    exc_of_result,
                    reassigned_locals,
                    reassigned_truncated,
                    s,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::Lambda { body, .. } => match body {
                dexrs_ast::LambdaBody::Expr(inner) => {
                    changed |= walk_expr(
                        inner,
                        result_ty,
                        obj_ty,
                        throwable_ty,
                        res_locals,
                        exc_of_result,
                        reassigned_locals,
                        reassigned_truncated,
                        s,
                        fuel,
                        depth + 1,
                    );
                }
                dexrs_ast::LambdaBody::Block(list) => {
                    changed |= walk_stmt_list(
                        list,
                        result_ty,
                        obj_ty,
                        throwable_ty,
                        res_locals,
                        exc_of_result,
                        reassigned_locals,
                        reassigned_truncated,
                        s,
                        fuel,
                        depth + 1,
                    );
                }
            },
            ExprKind::When(w) => {
                if let Some(subj) = &mut w.subject {
                    changed |= walk_expr(
                        &mut subj.e,
                        result_ty,
                        obj_ty,
                        throwable_ty,
                        res_locals,
                        exc_of_result,
                        reassigned_locals,
                        reassigned_truncated,
                        s,
                        fuel,
                        depth + 1,
                    );
                }
                for arm in &mut w.arms {
                    changed |= walk_kblock(
                        &mut arm.body,
                        result_ty,
                        obj_ty,
                        throwable_ty,
                        res_locals,
                        exc_of_result,
                        reassigned_locals,
                        reassigned_truncated,
                        s,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(el) = &mut w.else_ {
                    changed |= walk_kblock(
                        el,
                        result_ty,
                        obj_ty,
                        throwable_ty,
                        res_locals,
                        exc_of_result,
                        reassigned_locals,
                        reassigned_truncated,
                        s,
                        fuel,
                        depth + 1,
                    );
                }
            }
            _ => {
                e.for_each_child_mut(|c| {
                    changed |= walk_expr(
                        c,
                        result_ty,
                        obj_ty,
                        throwable_ty,
                        res_locals,
                        exc_of_result,
                        reassigned_locals,
                        reassigned_truncated,
                        s,
                        fuel,
                        depth + 1,
                    );
                });
            }
        }

        // R4: `Result.constructor-impl(r)` where `r` is already a `result_local` -> `r`.
        if let Some(rl) = result_call_local_arg(e, result_ty, "constructor-impl", s) {
            if res_locals.contains(&rl) {
                let prov = e.prov;
                *e = Expr::new(ExprKind::Local(rl), JType::class(result_ty), prov);
                return true;
            }
        }

        // R5: `exceptionOrNull-impl`, `isSuccess-impl`, `isFailure-impl` on a `result_local`.
        let impl_kind: Option<u8> =
            if result_call_local_arg(e, result_ty, "exceptionOrNull-impl", s)
                .is_some_and(|r| res_locals.contains(&r))
            {
                Some(1)
            } else if result_call_local_arg(e, result_ty, "isSuccess-impl", s)
                .is_some_and(|r| res_locals.contains(&r))
            {
                Some(2)
            } else if result_call_local_arg(e, result_ty, "isFailure-impl", s)
                .is_some_and(|r| res_locals.contains(&r))
            {
                Some(3)
            } else {
                None
            };
        if let Some(k) = impl_kind {
            let prov = e.prov;
            if let ExprKind::Call { args, .. } = &mut e.kind {
                if let Some(recv) = args.pop() {
                    let exc_call = make_result_call(
                        recv,
                        result_ty,
                        "exceptionOrNull",
                        Vec::new(),
                        JType::class(throwable_ty),
                        prov,
                    );
                    *e = match k {
                        1 => exc_call,
                        2 => Expr::new(
                            ExprKind::Binary {
                                op: JBinOp::Eq,
                                l: Box::new(exc_call),
                                r: Box::new(Expr::new(
                                    ExprKind::Lit(Literal::Null),
                                    JType::Null,
                                    prov,
                                )),
                            },
                            JType::BOOLEAN,
                            prov,
                        ),
                        _ => Expr::new(
                            ExprKind::Binary {
                                op: JBinOp::Ne,
                                l: Box::new(exc_call),
                                r: Box::new(Expr::new(
                                    ExprKind::Lit(Literal::Null),
                                    JType::Null,
                                    prov,
                                )),
                            },
                            JType::BOOLEAN,
                            prov,
                        ),
                    };
                    return true;
                }
            }
        }

        changed
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_kblock(
        b: &mut KBlock,
        result_ty: TypeId,
        obj_ty: TypeId,
        throwable_ty: TypeId,
        res_locals: &BTreeSet<LocalId>,
        exc_of_result: &BTreeMap<LocalId, LocalId>,
        reassigned_locals: &BTreeSet<LocalId>,
        reassigned_truncated: bool,
        s: &dexrs_model::Symbols,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        let mut changed = walk_stmt_list(
            &mut b.stmts,
            result_ty,
            obj_ty,
            throwable_ty,
            res_locals,
            exc_of_result,
            reassigned_locals,
            reassigned_truncated,
            s,
            fuel,
            depth + 1,
        );
        if let Some(v) = &mut b.value {
            changed |= walk_expr(
                v,
                result_ty,
                obj_ty,
                throwable_ty,
                res_locals,
                exc_of_result,
                reassigned_locals,
                reassigned_truncated,
                s,
                fuel,
                depth + 1,
            );
        }
        changed
    }

    let mut changed = walk_r1_r2_stmts(
        &mut body.stmts,
        result_ty,
        obj_ty,
        &res_locals,
        program,
        fuel,
        0,
    );

    // Collect locals that are reassigned (or bound multiple times) AFTER R1/R2 so R3 only
    // unboxes casts when neither `ex` nor `r` is reassigned anywhere before/inside the guarded scope.
    let mut decl_counts: BTreeMap<LocalId, usize> = BTreeMap::new();
    let mut reassigned_locals: BTreeSet<LocalId> = BTreeSet::new();
    let mut exc_of_result: BTreeMap<LocalId, LocalId> = BTreeMap::new();
    let w_st = dexrs_idioms::walk::for_each_stmt(&body.stmts, &mut |st| match st {
        Stmt::Declare { local, init } => {
            let c = decl_counts.entry(*local).or_insert(0);
            *c += 1;
            if *c > 1 {
                reassigned_locals.insert(*local);
            }
            if let Some(init_e) = init {
                if let Some(rl) =
                    result_call_local_arg(init_e, result_ty, "exceptionOrNull-impl", s)
                {
                    exc_of_result.insert(*local, rl);
                }
            }
        }
        Stmt::Try { catches, .. } => {
            for c in catches {
                reassigned_locals.insert(c.param);
            }
        }
        Stmt::ForEach { var, .. } | Stmt::ForIn { var, .. } => {
            reassigned_locals.insert(*var);
        }
        _ => {}
    });
    let w_ex = dexrs_idioms::walk::for_each_expr(&body.stmts, &mut |e| match &e.kind {
        ExprKind::Assign { target, .. } => {
            if let ExprKind::Local(l) = target.kind {
                reassigned_locals.insert(l);
            }
        }
        ExprKind::Unary { op, e: inner } if op.is_increment() => {
            if let ExprKind::Local(l) = inner.kind {
                reassigned_locals.insert(l);
            }
        }
        ExprKind::TryExpr { catches, .. } => {
            for c in catches {
                reassigned_locals.insert(c.param);
            }
        }
        _ => {}
    });
    let reassigned_truncated = w_st.truncated || w_ex.truncated;

    changed |= walk_stmt_list(
        &mut body.stmts,
        result_ty,
        obj_ty,
        throwable_ty,
        &res_locals,
        &exc_of_result,
        &reassigned_locals,
        reassigned_truncated,
        s,
        fuel,
        0,
    );
    changed
}

/// Rewrites `java.lang.String.concat(String)` (emitted by R8 string optimizations; not a member
/// of `kotlin.String`) into a Kotlin string template (`"${a!!}${b!!}"`), preserving NPE and
/// evaluation-order semantics: only rewrites when `a` is known non-null or `b` is pure.
fn rewrite_string_concat(body: &mut Body, scope: &Scope<'_>, fuel: &mut Fuel) -> bool {
    let program = scope.program();
    let s = program.symbols();
    let Some(str_ty) = s.lookup_type("Ljava/lang/String;") else {
        return false;
    };
    let Some(concat_proto) = s.lookup_proto_desc("(Ljava/lang/String;)Ljava/lang/String;") else {
        return false;
    };
    let Some(concat_mid) = s.lookup_method(str_ty, "concat", concat_proto) else {
        return false;
    };

    fn expr_is_known_non_null(e: &Expr, locals: &[LocalDecl]) -> bool {
        match &e.kind {
            ExprKind::Lit(Literal::Null) => false,
            ExprKind::Lit(_)
            | ExprKind::StringTemplate(_)
            | ExprKind::NotNull(_)
            | ExprKind::NotNullCast { .. }
            | ExprKind::New { .. }
            | ExprKind::KNew(_)
            | ExprKind::This => true,
            ExprKind::Local(l) => locals.get(l.index()).is_some_and(|d| {
                d.ty.is_primitive()
                    || d.kotlin
                        .as_ref()
                        .is_some_and(|kl| kl.null == KNull::NotNull && !kl.ty.nullable)
            }),
            _ => e.ty.is_primitive(),
        }
    }

    fn walk_expr(
        e: &mut Expr,
        concat_mid: MethodId,
        str_ty: TypeId,
        program: &Program<'_>,
        locals: &[LocalDecl],
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        match &mut e.kind {
            ExprKind::IfExpr { cond, then, else_ } => {
                changed |= walk_expr(cond, concat_mid, str_ty, program, locals, fuel, depth + 1);
                changed |= walk_kblock(then, concat_mid, str_ty, program, locals, fuel, depth + 1);
                changed |= walk_kblock(else_, concat_mid, str_ty, program, locals, fuel, depth + 1);
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                changed |= walk_kblock(body, concat_mid, str_ty, program, locals, fuel, depth + 1);
                for c in catches {
                    changed |= walk_kblock(
                        &mut c.body,
                        concat_mid,
                        str_ty,
                        program,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(f) = finally {
                    changed |= walk_stmts(f, concat_mid, str_ty, program, locals, fuel, depth + 1);
                }
            }
            ExprKind::Run(b) => {
                changed |= walk_kblock(b, concat_mid, str_ty, program, locals, fuel, depth + 1);
            }
            ExprKind::KLambda(kl) => {
                changed |= walk_kblock(
                    &mut kl.body,
                    concat_mid,
                    str_ty,
                    program,
                    locals,
                    fuel,
                    depth + 1,
                );
            }
            ExprKind::Lambda { body, .. } => match body {
                dexrs_ast::LambdaBody::Expr(inner) => {
                    changed |=
                        walk_expr(inner, concat_mid, str_ty, program, locals, fuel, depth + 1);
                }
                dexrs_ast::LambdaBody::Block(list) => {
                    changed |=
                        walk_stmts(list, concat_mid, str_ty, program, locals, fuel, depth + 1);
                }
            },
            ExprKind::When(w) => {
                if let Some(subj) = &mut w.subject {
                    changed |= walk_expr(
                        &mut subj.e,
                        concat_mid,
                        str_ty,
                        program,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
                for arm in &mut w.arms {
                    changed |= walk_kblock(
                        &mut arm.body,
                        concat_mid,
                        str_ty,
                        program,
                        locals,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(el) = &mut w.else_ {
                    changed |=
                        walk_kblock(el, concat_mid, str_ty, program, locals, fuel, depth + 1);
                }
            }
            _ => {
                e.for_each_child_mut(|c| {
                    changed |= walk_expr(c, concat_mid, str_ty, program, locals, fuel, depth + 1);
                });
            }
        }

        let can_rewrite = match &e.kind {
            ExprKind::Call {
                recv: Some(a),
                target: InvokeTarget::Method(m),
                kind: InvokeKind::Virtual,
                args,
                ..
            } if *m == concat_mid && args.len() == 1 => {
                expr_is_known_non_null(a, locals)
                    || args.first().is_some_and(|b| is_pure_expr(b, program, 0))
            }
            _ => false,
        };
        if can_rewrite {
            let prov = e.prov;
            if let ExprKind::Call { recv, args, .. } = &mut e.kind {
                if let (Some(a), Some(b)) = (recv.take(), args.pop()) {
                    let a_part = match a.kind {
                        ExprKind::Lit(Literal::Str(js)) => TemplatePart::Text(js),
                        _ => TemplatePart::Expr(Expr::new(
                            ExprKind::NotNull(a),
                            JType::class(str_ty),
                            prov,
                        )),
                    };
                    let b_part = match b.kind {
                        ExprKind::Lit(Literal::Str(js)) => TemplatePart::Text(js),
                        _ => TemplatePart::Expr(Expr::new(
                            ExprKind::NotNull(Box::new(b)),
                            JType::class(str_ty),
                            prov,
                        )),
                    };
                    *e = Expr::new(
                        ExprKind::StringTemplate(vec![a_part, b_part]),
                        JType::class(str_ty),
                        prov,
                    );
                    return true;
                }
            }
        }
        changed
    }

    fn walk_kblock(
        b: &mut KBlock,
        concat_mid: MethodId,
        str_ty: TypeId,
        program: &Program<'_>,
        locals: &[LocalDecl],
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        let mut changed = walk_stmts(
            &mut b.stmts,
            concat_mid,
            str_ty,
            program,
            locals,
            fuel,
            depth + 1,
        );
        if let Some(v) = &mut b.value {
            changed |= walk_expr(v, concat_mid, str_ty, program, locals, fuel, depth + 1);
        }
        changed
    }

    fn walk_stmts(
        stmts: &mut [Stmt],
        concat_mid: MethodId,
        str_ty: TypeId,
        program: &Program<'_>,
        locals: &[LocalDecl],
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        for st in stmts {
            if fuel.is_exhausted() {
                break;
            }
            crate::pass::exprs::stmt_for_each_expr_mut(st, &mut |e: &mut Expr| {
                changed |= walk_expr(e, concat_mid, str_ty, program, locals, fuel, depth + 1);
            });
            crate::pass::exprs::stmt_for_each_child_list_mut(st, &mut |list| {
                changed |= walk_stmts(list, concat_mid, str_ty, program, locals, fuel, depth + 1);
            });
        }
        changed
    }

    walk_stmts(
        &mut body.stmts,
        concat_mid,
        str_ty,
        program,
        &body.locals,
        fuel,
        0,
    )
}

/// Annotates locals initialised by a `suspend` `KLambda` (`var f = { p -> ... await() }`) with an
/// explicit `suspend (...) -> ...` Kotlin function type and explicit lambda parameter types so
/// kotlinc resolves the lambda as a suspend lambda rather than failing with
/// `VALUE_PARAMETER_WITHOUT_EXPLICIT_TYPE` / `NON_LOCAL_SUSPENSION_POINT`.
fn annotate_suspend_lambda_locals(body: &mut Body, scope: &Scope<'_>, fuel: &mut Fuel) -> bool {
    if fuel.consume(1).is_err() {
        return false;
    }
    let program = scope.program();
    let s = program.symbols();
    let obj_ty = program.object_type();
    let mut changed = false;

    fn find_klambda_mut(e: &mut Expr, depth: usize) -> Option<&mut KLambda> {
        if depth >= MAX_DEPTH {
            return None;
        }
        match &mut e.kind {
            ExprKind::KLambda(kl) => Some(kl),
            ExprKind::Cast { e: inner, .. } | ExprKind::NotNullCast { e: inner, .. } => {
                find_klambda_mut(inner, depth + 1)
            }
            _ => None,
        }
    }
    let locals = &mut body.locals;
    let _ = dexrs_idioms::walk::rewrite_stmt_lists(&mut body.stmts, |list| {
        let mut hit = false;
        for st in list.iter_mut() {
            let Stmt::Declare {
                local,
                init: Some(init),
            } = st
            else {
                continue;
            };
            let Some(kl) = find_klambda_mut(init, 0) else {
                continue;
            };
            if !kl.suspend {
                continue;
            }
            // Build parameter types from each lambda parameter's `LocalDecl` and mark `typed = true`.
            let mut param_ktys: Vec<KType> = Vec::with_capacity(kl.params.len());
            let mut all_params_typed = true;
            for lp in &mut kl.params {
                let Some(pd) = locals.get(lp.local.index()) else {
                    all_params_typed = false;
                    break;
                };
                if let Some(p_kl) = &pd.kotlin {
                    param_ktys.push(p_kl.ty.clone());
                } else if pd.ty.is_primitive() || pd.ty.class_id().is_some_and(|t| t != obj_ty) {
                    param_ktys.push(KType::not_null(pd.ty.clone()));
                } else {
                    param_ktys.push(KType::nullable(JType::class(obj_ty)));
                }
                if !lp.typed {
                    lp.typed = true;
                    changed = true;
                    hit = true;
                }
            }
            if !all_params_typed {
                continue;
            }
            // Infer return type from `kl.body.value` (or `Unit` when `None`).
            let ret_kty = match kl.body.value.as_deref() {
                Some(v) if v.ty.is_primitive() => KType::not_null(v.ty.clone()),
                Some(v) if v.ty.class_id().is_some_and(|t| t != obj_ty) => {
                    KType::not_null(v.ty.clone())
                }
                Some(_) => KType::nullable(JType::class(obj_ty)),
                None => KType::not_null(JType::VOID),
            };
            let fn_desc = format!("Lkotlin/jvm/functions/Function{};", param_ktys.len() + 1);
            let fn_ty = s.lookup_type(&fn_desc).unwrap_or(obj_ty);
            if let Some(d) = locals.get_mut(local.index()) {
                let already_explicit_suspend = d.kotlin.as_ref().is_some_and(|kl_decl| {
                    kl_decl.explicit_type
                        && kl_decl.ty.fun_type.as_deref().is_some_and(|ft| ft.suspend)
                });
                if !already_explicit_suspend {
                    let ft = KFunType {
                        receiver: kl.receiver.clone(),
                        params: param_ktys,
                        ret: ret_kty,
                        suspend: true,
                        composable: kl.composable,
                    };
                    d.kotlin = Some(KLocal {
                        ty: KType {
                            ty: JType::class(fn_ty),
                            args: Vec::new(),
                            nullable: false,
                            flexible: false,
                            mutable: false,
                            fun_type: Some(Box::new(ft)),
                        },
                        null: KNull::NotNull,
                        explicit_type: true,
                    });
                    changed = true;
                    hit = true;
                }
            }
        }
        hit
    });
    changed
}

/// Inlines single-assignment local aliases of captured `FunctionN` parameters (e.g. R8's
/// `var function1 = f; function1.invoke(...)` inside an `object : (Int) -> Int` capturing a
/// `crossinline` parameter `f`, which kotlinc rejects with `USAGE_IS_NOT_INLINABLE`).
fn inline_captured_function_aliases(body: &mut Body, scope: &Scope<'_>, fuel: &mut Fuel) -> bool {
    if fuel.consume(1).is_err() {
        return false;
    }
    let s = scope.program().symbols();
    let is_captured_fn = |l: LocalId| -> bool {
        body.locals.get(l.index()).is_some_and(|d| {
            matches!(d.role, LocalRole::Captured(_))
                && (d.kotlin.as_ref().is_some_and(|kl| kl.ty.fun_type.is_some())
                    || d.ty.class_id().is_some_and(|tid| {
                        s.type_desc(tid)
                            .starts_with("Lkotlin/jvm/functions/Function")
                    }))
        })
    };

    // Collect locals assigned more than once or mutated anywhere in `body.stmts`.
    let mut writes: BTreeMap<LocalId, usize> = BTreeMap::new();
    let w1 = dexrs_idioms::walk::for_each_stmt(&body.stmts, &mut |st| {
        if let Stmt::Declare { local, init } = st {
            if init.is_some() {
                *writes.entry(*local).or_insert(0) += 1;
            }
        }
    });
    let w2 = dexrs_idioms::walk::for_each_expr(&body.stmts, &mut |e| {
        if let ExprKind::Assign { target, .. } = &e.kind {
            if let ExprKind::Local(l) = target.kind {
                *writes.entry(l).or_insert(0) += 1;
            }
        }
    });
    if w1.truncated || w2.truncated {
        return false;
    }

    // Find `var tmp = cap` where `cap` is a captured function param and `tmp` is written once.
    let mut aliases: BTreeMap<LocalId, LocalId> = BTreeMap::new();
    let _ = dexrs_idioms::walk::for_each_stmt(&body.stmts, &mut |st| {
        if let Stmt::Declare {
            local: tmp,
            init:
                Some(Expr {
                    kind: ExprKind::Local(cap),
                    ..
                }),
        } = st
        {
            if *tmp != *cap
                && is_captured_fn(*cap)
                && writes.get(tmp).copied().unwrap_or(0) == 1
                && writes.get(cap).copied().unwrap_or(0) == 0
            {
                aliases.insert(*tmp, *cap);
            }
        }
    });
    if aliases.is_empty() {
        return false;
    }

    let mut changed = false;
    let _ = dexrs_idioms::walk::rewrite_stmt_lists(&mut body.stmts, |list| {
        let before = list.len();
        list.retain(|st| !matches!(st, Stmt::Declare { local, .. } if aliases.contains_key(local)));
        if list.len() == before {
            false
        } else {
            changed = true;
            true
        }
    });
    if changed {
        let _ = dexrs_idioms::walk::rewrite_exprs(&mut body.stmts, |e| {
            if let ExprKind::Local(l) = e.kind {
                if let Some(&cap) = aliases.get(&l) {
                    e.kind = ExprKind::Local(cap);
                    return true;
                }
            }
            false
        });
    }
    changed
}
