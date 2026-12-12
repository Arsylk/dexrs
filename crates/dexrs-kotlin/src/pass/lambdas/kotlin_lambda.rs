//! `docs/KOTLIN.md` §4.3 "Kotlin lambda" row (`Body` pass, runs after `COMMON`'s `"lambdas"`
//! pass): converts `ExprKind::Lambda` produced by `COMMON` into `ExprKind::KLambda`, preserving
//! `origin`, dropping trailing `return Unit.INSTANCE`, choosing `it` for an unnamed single
//! parameter, and choosing `sam_ctor` when the interface is a SAM interface.

use dexrs_ast::{
    Body, Expr, ExprKind, JType, JTypeArg, KBlock, KLambda, KLog, LambdaBody, LambdaParam,
    MemberAst, Stmt, UnitAst,
};
use dexrs_idioms::{IdiomTarget, Pass, UnitFacts};
use dexrs_ir::Fuel;

use super::class_lambda::maybe_set_implicit_it;
use super::fold::{
    ChildMut, MAX_DEPTH, for_each_expr_child_mut, function_family_arity, is_unit_instance,
    kotlin_plan, sam_interface_arity, stmts_to_kblock, unwrap_box_expr, visit_stmt_children_mut,
    visit_stmt_exprs_mut,
};
use crate::plan::RuntimeRole;

/// The `Kotlin lambda` pass (`docs/KOTLIN.md` §4.3).
pub(crate) struct KotlinLambdaPass;

/// Registered instance.
pub(crate) static KOTLIN_LAMBDA: KotlinLambdaPass = KotlinLambdaPass;

impl Pass for KotlinLambdaPass {
    fn name(&self) -> &'static str {
        "Kotlin lambda"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let mut changed = false;
        for c in &mut unit.classes {
            if c.hidden.is_some() {
                continue;
            }
            for member in &mut c.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() {
                    continue;
                }
                if fuel.consume(1).is_err() {
                    return changed;
                }
                // Fast read-only pre-check: `Kotlin lambda` only rewrites Java `ExprKind::Lambda`
                // produced by `COMMON`'s `"lambdas"` pass (rare in Kotlin units). Avoids taking
                // `m.body.stmts` and running `dyn FnMut` mutable traversals when none exists.
                if !dexrs_idioms::walk::any_expr(&m.body.stmts, |e| {
                    matches!(e.kind, ExprKind::Lambda { .. })
                }) {
                    continue;
                }
                let mut rewrites = 0u32;
                let mut stmts = std::mem::take(&mut m.body.stmts);
                rewrite_stmts(&mut stmts, &m.body, facts, &mut rewrites, 0);
                m.body.stmts = stmts;
                if rewrites > 0 {
                    changed = true;
                    for _ in 0..rewrites {
                        m.kotlin_log.push(("Kotlin lambda", KLog::Rewrite));
                    }
                }
            }
        }
        changed
    }
}

fn rewrite_stmts(
    stmts: &mut [Stmt],
    body: &Body,
    facts: &UnitFacts<'_>,
    rewrites: &mut u32,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        visit_stmt_exprs_mut(s, &mut |e| {
            rewrite_expr(e, body, facts, rewrites, depth + 1);
        });
        visit_stmt_children_mut(s, &mut |list| {
            rewrite_stmts(list, body, facts, rewrites, depth + 1);
        });
    }
}

fn rewrite_block(
    b: &mut KBlock,
    body: &Body,
    facts: &UnitFacts<'_>,
    rewrites: &mut u32,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    rewrite_stmts(&mut b.stmts, body, facts, rewrites, depth + 1);
    if let Some(v) = &mut b.value {
        rewrite_expr(v, body, facts, rewrites, depth + 1);
    }
}

fn rewrite_expr(
    e: &mut Expr,
    body: &Body,
    facts: &UnitFacts<'_>,
    rewrites: &mut u32,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    // Rewrite children first (bottom-up so nested lambdas convert cleanly).
    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => rewrite_expr(c, body, facts, rewrites, depth + 1),
        ChildMut::Block(b) => rewrite_block(b, body, facts, rewrites, depth + 1),
        ChildMut::Stmts(list) => rewrite_stmts(list, body, facts, rewrites, depth + 1),
    });

    // Strip a redundant cast `(Iface) lambda` wrapping a `Lambda` whose target is already `Iface`.
    let iface_ty = e.ty.class_id();
    let Some(iface_ty) = iface_ty else {
        return;
    };
    let is_func = function_family_arity(iface_ty, facts).is_some();
    if !is_func && sam_interface_arity(iface_ty, facts).is_none() {
        return;
    }

    if !matches!(e.kind, ExprKind::Lambda { .. }) {
        return;
    }

    let ExprKind::Lambda {
        params,
        typed_params,
        body: lbody,
        origin,
    } = std::mem::replace(&mut e.kind, ExprKind::This)
    else {
        return;
    };

    let raw_func = is_func
        && matches!(
            &e.ty,
            JType::Class { args, .. } if args.is_empty() || args.iter().any(|a| matches!(a, JTypeArg::Any))
        );
    let typed = typed_params || raw_func;
    let mut kparams: Vec<LambdaParam> = params
        .into_iter()
        .map(|local| LambdaParam {
            local,
            typed,
            it: false,
        })
        .collect();
    maybe_set_implicit_it(body, &mut kparams, facts);

    let returns_unit = is_void_or_unit_sam(&e.ty, iface_ty, is_func, &lbody, facts);
    let kblock = match lbody {
        LambdaBody::Expr(inner) => {
            if returns_unit && is_unit_instance(&inner, facts) {
                KBlock::default()
            } else {
                let v = if is_func {
                    unwrap_box_expr(*inner, facts.program)
                } else {
                    *inner
                };
                KBlock::value(v)
            }
        }
        LambdaBody::Block(stmts) => stmts_to_kblock(stmts, facts, returns_unit, is_func),
    };

    let sam_ctor = (!is_func).then_some(iface_ty);
    e.kind = ExprKind::KLambda(Box::new(KLambda {
        params: kparams,
        body: kblock,
        suspend: false,
        composable: false,
        receiver: None,
        sam_ctor,
        origin,
    }));
    *rewrites = rewrites.saturating_add(1);
}

fn is_unit_type(ty: dexrs_model::TypeId, facts: &UnitFacts<'_>) -> bool {
    if facts.symbols().type_desc(ty) == "Lkotlin/Unit;" {
        return true;
    }
    if let Some(kp) = kotlin_plan(facts) {
        if kp.program.runtime().types(RuntimeRole::Unit).contains(&ty) {
            return true;
        }
    }
    false
}

fn is_object_method(name: &str, desc: &str) -> bool {
    matches!(
        (name, desc),
        ("equals", "(Ljava/lang/Object;)Z")
            | ("hashCode", "()I")
            | ("toString", "()Ljava/lang/String;")
    )
}

fn is_void_or_unit_sam(
    jty: &JType,
    iface_ty: dexrs_model::TypeId,
    is_func: bool,
    lbody: &LambdaBody,
    facts: &UnitFacts<'_>,
) -> bool {
    if let JType::Class { args, .. } = jty {
        if let Some(JTypeArg::Type(JType::Class { ty: last, .. })) = args.last() {
            if is_unit_type(*last, facts) {
                return true;
            }
        }
    }
    let desc = facts.symbols().type_desc(iface_ty);
    if desc == "Ljava/lang/Runnable;" {
        return true;
    }
    if let Some(def) = facts.program.class(iface_ty) {
        let abstracts: Vec<_> = def
            .methods
            .iter()
            .filter(|m| {
                if m.access.is_static() || !m.access.is_abstract() {
                    return false;
                }
                let sym = facts.symbols().method(m.id);
                let name = facts.symbols().get_string(sym.name).unwrap_or("");
                let pdesc = facts.symbols().proto_descriptor(sym.proto);
                !is_object_method(name, &pdesc)
            })
            .collect();
        if let [only] = abstracts.as_slice() {
            if let Some(proto) = facts
                .symbols()
                .get_method(only.id)
                .and_then(|s| facts.symbols().get_proto(s.proto))
            {
                let rd = facts.symbols().type_desc(proto.ret);
                return rd == "V" || is_unit_type(proto.ret, facts);
            }
        }
    } else if let Some(fw) = facts.program.framework() {
        if let Some(ci) = fw.find(desc) {
            let acc = dexrs_model::AccessFlags(ci.access());
            if acc.is_interface() && !acc.is_annotation() {
                let abstracts: Vec<_> = ci
                    .methods()
                    .filter(|m| {
                        let macc = dexrs_model::AccessFlags(m.access());
                        !macc.is_static()
                            && macc.is_abstract()
                            && !is_object_method(m.name(), m.descriptor())
                    })
                    .collect();
                if let [only] = abstracts.as_slice() {
                    if only.descriptor().ends_with(")V")
                        || only.descriptor().ends_with(")Lkotlin/Unit;")
                    {
                        return true;
                    }
                }
            }
        }
    }
    // Raw `FunctionN` without concrete type arguments: check if every return in the body returns
    // `Unit.INSTANCE`.
    if is_func
        && matches!(
            jty,
            JType::Class { args, .. } if args.is_empty() || matches!(args.last(), Some(JTypeArg::Any))
        )
    {
        return match lbody {
            LambdaBody::Expr(e) => is_unit_instance(e, facts),
            LambdaBody::Block(stmts) => {
                let mut saw_ret = false;
                let all_unit = check_all_returns_unit(stmts, facts, &mut saw_ret, 0);
                saw_ret && all_unit
            }
        };
    }
    false
}

fn check_all_returns_unit(
    stmts: &[Stmt],
    facts: &UnitFacts<'_>,
    saw_ret: &mut bool,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    for s in stmts {
        match s {
            Stmt::Return(None) => {
                *saw_ret = true;
            }
            Stmt::Return(Some(e)) => {
                *saw_ret = true;
                if !is_unit_instance(e, facts) {
                    return false;
                }
            }
            _ => {
                for list in s.child_lists() {
                    if !check_all_returns_unit(list, facts, saw_ret, depth + 1) {
                        return false;
                    }
                }
            }
        }
    }
    true
}
