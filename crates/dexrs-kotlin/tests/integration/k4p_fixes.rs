//! Kotlin legalise rules narrowed by the k4p review (`reports/fix-k4p.json`): for each rule a
//! positive case (the rewrite still fires where it is exact) and a negative case (the body
//! keeps its form where the rewrite would change behaviour or binding), on hand-built bodies
//! placed in a fixture unit so the Kotlin plan (metadata, runtime map) is available.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "integration tests assert directly on AST results"
)]

use super::common;

use std::path::Path;
use std::sync::Arc;

use dexrs_ast::{
    Body, ClassAst, Expr, ExprKind, JType, KBlock, KLambda, LambdaOrigin, LambdaParam, Literal,
    LocalDecl, LocalId, MemberAst, MethodAst, MethodKind, Stmt, UnitAst,
};
use dexrs_idioms::{Plan, UnitFacts, run_legalise_with};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_kotlin::{KotlinBudgets, KotlinOptions, KotlinPlanned, languages, legalise, plan};
use dexrs_model::{AccessFlags, InvokeKind, MethodId, Program};
use dexrs_types::UnitSignatures;

use common::plan_util;

fn with_plan(set: &str, f: impl FnOnce(&Program<'_>, Plan)) {
    let dex = plan_util::fixtures_dir()
        .join("dex")
        .join(format!("kotlin-{set}.dex"));
    let mut libs = dexrs_testkit::kotlin_fixture_classpath(set).unwrap_or_default();
    if libs.is_empty() {
        libs.extend(plan_util::kotlin_stdlib_jar());
    }
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: libs,
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    plan_util::with_program(Path::new(&dex), |program| {
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let base = plan_util::build_units(program);
        let ku = languages(&kp, program, base.units(), None, &lift, &mut fuel);
        let planned = KotlinPlanned {
            program: kp,
            units: ku,
        };
        f(program, base.with_kotlin(Arc::new(planned)));
    });
}

fn mid(program: &Program<'_>, desc: &str) -> MethodId {
    program
        .symbols()
        .lookup_method_desc(desc)
        .unwrap_or_else(|| panic!("missing method {desc}"))
}

fn class(program: &Program<'_>, desc: &str) -> JType {
    JType::class(program.symbols().lookup_type(desc).expect(desc))
}

/// Legalises `body` as the body of static method `host` (of its own class's unit).
fn legalise_in(program: &Program<'_>, plan: &Plan, host: MethodId, ret: JType, body: Body) -> Body {
    let s = program.symbols();
    let cls_ty = s.method(host).class;
    let cid = program.class_id(cls_ty).expect("host class");
    let mut m = MethodAst::new(host, MethodKind::Static, AccessFlags::PUBLIC, ret);
    m.body = body;
    let mut cls = ClassAst::new(cid, cls_ty, AccessFlags::PUBLIC);
    cls.members.push(MemberAst::Method(m));
    let mut unit = UnitAst::new(cid, vec![cls]);
    let lift = |m| plan_util::lift_method(program, m);
    let sigs = UnitSignatures::default();
    let facts = UnitFacts {
        program,
        plan,
        sigs: &sigs,
        methods: &[],
        lift_other: &lift,
        unit: plan.unit_of(cid).expect("unit"),
    };
    let mut fuel = Fuel::new(1_000_000);
    let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);
    let (_, m) = unit.method(host).expect("host method");
    m.body.clone()
}

fn local(id: LocalId, ty: JType) -> Expr {
    Expr::synth(ExprKind::Local(id), ty)
}

fn static_call(m: MethodId, args: Vec<Expr>, ty: JType) -> Expr {
    Expr::synth(
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            type_args: Vec::new(),
            args,
        },
        ty,
    )
}

fn lambda(params: Vec<LocalId>, stmts: Vec<Stmt>, value: Option<Expr>, origin: MethodId) -> Expr {
    Expr::synth(
        ExprKind::KLambda(Box::new(KLambda {
            params: params
                .into_iter()
                .map(|l| LambdaParam {
                    local: l,
                    typed: false,
                    it: false,
                })
                .collect(),
            body: KBlock {
                stmts,
                value: value.map(Box::new),
            },
            suspend: false,
            composable: false,
            receiver: None,
            sam_ctor: None,
            origin: LambdaOrigin::Impl(origin),
        })),
        JType::Null,
    )
}

fn has_declare_of(stmts: &[Stmt], l: LocalId) -> bool {
    stmts
        .iter()
        .any(|s| matches!(s, Stmt::Declare { local, .. } if *local == l))
}

fn count_calls_to(stmts: &[Stmt], m: MethodId) -> usize {
    let mut n = 0;
    let _ = dexrs_idioms::walk::for_each_expr(stmts, &mut |e| match &e.kind {
        ExprKind::Call {
            target: InvokeTarget::Method(t),
            ..
        } if *t == m => n += 1,
        ExprKind::KCall(kc) if kc.target == m => n += 1,
        _ => {}
    });
    n
}

// ---- collectionSizeOrDefault (major #6) ----

#[test]
fn collection_size_or_default_needs_constant_default_and_non_null_receiver() {
    with_plan("collections", |program, plan| {
        let csod = mid(
            program,
            "Lkotlin/collections/CollectionsKt;->collectionSizeOrDefault(Ljava/lang/Iterable;I)I",
        );
        let host = mid(
            program,
            "Lfx/kotlin/collections/CollectionsKt;->chains(Ljava/util/List;)Ljava/lang/String;",
        );
        let init = mid(program, "Ljava/util/ArrayList;-><init>()V");
        let array_list = class(program, "Ljava/util/ArrayList;");
        let make = |default: Expr| {
            let mut body = Body::default();
            let l = body.add_local(LocalDecl::var(array_list.clone())).unwrap();
            let n = body.add_local(LocalDecl::var(JType::INT)).unwrap();
            body.stmts.push(Stmt::Declare {
                local: l,
                init: Some(Expr::synth(
                    ExprKind::New {
                        ty: array_list.clone(),
                        ctor: Some(init),
                        outer: None,
                        args: Vec::new(),
                        body: None,
                    },
                    array_list.clone(),
                )),
            });
            body.stmts.push(Stmt::Declare {
                local: n,
                init: Some(static_call(
                    csod,
                    vec![local(l, array_list.clone()), default],
                    JType::INT,
                )),
            });
            body.stmts.push(Stmt::Return(Some(Expr::lit(
                Literal::string("x"),
                class(program, "Ljava/lang/String;"),
            ))));
            body
        };
        // Positive: constant default, non-null receiver -> the exact Kotlin body (`.size`).
        let out = legalise_in(
            program,
            &plan,
            host,
            class(program, "Ljava/lang/String;"),
            make(Expr::lit(Literal::Int(10), JType::INT)),
        );
        assert_eq!(count_calls_to(&out.stmts, csod), 0, "{:#?}", out.stmts);
        // Negative: a default with effects is evaluated by the original on every path.
        let effect = static_call(
            host,
            vec![Expr::lit(Literal::Null, JType::Null)],
            JType::INT,
        );
        let out = legalise_in(
            program,
            &plan,
            host,
            class(program, "Ljava/lang/String;"),
            make(effect),
        );
        assert_eq!(count_calls_to(&out.stmts, csod), 1, "{:#?}", out.stmts);
    });
}

// ---- inline_single_use_lambdas (major #7) ----

#[test]
fn single_use_lambda_inlines_only_into_a_direct_argument() {
    with_plan("collections", |program, plan| {
        let host = mid(
            program,
            "Lfx/kotlin/collections/CollectionsKt;->chains(Ljava/util/List;)Ljava/lang/String;",
        );
        let string = class(program, "Ljava/lang/String;");
        let make = |nested: bool| {
            let mut body = Body::default();
            let f = body.add_local(LocalDecl::var(JType::Null)).unwrap();
            body.stmts.push(Stmt::Declare {
                local: f,
                init: Some(lambda(
                    Vec::new(),
                    Vec::new(),
                    Some(Expr::lit(Literal::Int(1), JType::INT)),
                    host,
                )),
            });
            let use_f = static_call(host, vec![local(f, JType::Null)], string.clone());
            let stmt = if nested {
                // `host({ host(f) })`: the lambda would be created on every call instead of once.
                static_call(
                    host,
                    vec![lambda(Vec::new(), Vec::new(), Some(use_f), host)],
                    string.clone(),
                )
            } else {
                use_f
            };
            body.stmts.push(Stmt::Expr(stmt));
            body.stmts.push(Stmt::Return(Some(Expr::lit(
                Literal::string("x"),
                string.clone(),
            ))));
            (body, f)
        };
        let (b, f) = make(false);
        let out = legalise_in(program, &plan, host, string.clone(), b);
        assert!(!has_declare_of(&out.stmts, f), "{:#?}", out.stmts);
        let (b, f) = make(true);
        let out = legalise_in(program, &plan, host, string.clone(), b);
        assert!(has_declare_of(&out.stmts, f), "{:#?}", out.stmts);
    });
}

// ---- split_incompatible_local_overwrites (major #8) ----

#[test]
fn incompatible_overwrite_splits_unless_captured_and_keeps_nested_blocks() {
    with_plan("collections", |program, plan| {
        let host = mid(
            program,
            "Lfx/kotlin/collections/CollectionsKt;->chains(Ljava/util/List;)Ljava/lang/String;",
        );
        let string = class(program, "Ljava/lang/String;");
        let class_ty = class(program, "Ljava/util/ArrayList;");
        let init = mid(program, "Ljava/util/ArrayList;-><init>()V");
        let make = |captured: bool| {
            let mut body = Body::default();
            let x = body.add_local(LocalDecl::var(class_ty.clone())).unwrap();
            body.stmts.push(Stmt::Declare {
                local: x,
                init: Some(Expr::synth(
                    ExprKind::New {
                        ty: class_ty.clone(),
                        ctor: Some(init),
                        outer: None,
                        args: Vec::new(),
                        body: None,
                    },
                    class_ty.clone(),
                )),
            });
            if captured {
                body.stmts.push(Stmt::Expr(static_call(
                    host,
                    vec![lambda(
                        Vec::new(),
                        Vec::new(),
                        Some(local(x, class_ty.clone())),
                        host,
                    )],
                    string.clone(),
                )));
            }
            body.stmts.push(Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(local(x, class_ty.clone())),
                    op: None,
                    value: Box::new(Expr::lit(Literal::string("s"), string.clone())),
                },
                class_ty.clone(),
            )));
            body.stmts.push(Stmt::Nested(vec![Stmt::Expr(static_call(
                host,
                vec![local(x, string.clone())],
                string.clone(),
            ))]));
            body.stmts.push(Stmt::Return(Some(Expr::lit(
                Literal::string("x"),
                string.clone(),
            ))));
            (body, x)
        };
        let (b, x) = make(false);
        let n_locals = b.locals.len();
        let out = legalise_in(program, &plan, host, string.clone(), b);
        assert!(out.locals.len() > n_locals, "split adds a fresh local");
        assert!(
            out.stmts.iter().any(|s| matches!(s, Stmt::Nested(_))),
            "a `run {{ }}` block is never flattened: {:#?}",
            out.stmts
        );
        let _ = x;
        // Negative: the lambda captured `x` before the overwrite; it must see the new value.
        let (b, x) = make(true);
        let out = legalise_in(program, &plan, host, string.clone(), b);
        let assigns = out
            .stmts
            .iter()
            .filter(|s| {
                matches!(s, Stmt::Expr(Expr { kind: ExprKind::Assign { target, .. }, .. })
                    if matches!(target.kind, ExprKind::Local(l) if l == x))
            })
            .count();
        assert_eq!(
            assigns, 1,
            "captured local must not split: {:#?}",
            out.stmts
        );
    });
}

// ---- fix_receiver_lambda_args (major #5) ----

#[test]
fn receiver_lambda_rewrites_only_without_own_this() {
    with_plan("functions", |program, plan| {
        let build = mid(
            program,
            "Lfx/kotlin/functions/FunctionsKt;->buildText(Lkotlin/jvm/functions/Function1;)Ljava/lang/String;",
        );
        let append = mid(
            program,
            "Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;",
        );
        let sb_ty = class(program, "Ljava/lang/StringBuilder;");
        let string = class(program, "Ljava/lang/String;");
        let make = |own_this: bool| {
            let mut body = Body::default();
            let sb = body.add_local(LocalDecl::param(sb_ty.clone())).unwrap();
            let arg = if own_this {
                // `this` of the enclosing code: unqualified, it would rebind to the receiver.
                Expr::synth(ExprKind::This, string.clone())
            } else {
                Expr::lit(Literal::string("x"), string.clone())
            };
            let call = Expr::synth(
                ExprKind::Call {
                    recv: Some(Box::new(local(sb, sb_ty.clone()))),
                    target: InvokeTarget::Method(append),
                    kind: InvokeKind::Virtual,
                    type_args: Vec::new(),
                    args: vec![arg],
                },
                sb_ty.clone(),
            );
            let lam = lambda(vec![sb], vec![Stmt::Expr(call)], None, build);
            body.stmts.push(Stmt::Return(Some(static_call(
                build,
                vec![lam],
                string.clone(),
            ))));
            body
        };
        let params_of_lambda = |b: &Body| -> usize {
            let mut n = usize::MAX;
            let _ = dexrs_idioms::walk::for_each_expr(&b.stmts, &mut |e| {
                if let ExprKind::KLambda(kl) = &e.kind {
                    n = kl.params.len();
                }
            });
            n
        };
        let out = legalise_in(program, &plan, build, string.clone(), make(false));
        assert_eq!(params_of_lambda(&out), 0, "{:#?}", out.stmts);
        let out = legalise_in(program, &plan, build, string.clone(), make(true));
        assert_eq!(params_of_lambda(&out), 1, "{:#?}", out.stmts);
    });
}

// ---- specialise_local_generics (major #11) ----

#[test]
fn raw_local_collection_specialises_only_on_consistent_non_null_elements() {
    with_plan("collections", |program, plan| {
        let host = mid(
            program,
            "Lfx/kotlin/collections/CollectionsKt;->chains(Ljava/util/List;)Ljava/lang/String;",
        );
        let init = mid(program, "Ljava/util/ArrayList;-><init>()V");
        let add = mid(program, "Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z");
        let array_list = class(program, "Ljava/util/ArrayList;");
        let string = class(program, "Ljava/lang/String;");
        let make = |second: Option<Expr>| {
            let mut body = Body::default();
            let l = body.add_local(LocalDecl::var(array_list.clone())).unwrap();
            body.stmts.push(Stmt::Declare {
                local: l,
                init: Some(Expr::synth(
                    ExprKind::New {
                        ty: array_list.clone(),
                        ctor: Some(init),
                        outer: None,
                        args: Vec::new(),
                        body: None,
                    },
                    array_list.clone(),
                )),
            });
            let add_of = |x: Expr| {
                Stmt::Expr(Expr::synth(
                    ExprKind::Call {
                        recv: Some(Box::new(local(l, array_list.clone()))),
                        target: InvokeTarget::Method(add),
                        kind: InvokeKind::Virtual,
                        type_args: Vec::new(),
                        args: vec![x],
                    },
                    JType::BOOLEAN,
                ))
            };
            body.stmts
                .push(add_of(Expr::lit(Literal::string("a"), string.clone())));
            if let Some(x) = second {
                body.stmts.push(add_of(x));
            }
            body.stmts.push(Stmt::Return(Some(Expr::lit(
                Literal::string("x"),
                string.clone(),
            ))));
            (body, l)
        };
        let type_args_of = |b: &Body, l: LocalId| -> usize {
            b.stmts
                .iter()
                .find_map(|s| match s {
                    Stmt::Declare {
                        local,
                        init: Some(e),
                    } if *local == l => match &e.kind {
                        ExprKind::New {
                            ty: JType::Class { args, .. },
                            ..
                        } => Some(args.len()),
                        _ => None,
                    },
                    _ => None,
                })
                .unwrap_or(usize::MAX)
        };
        let (b, l) = make(None);
        let out = legalise_in(program, &plan, host, string.clone(), b);
        assert_eq!(type_args_of(&out, l), 1, "{:#?}", out.stmts);
        // `add(null)` would not compile against `ArrayList<String>`: stays raw.
        let (b, l) = make(Some(Expr::lit(Literal::Null, JType::Null)));
        let out = legalise_in(program, &plan, host, string.clone(), b);
        assert_eq!(type_args_of(&out, l), 0, "{:#?}", out.stmts);
    });
}
