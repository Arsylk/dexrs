//! Positive and negative tests for the K4f AST rules of `passes.rs` (review fix-k4f):
//! `!!` only at dereferences, exact helper inlining into lambdas and SAM forwarders, the d8
//! creator fold's "only casts and forwards" check, cast removal around suspend results,
//! generic suspend return retyping, and the continuation hide-reason reconciliation (charged
//! budget, fail closed) with the census judge's owner-tier rule.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::many_single_char_names
)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use dexrs_ast::{ClassAst, KNull, KType, MethodKind};
use dexrs_idioms::{Plan, PlanParts, UnitParts};
use dexrs_model::{AccessFlags, Role};
use dexrs_types::UnitSignatures;

use super::*;
use crate::plan::{CensusEntry, Construct, Instance, KotlinOptions, judge_unit, languages, plan};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/dex")
        .join(name)
}

fn libs() -> Vec<PathBuf> {
    [
        "/opt/github/jadx/jadx-cli/build/install/jadx/lib/kotlin-stdlib-2.4.21.jar",
        "/usr/share/kotlin/lib/kotlin-stdlib.jar",
        "/opt/github/jadx/jadx-cli/build/install/jadx/lib/kotlinx-coroutines-core-jvm-1.10.2.jar",
        "/usr/share/kotlin/lib/kotlinx-coroutines-core-jvm.jar",
    ]
    .iter()
    .map(PathBuf::from)
    .filter(|p| p.is_file())
    .collect()
}

/// Loads `kotlin-coroutinesx.dex`, plans it (one unit per class) and calls `f` with unit facts
/// for the first unit.
fn with_env(f: impl FnOnce(&Program<'_>, &UnitFacts<'_>, &KotlinPlanned)) {
    let path = fixture("kotlin-coroutinesx.dex");
    let artifact = dexrs_container::Artifact::open(&path).unwrap();
    let entries = artifact.dex_entries().unwrap();
    let mut program = Program::new();
    for entry in &entries {
        program
            .add_dex(&entry.to_string(), entry.open().unwrap(), Role::Primary)
            .unwrap();
    }
    program.finish().unwrap();
    program.build_xrefs();
    let program = &program;
    let lift = |m: MethodId| {
        let mut fuel = Fuel::new(2_000_000);
        dexrs_lift::lift_method(program, m, &mut fuel).ok()
    };
    let opts = KotlinOptions {
        libraries: libs(),
        ..KotlinOptions::default()
    };
    let mut fuel = Fuel::new(opts.budgets.plan);
    let kp = plan(program, &opts, &lift, &mut fuel);
    let units: Vec<UnitParts> = program
        .classes()
        .map(|c| UnitParts {
            top: c.id,
            classes: vec![c.id],
        })
        .collect();
    let base = Plan::new(
        program,
        PlanParts {
            units,
            ..PlanParts::default()
        },
    )
    .unwrap();
    let ku = languages(&kp, program, base.units(), None, &lift, &mut fuel);
    let planned = Arc::new(KotlinPlanned {
        program: kp,
        units: ku,
    });
    let full = base.with_kotlin(Arc::clone(&planned) as Arc<dyn dexrs_idioms::KotlinPlan>);
    let sigs = UnitSignatures::default();
    let facts = UnitFacts {
        program,
        plan: &full,
        sigs: &sigs,
        methods: &[],
        lift_other: &lift,
        unit: dexrs_idioms::UnitId(0),
    };
    f(program, &facts, &planned);
}

/// A program method whose return descriptor satisfies `ret`.
fn method_returning(program: &Program<'_>, ret: impl Fn(&str) -> bool) -> MethodId {
    let s = program.symbols();
    program
        .classes()
        .flat_map(|c| c.methods.iter())
        .map(|m| m.id)
        .find(|&m| ret(s.type_desc(s.proto(s.method(m).proto).ret)))
        .expect("method with the wanted return type")
}

fn obj(program: &Program<'_>) -> JType {
    JType::class(program.object_type())
}

fn local(l: LocalId, ty: JType) -> Expr {
    Expr::local(l, ty)
}

fn scall(m: MethodId, args: Vec<Expr>) -> Expr {
    Expr::synth(
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            type_args: Vec::new(),
            args,
        },
        JType::VOID,
    )
}

fn cast(ty: JType, e: Expr) -> Expr {
    Expr::synth(
        ExprKind::Cast {
            ty: ty.clone(),
            e: Box::new(e),
        },
        ty,
    )
}

fn decl(l: LocalId, init: Expr) -> Stmt {
    Stmt::Declare {
        local: l,
        init: Some(init),
    }
}

/// Counts the calls to `m` in `stmts` (and in a trailing `value`).
fn count_calls(stmts: &[Stmt], value: Option<&Expr>, m: MethodId) -> usize {
    fn in_expr(e: &Expr, m: MethodId) -> usize {
        let own = usize::from(matches!(
            &e.kind,
            ExprKind::Call { target: InvokeTarget::Method(t), .. } if *t == m
        ));
        let mut n = own;
        e.for_each_child(|c| n += in_expr(c, m));
        e.for_each_block(|b| n += count_calls(&b.stmts, b.value.as_deref(), m));
        n
    }
    let mut n = value.map_or(0, |v| in_expr(v, m));
    for s in stmts {
        s.for_each_expr(|e| n += in_expr(e, m));
        for list in s.child_lists() {
            n += count_calls(list, None, m);
        }
    }
    n
}

fn count_not_null(stmts: &[Stmt]) -> usize {
    fn in_expr(e: &Expr) -> usize {
        let mut n = usize::from(matches!(e.kind, ExprKind::NotNull(_)));
        e.for_each_child(|c| n += in_expr(c));
        n
    }
    let mut n = 0;
    for s in stmts {
        s.for_each_expr(|e| n += in_expr(e));
        for list in s.child_lists() {
            n += count_not_null(list);
        }
    }
    n
}

/// A static helper `O(p0, .., pn-1)` whose body calls `sink(p_i)` for each parameter, or
/// first assigns `p0 = 7` when `writes_p0`.
fn helper(id: MethodId, n: usize, ty: &JType, sink: MethodId, writes_p0: bool) -> MethodAst {
    let mut h = MethodAst::new(id, MethodKind::Static, AccessFlags(0x1A), JType::VOID);
    let mut ps = Vec::new();
    for _ in 0..n {
        let l = h.body.add_local(LocalDecl::var(ty.clone())).unwrap();
        h.body.local_mut(l).unwrap().role = LocalRole::Param;
        h.params.push(dexrs_ast::JParam {
            local: l,
            annotations: Vec::new(),
        });
        ps.push(l);
    }
    if writes_p0 {
        h.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(local(ps[0], ty.clone())),
                op: None,
                value: Box::new(Expr::lit(Literal::Null, JType::Null)),
            },
            ty.clone(),
        )));
    }
    for &p in &ps {
        h.body
            .stmts
            .push(Stmt::Expr(scall(sink, vec![local(p, ty.clone())])));
    }
    h
}

fn klambda(params: &[LocalId], stmts: Vec<Stmt>) -> KLambda {
    KLambda {
        params: params
            .iter()
            .map(|&local| LambdaParam {
                local,
                typed: false,
                it: false,
            })
            .collect(),
        body: KBlock { stmts, value: None },
        suspend: false,
        composable: false,
        receiver: None,
        sam_ctor: None,
        origin: LambdaOrigin::Impl(MethodId(0)),
    }
}

#[test]
fn nullability_bang_only_at_dereferences() {
    with_env(|program, facts, planned| {
        let string = JType::class(program.symbols().lookup_type("Ljava/lang/String;").unwrap());
        let mut locals = vec![LocalDecl::var(string.clone())];
        locals[0].kotlin = Some(KLocal {
            ty: KType::nullable(string.clone()),
            null: KNull::Nullable,
            explicit_type: false,
        });
        let x = LocalId::from_index(0).unwrap();
        let m = MethodId(1);
        let deref = Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(local(x, string.clone()))),
                target: InvokeTarget::Method(m),
                kind: InvokeKind::Virtual,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            JType::INT,
        );
        // Positive: a call receiver and a `throw` operand get `!!`.
        let mut stmts = vec![Stmt::Expr(deref), Stmt::Throw(local(x, string.clone()))];
        let mut fuel = Fuel::new(100_000);
        assert!(tighten_suspend_body_nullability(
            None, &mut stmts, &locals, None, facts, planned, &mut fuel
        ));
        assert_eq!(count_not_null(&stmts), 2);
        // Negative: an argument, a cast, a field store and a return are not dereferences.
        let mut stmts = vec![
            Stmt::Expr(scall(m, vec![local(x, string.clone())])),
            Stmt::Expr(cast(obj(program), local(x, string.clone()))),
            // A cast of a provably non-null value is not wrapped either (`(this as T?)!!` was).
            Stmt::Expr(cast(
                string.clone(),
                Expr::synth(ExprKind::This, obj(program)),
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::synth(
                        ExprKind::Field {
                            obj: None,
                            field: FieldId(0),
                        },
                        string.clone(),
                    )),
                    op: None,
                    value: Box::new(local(x, string.clone())),
                },
                string.clone(),
            )),
            Stmt::Return(Some(local(x, string))),
        ];
        assert!(!tighten_suspend_body_nullability(
            None, &mut stmts, &locals, None, facts, planned, &mut fuel
        ));
        assert_eq!(count_not_null(&stmts), 0);
    });
}

#[test]
fn helper_inlining_keeps_definitions_order_and_single_evaluation() {
    with_env(|program, facts, planned| {
        let void_m = method_returning(program, |d| d == "V");
        let ref_m = method_returning(program, |d| d == "Ljava/lang/Object;");
        let (sink, next, f, g) = (MethodId(2), MethodId(3), MethodId(4), MethodId(5));
        let o = obj(program);
        let fwd = BTreeMap::new();
        let run = |h: MethodAst, n_locals: usize, mk: &dyn Fn(&[LocalId]) -> KLambda| {
            let mut body = Body::default();
            let ls: Vec<LocalId> = (0..n_locals)
                .map(|_| body.add_local(LocalDecl::var(obj(program))).unwrap())
                .collect();
            let mut kl = mk(&ls);
            let mut helpers = BTreeMap::new();
            let hid = h.id;
            helpers.insert(hid, h);
            let ok = try_inline_helper_into_klambda(
                &mut kl, &mut body, &helpers, &fwd, None, facts, planned,
            );
            (ok, kl, body, ls)
        };

        // Positive: `{ p -> O(p) }` inlines with `p` as the helper's parameter.
        let (ok, kl, _, ls) = run(helper(void_m, 1, &o, sink, false), 1, &|ls| {
            klambda(
                &[ls[0]],
                vec![Stmt::Expr(scall(void_m, vec![local(ls[0], obj(program))]))],
            )
        });
        assert!(ok);
        assert_eq!(count_calls(&kl.body.stmts, None, void_m), 0);
        assert_eq!(count_calls(&kl.body.stmts, None, sink), 1);
        assert!(matches!(&kl.body.stmts[0], Stmt::Expr(e)
            if matches!(&e.kind, ExprKind::Call { args, .. } if args[0].kind == ExprKind::Local(ls[0]))));

        // (1) `val t = next(); O(t, t)`: `next()` stays a single `Declare`, evaluated once.
        let (ok, kl, _, ls) = run(helper(void_m, 2, &o, sink, false), 1, &|ls| {
            klambda(
                &[],
                vec![
                    decl(ls[0], scall(next, Vec::new())),
                    Stmt::Expr(scall(
                        void_m,
                        vec![local(ls[0], obj(program)), local(ls[0], obj(program))],
                    )),
                ],
            )
        });
        assert!(ok);
        assert_eq!(count_calls(&kl.body.stmts, None, next), 1);
        assert!(matches!(&kl.body.stmts[0], Stmt::Declare { local, .. } if *local == ls[0]));

        // (2) `val a = f(); val b = g(); O(b, a)`: `f()` still runs before `g()`.
        let (ok, kl, _, ls) = run(helper(void_m, 2, &o, sink, false), 2, &|ls| {
            klambda(
                &[],
                vec![
                    decl(ls[0], scall(f, Vec::new())),
                    decl(ls[1], scall(g, Vec::new())),
                    Stmt::Expr(scall(
                        void_m,
                        vec![local(ls[1], obj(program)), local(ls[0], obj(program))],
                    )),
                ],
            )
        });
        assert!(ok);
        assert!(matches!(&kl.body.stmts[0], Stmt::Declare { local, .. } if *local == ls[0]));
        assert!(matches!(&kl.body.stmts[1], Stmt::Declare { local, .. } if *local == ls[1]));

        // (3) `val u = log(); O(p)`: the unused definition (a call) is kept.
        let (ok, kl, _, _) = run(helper(void_m, 1, &o, sink, false), 2, &|ls| {
            klambda(
                &[ls[1]],
                vec![
                    decl(ls[0], scall(next, Vec::new())),
                    Stmt::Expr(scall(void_m, vec![local(ls[1], obj(program))])),
                ],
            )
        });
        assert!(ok);
        assert_eq!(count_calls(&kl.body.stmts, None, next), 1);

        // (4) `O(Config.flag)`: a static field read is bound to a temporary before the body,
        // not re-read at each use of the parameter.
        let field = Expr::synth(
            ExprKind::Field {
                obj: None,
                field: FieldId(3),
            },
            obj(program),
        );
        let (ok, kl, _, _) = run(helper(void_m, 1, &o, sink, false), 0, &|_| {
            klambda(&[], vec![Stmt::Expr(scall(void_m, vec![field.clone()]))])
        });
        assert!(ok);
        assert!(matches!(&kl.body.stmts[0], Stmt::Declare { init: Some(e), .. } if *e == field));
        assert_eq!(kl.body.stmts.len(), 2);

        // (5) `{ p -> O(p as T, p as T) }`: no parameter mapping; both casts bound in order
        // at the call, and `p` keeps its type.
        let t = JType::class(program.symbols().lookup_type("Ljava/lang/String;").unwrap());
        let (ok, kl, body, ls) = run(helper(void_m, 2, &t, sink, false), 1, &|ls| {
            klambda(
                &[ls[0]],
                vec![Stmt::Expr(scall(
                    void_m,
                    vec![
                        cast(t.clone(), local(ls[0], obj(program))),
                        cast(t.clone(), local(ls[0], obj(program))),
                    ],
                ))],
            )
        });
        assert!(ok);
        assert!(
            matches!(&kl.body.stmts[0], Stmt::Declare { init: Some(e), .. } if matches!(e.kind, ExprKind::Cast { .. }))
        );
        assert!(
            matches!(&kl.body.stmts[1], Stmt::Declare { init: Some(e), .. } if matches!(e.kind, ExprKind::Cast { .. }))
        );
        assert_eq!(body.local(ls[0]).unwrap().ty, obj(program));

        // (6) A helper that writes its parameter gets a temporary even for a local argument.
        let (ok, kl, _, ls) = run(helper(void_m, 1, &o, sink, true), 1, &|ls| {
            klambda(
                &[],
                vec![Stmt::Expr(scall(void_m, vec![local(ls[0], obj(program))]))],
            )
        });
        assert!(ok);
        assert!(
            matches!(&kl.body.stmts[0], Stmt::Declare { init: Some(e), .. }
            if e.kind == ExprKind::Local(ls[0]))
        );

        // Negative: a discarded call to a value-returning helper is refused (its returns
        // would become the lambda's value).
        let (ok, kl, _, _) = run(helper(ref_m, 1, &o, sink, false), 1, &|ls| {
            klambda(
                &[ls[0]],
                vec![Stmt::Expr(scall(ref_m, vec![local(ls[0], obj(program))]))],
            )
        });
        assert!(!ok);
        assert_eq!(count_calls(&kl.body.stmts, None, ref_m), 1);

        // Negative: the same discarded-value rule for a SAM method forwarder.
        let mut m = MethodAst::new(
            MethodId(9),
            MethodKind::Instance,
            AccessFlags(0x1),
            JType::VOID,
        );
        m.body.stmts.push(Stmt::Expr(scall(
            ref_m,
            vec![Expr::lit(Literal::Null, JType::Null)],
        )));
        let mut helpers = BTreeMap::new();
        helpers.insert(ref_m, helper(ref_m, 1, &o, sink, false));
        let mut fuel = Fuel::new(1_000);
        assert!(!inline_helper_into_method_forwarder(
            &mut m, &helpers, &fwd, facts, planned, &mut fuel
        ));
        // Positive: a void helper behind a forwarder keeps the forwarder's definitions.
        let mut m = MethodAst::new(
            MethodId(9),
            MethodKind::Instance,
            AccessFlags(0x1),
            JType::VOID,
        );
        let u = m.body.add_local(LocalDecl::var(obj(program))).unwrap();
        m.body.stmts.push(decl(u, scall(next, Vec::new())));
        m.body
            .stmts
            .push(Stmt::Expr(scall(void_m, vec![local(u, obj(program))])));
        let mut helpers = BTreeMap::new();
        helpers.insert(void_m, helper(void_m, 1, &o, sink, false));
        assert!(inline_helper_into_method_forwarder(
            &mut m, &helpers, &fwd, facts, planned, &mut fuel
        ));
        assert_eq!(count_calls(&m.body.stmts, None, next), 1);
        assert_eq!(count_calls(&m.body.stmts, None, void_m), 0);
    });
}

#[test]
fn d8_creator_fold_requires_only_casts_and_forwards() {
    with_env(|program, facts, planned| {
        let void_m = method_returning(program, |d| d == "V");
        let t = JType::class(program.symbols().lookup_type("Ljava/lang/String;").unwrap());
        let o = obj(program);
        let cap = FieldId(5);
        let field_to_param: BTreeMap<FieldId, usize> = [(cap, 0)].into_iter().collect();
        let fwd = BTreeMap::new();
        let h = helper(void_m, 3, &t, MethodId(2), false);
        let sam = |stmts: &dyn Fn(&[LocalId]) -> Vec<Stmt>| {
            let mut m = MethodAst::new(
                MethodId(8),
                MethodKind::Instance,
                AccessFlags(0x11),
                JType::VOID,
            );
            let ps: Vec<LocalId> = (0..2)
                .map(|_| {
                    let l = m.body.add_local(LocalDecl::var(obj(program))).unwrap();
                    m.body.local_mut(l).unwrap().role = LocalRole::Param;
                    m.params.push(dexrs_ast::JParam {
                        local: l,
                        annotations: Vec::new(),
                    });
                    l
                })
                .collect();
            m.body.stmts = stmts(&ps);
            m
        };
        let this_cap = || {
            Expr::synth(
                ExprKind::Field {
                    obj: Some(Box::new(Expr::synth(ExprKind::This, o.clone()))),
                    field: cap,
                },
                o.clone(),
            )
        };
        let analyse = |m: &MethodAst| {
            d8_forward_arg_srcs(m, &h, void_m, &fwd, &field_to_param, facts, planned)
        };
        // Positive: `O((T) this.cap, (T) p0, (T) p1)`.
        let ok = sam(&|ps| {
            vec![Stmt::Expr(scall(
                void_m,
                vec![
                    cast(t.clone(), this_cap()),
                    cast(t.clone(), local(ps[0], o.clone())),
                    cast(t.clone(), local(ps[1], o.clone())),
                ],
            ))]
        });
        assert_eq!(
            analyse(&ok).map(|(s, _)| s),
            Some(vec![ArgSrc::Capture(0), ArgSrc::Param(0), ArgSrc::Param(1)])
        );
        // Negative: a definition before the call that no argument reads (an effect).
        let extra = sam(&|ps| {
            let mut v = vec![decl(ps[0], scall(MethodId(3), Vec::new()))];
            v.push(Stmt::Expr(scall(
                void_m,
                vec![this_cap(), local(ps[1], o.clone()), local(ps[1], o.clone())],
            )));
            v
        });
        assert!(analyse(&extra).is_none());
        // Negative: parameters converted out of order (the bridge casts in parameter order).
        let reordered = sam(&|ps| {
            vec![Stmt::Expr(scall(
                void_m,
                vec![
                    this_cap(),
                    cast(t.clone(), local(ps[1], o.clone())),
                    cast(t.clone(), local(ps[0], o.clone())),
                ],
            ))]
        });
        assert!(analyse(&reordered).is_none());
        // Negative: a cast to another type than the helper parameter's.
        let other_cast = sam(&|ps| {
            vec![Stmt::Expr(scall(
                void_m,
                vec![
                    this_cap(),
                    cast(o.clone(), local(ps[0], o.clone())),
                    cast(t.clone(), local(ps[1], o.clone())),
                ],
            ))]
        });
        assert!(analyse(&other_cast).is_none());
    });
}

#[test]
fn suspend_result_cast_removal_and_generic_return_retyping() {
    with_env(|program, _facts, planned| {
        let s = program.symbols();
        let string_ty = s.lookup_type("Ljava/lang/String;").unwrap();
        let app_ty = program
            .classes()
            .map(|c| c.ty)
            .find(|&t| s.type_desc(t).starts_with("Lfx/"))
            .unwrap();
        let mk = |writes: usize, cast_to: TypeId| {
            let mut locals = vec![LocalDecl::var(obj(program))];
            locals[0].kotlin = None;
            let v = LocalId::from_index(0).unwrap();
            let kcall = Expr::synth(
                ExprKind::KCall(Box::new(KCall {
                    recv: None,
                    target: MethodId(1),
                    kind: InvokeKind::Static,
                    args: Vec::new(),
                    suspend: true,
                    composable: false,
                    default: None,
                })),
                JType::class(string_ty),
            );
            let mut stmts = vec![decl(v, kcall)];
            for _ in 1..writes {
                stmts.push(Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(local(v, obj(program))),
                        op: None,
                        value: Box::new(Expr::lit(Literal::Null, JType::Null)),
                    },
                    obj(program),
                )));
            }
            stmts.push(Stmt::Return(Some(cast(
                JType::class(cast_to),
                local(v, obj(program)),
            ))));
            (stmts, locals)
        };
        let has_cast = |stmts: &[Stmt]| matches!(stmts.last(), Some(Stmt::Return(Some(e))) if matches!(e.kind, ExprKind::Cast { .. }));
        // Positive: single-assigned suspend result, cast to a supertype: cast removed.
        let (mut stmts, mut locals) = mk(1, program.object_type());
        assert!(retype_ref_suspend_result_locals(
            &mut stmts,
            &mut locals,
            program
        ));
        assert!(!has_cast(&stmts));
        assert_eq!(locals[0].ty, JType::class(string_ty));
        // Negative: assigned twice: untouched.
        let (mut stmts, mut locals) = mk(2, program.object_type());
        let _ = retype_ref_suspend_result_locals(&mut stmts, &mut locals, program);
        assert!(has_cast(&stmts));
        assert_eq!(locals[0].ty, obj(program));
        // Negative: a cast to a type the result is not known to extend stays.
        let (mut stmts, mut locals) = mk(1, app_ty);
        let _ = retype_ref_suspend_result_locals(&mut stmts, &mut locals, program);
        assert!(has_cast(&stmts));

        // Generic return retyping: `return coroutineScope { .. }` (return type `R`) takes the
        // function's return type; a concrete-returning callee (`delay`, `Unit`) does not.
        let kp = &planned.program;
        let find = |class: &str, name: &str| {
            let ty = s.lookup_type(class)?;
            program
                .class(ty)?
                .methods
                .iter()
                .map(|m| m.id)
                .find(|&m| s.get_string(s.method(m).name) == Some(name))
        };
        let ret = |m: MethodId| {
            Stmt::Return(Some(Expr::synth(
                ExprKind::KCall(Box::new(KCall {
                    recv: None,
                    target: m,
                    kind: InvokeKind::Static,
                    args: Vec::new(),
                    suspend: true,
                    composable: false,
                    default: None,
                })),
                obj(program),
            )))
        };
        let ret_ty = |stmts: &[Stmt]| match stmts.first() {
            Some(Stmt::Return(Some(e))) => e.ty.clone(),
            _ => panic!("return"),
        };
        let scope = find("Lkotlinx/coroutines/CoroutineScopeKt;", "coroutineScope")
            .or_else(|| s.lookup_method_desc("Lkotlinx/coroutines/CoroutineScopeKt;->coroutineScope(Lkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;"))
            .expect("coroutineScope referenced by the fixture");
        let mut stmts = vec![ret(scope)];
        specialize_generic_suspend_returns(&mut stmts, &JType::class(string_ty), program, kp, 0);
        assert_eq!(ret_ty(&stmts), JType::class(string_ty));
        let delay = find("Lkotlinx/coroutines/DelayKt;", "delay")
            .or_else(|| s.lookup_method_desc("Lkotlinx/coroutines/DelayKt;->delay(JLkotlin/coroutines/Continuation;)Ljava/lang/Object;"))
            .expect("delay referenced");
        let mut stmts = vec![ret(delay)];
        specialize_generic_suspend_returns(&mut stmts, &JType::class(string_ty), program, kp, 0);
        assert_eq!(ret_ty(&stmts), obj(program));
    });
}

#[test]
fn charged_sub_budgets_and_fail_closed_hide_reasons() {
    // `run_charged`: the spend is deducted from the caller's fuel; a miss reports `false`.
    let mut fuel = Fuel::new(1_000);
    assert!(run_charged(&mut fuel, 500, |f| {
        f.consume(100).unwrap();
    }));
    assert_eq!(fuel.remaining(), 900);
    assert!(!run_charged(&mut fuel, 50, |f| {
        let _ = f.consume(100);
    }));
    assert_eq!(fuel.remaining(), 850);

    with_env(|program, facts, planned| {
        let kp = &planned.program;
        let (cont, owner) = program
            .classes()
            .find_map(|c| {
                let mc = kp.facts().machine(c.id)?;
                (mc.kind.is_continuation()).then_some((c.id, mc.owner_function?))
            })
            .expect("a continuation class with an owner");
        let cont_ty = program.get_class_by_id(cont).map(|c| c.ty).unwrap();
        let unit_with = |owner_ast: Option<MethodAst>| {
            let mut cls = ClassAst::new(cont, cont_ty, AccessFlags(0x11));
            cls.hidden = Some(HiddenReason::new(HideKind::Kotlin(
                KotlinHide::Continuation { function: owner },
            )));
            let mut classes = vec![cls];
            if let Some(m) = owner_ast {
                let owner_ty = program.symbols().method(owner).class;
                let owner_cid = program.class_id(owner_ty).unwrap();
                let mut oc = ClassAst::new(owner_cid, owner_ty, AccessFlags(0x11));
                oc.members.push(MemberAst::Method(m));
                classes.push(oc);
            }
            UnitAst::new(cont, classes)
        };
        let is_cont = |u: &UnitAst| {
            u.class(cont)
                .and_then(|c| c.hidden.as_ref())
                .is_some_and(|h| matches!(h.why, HideKind::Kotlin(KotlinHide::Continuation { .. })))
        };
        // Fail closed: no budget left -> treated as a fallback owner (not rewritten).
        let mut unit = unit_with(None);
        let mut fuel = Fuel::new(0);
        sync_continuation_hide_reasons(&mut unit, facts, kp, &mut fuel);
        assert!(!is_cont(&unit));
        // An owner missing from the unit fails too, with a budget.
        let mut unit = unit_with(None);
        let mut fuel = Fuel::new(5_000_000);
        sync_continuation_hide_reasons(&mut unit, facts, kp, &mut fuel);
        assert!(!is_cont(&unit));
        assert!(fuel.remaining() < 5_000_000, "work is charged");

        // Census judge: `machine.continuation` is rewritten only while the owner prints at
        // Tier 1/2.
        let unit = unit_with(None);
        let entries = [CensusEntry {
            construct: Construct::MachineContinuation,
            instance: Instance::Class(cont),
        }];
        let rt = kp.runtime();
        let judged = |fallback: bool| {
            judge_unit(
                &entries,
                &unit,
                rt,
                None,
                true,
                true,
                crate::cx::OwnerSet::default(),
                &|m| fallback && m == owner,
            )
        };
        let slot = |j: &crate::plan::JudgedCensus| {
            let c = j.get(Construct::MachineContinuation);
            Some((c.rewritten, c.kotlin_not_rewritten))
        };
        assert_eq!(slot(&judged(false)), Some((1, 0)));
        assert_eq!(slot(&judged(true)), Some((0, 1)));
    });
}
