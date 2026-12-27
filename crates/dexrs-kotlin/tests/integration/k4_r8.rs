//! Positive and negative integration tests for Phase 4 stage K4 — R8 inversions
//! (`docs/KOTLIN.md` §4.15):
//! 1. `MERGED_CONTINUATION` ("merged continuation")
//! 2. `OUTLINE` ("outline")
//! 3. `ENUM_UNBOXING` ("enum unboxing")
//! 4. `INLINED_ACCESSOR` ("inlined accessor")
//!
//! Includes synthetic R8 DEX fixtures, real `.r8`/`.r8o` fixture verification, and ground-truth
//! `kotlinc 2.4.21` compilation checks via `dexrs_testkit::ktcheck` serve mode.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::too_many_lines,
    reason = "integration tests assert directly on AST, plan, and kotlinc outputs"
)]

use super::common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use dexrs_ast::{
    AliasTable, Body, Case, CaseLabel, ClassAst, ConcatMode, Expr, ExprKind, FieldAst, GroupId,
    HideKind, JBinOp, JParam, JType, JvmDefaultMode, KClassKind, KFlags, KLog, KModifiers, KParam,
    KType, KotlinClassDecl, KotlinFunDecl, KotlinHide, KotlinUnit, Literal, LocalDecl, LocalId,
    MemberAst, MethodAst, MethodKind, NameEnv, PrintContext, PrintOptions, PropRef, PropertyAst,
    Stmt, UnitAst, print_kotlin, verify_kotlin_method,
};
use dexrs_idioms::{Pass, Plan, PlanParts, UnitFacts, UnitId, UnitParts};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_kotlin::{KotlinBudgets, KotlinOptions, KotlinPlanned, languages, passes, plan};
use dexrs_model::{AccessFlags, ClassId, FieldId, MethodId, Program, TypeId};
use dexrs_testkit::{JsonValue, Ktcheck, ktcheck_or_skip};
use dexrs_types::UnitSignatures;

use common::plan_util;

fn data_dex(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/k4_r8")
        .join(name)
}

fn fixture_dex(name: &str) -> PathBuf {
    plan_util::fixtures_dir().join("dex").join(name)
}

fn pass_by_name(name: &str) -> &'static dyn Pass {
    passes()
        .iter()
        .find(|r| r.name() == name)
        .unwrap_or_else(|| panic!("missing Kotlin pass `{name}`"))
        .pass()
}

fn with_planned_dex(path: &Path, f: impl FnOnce(&Program<'_>, &Plan, &KotlinPlanned)) {
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: Vec::new(),
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    plan_util::with_program(path, |program| {
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let base_plan = plan_util::build_units(program);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);
        let planned = Arc::new(KotlinPlanned {
            program: kp,
            units: ku,
        });
        let full_plan =
            base_plan.with_kotlin(Arc::clone(&planned) as Arc<dyn dexrs_idioms::KotlinPlan>);
        f(program, &full_plan, &planned);
    });
}

fn run_r8_pass(
    program: &Program<'_>,
    full_plan: &Plan,
    unit_id: UnitId,
    unit: &mut UnitAst,
    pass_name: &str,
) -> bool {
    let sigs = UnitSignatures::default();
    let lift = |m| plan_util::lift_method(program, m);
    let facts = UnitFacts {
        program,
        plan: full_plan,
        sigs: &sigs,
        methods: &[],
        lift_other: &lift,
        unit: unit_id,
    };
    let mut fuel = Fuel::new(2_000_000);
    pass_by_name(pass_name).run(unit, &facts, &mut fuel)
}

fn lookup_class(program: &Program<'_>, desc: &str) -> (ClassId, TypeId) {
    let ty = program
        .symbols()
        .lookup_type(desc)
        .unwrap_or_else(|| panic!("type {desc} not found"));
    let cid = program
        .class_id(ty)
        .unwrap_or_else(|| panic!("class {desc} not defined"));
    (cid, ty)
}

fn lookup_method(program: &Program<'_>, desc: &str) -> MethodId {
    program
        .symbols()
        .lookup_method_desc(desc)
        .unwrap_or_else(|| panic!("method {desc} not found"))
}

fn lookup_field(program: &Program<'_>, class_desc: &str, name: &str) -> FieldId {
    let (cid, _) = lookup_class(program, class_desc);
    let def = program.get_class_by_id(cid).unwrap();
    let s = program.symbols();
    def.fields
        .iter()
        .find(|f| {
            s.get_field(f.id)
                .and_then(|fs| s.get_string(fs.name))
                .is_some_and(|n| n == name)
        })
        .unwrap_or_else(|| panic!("field {class_desc}->{name} not found"))
        .id
}

fn kotlin_unit_ast(top: ClassId, classes: Vec<ClassAst>) -> UnitAst {
    let mut unit = UnitAst::new(top, classes);
    unit.kotlin = Some(KotlinUnit {
        group: GroupId(0),
        facade: None,
        module: "test".into(),
        jvm_default: JvmDefaultMode::Enable,
        concat: ConcatMode::Indy,
    });
    unit
}

fn mk_method(
    id: MethodId,
    access: AccessFlags,
    ret: JType,
    params: Vec<JParam>,
    body: Body,
) -> MethodAst {
    let kind = if access.is_static() {
        MethodKind::Static
    } else {
        MethodKind::Instance
    };
    let mut m = MethodAst::new(id, kind, access, ret);
    m.params = params;
    m.body = body;
    m
}

fn jparam(local: LocalId) -> JParam {
    JParam {
        local,
        annotations: Vec::new(),
    }
}

struct ScratchDir(PathBuf);

impl ScratchDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("dexrs-k4r8-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ktcheck_compile_kotlin(tool: &Ktcheck, tag: &str, files: &[(&str, &str)]) {
    let scratch = ScratchDir::new(tag);
    let src_dir = scratch.path().join("src");
    let out_dir = scratch.path().join("out");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&out_dir).unwrap();
    let mut srcs = Vec::new();
    for (name, content) in files {
        let p = src_dir.join(name);
        std::fs::write(&p, content).unwrap();
        srcs.push(JsonValue::str(&p.display().to_string()));
    }
    let stdlib = tool.kotlin().home.join("lib").join("kotlin-stdlib.jar");
    let input = JsonValue::object([
        ("sources", JsonValue::Array(srcs)),
        (
            "classpath",
            JsonValue::Array(vec![JsonValue::str(&stdlib.display().to_string())]),
        ),
        ("flags", JsonValue::strs(["-nowarn"])),
        ("output", JsonValue::str(&out_dir.display().to_string())),
    ]);
    let resp = tool.run("compile", &input).expect("ktcheck compile");
    let ok = resp
        .get("success")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    assert!(
        ok,
        "kotlinc rejected generated Kotlin for {tag}:\nfiles:\n{}\nresponse: {resp:?}",
        files
            .iter()
            .map(|(n, c)| format!("--- {n} ---\n{c}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

// ============================================================================
// Row 1: MERGED_CONTINUATION ("merged continuation")
// ============================================================================

#[test]
fn merged_continuation_hides_when_all_sharing_functions_inverted_and_refuses_otherwise() {
    let dex = data_dex("r8_merged_cont.dex");
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: Vec::new(),
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    plan_util::with_program(&dex, |program| {
        let (host_cid, host_ty) = lookup_class(program, "Lfx/r8test/MergedHost;");
        let (cont_cid, cont_ty) = lookup_class(program, "Lfx/r8test/MergedCont;");
        let (bad_cid, bad_ty) = lookup_class(program, "Lfx/r8test/NonConstMergedCont;");
        let f1_id = lookup_method(
            program,
            "Lfx/r8test/MergedHost;->f1(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        );
        let f2_id = lookup_method(
            program,
            "Lfx/r8test/MergedHost;->f2(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        );
        let obj_ty = program.symbols().lookup_type("Ljava/lang/Object;").unwrap();

        // Group MergedHost with its merged continuations in one unit (matching `dexrs-decompile`'s
        // synthetic-class unit grouping).
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let mut units = vec![UnitParts {
            top: host_cid,
            classes: vec![host_cid, cont_cid, bad_cid],
        }];
        for c in program.classes() {
            if c.id != host_cid && c.id != cont_cid && c.id != bad_cid {
                units.push(UnitParts {
                    top: c.id,
                    classes: vec![c.id],
                });
            }
        }
        let base_plan = Plan::new(
            program,
            PlanParts {
                units,
                ..PlanParts::default()
            },
        )
        .unwrap();
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);
        let planned = Arc::new(KotlinPlanned {
            program: kp,
            units: ku,
        });
        let full_plan =
            base_plan.with_kotlin(Arc::clone(&planned) as Arc<dyn dexrs_idioms::KotlinPlan>);
        let uid = full_plan.unit_of(host_cid).unwrap();
        let full_plan = &full_plan;

        let make_suspend_fn = |id: MethodId, name: &str, inverted: bool, keeps_ref: bool| {
            let mut m = mk_method(
                id,
                AccessFlags::PUBLIC | AccessFlags::STATIC,
                JType::class(obj_ty),
                Vec::new(),
                Body {
                    stmts: if keeps_ref {
                        vec![Stmt::Return(Some(Expr::synth(
                            ExprKind::ClassLit(JType::class(cont_ty)),
                            JType::class(obj_ty),
                        )))]
                    } else {
                        vec![Stmt::Return(Some(Expr::lit(Literal::Null, JType::Null)))]
                    },
                    locals: Vec::new(),
                },
            );
            if inverted {
                let mut mods = KModifiers::PUBLIC_FINAL;
                mods.flags = KFlags::SUSPEND;
                m.kotlin = Some(Box::new(KotlinFunDecl {
                    name: name.into(),
                    modifiers: mods,
                    type_params: Vec::new(),
                    receiver: None,
                    receiver_local: None,
                    params: Vec::new(),
                    ret: KType::nullable(JType::class(obj_ty)),
                }));
            }
            m
        };

        // Negative 1: only f1 inverted, f2 NOT inverted -> must refuse and keep MergedCont visible.
        {
            let mut host =
                ClassAst::new(host_cid, host_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            host.members
                .push(MemberAst::Method(make_suspend_fn(f1_id, "f1", true, false)));
            host.members.push(MemberAst::Method(make_suspend_fn(
                f2_id, "f2", false, false,
            )));
            let cont = ClassAst::new(cont_cid, cont_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            let mut unit = kotlin_unit_ast(host_cid, vec![host, cont]);

            let changed = run_r8_pass(program, full_plan, uid, &mut unit, "merged continuation");
            assert!(!changed, "must refuse when f2 is not inverted");
            let c = unit.class(cont_cid).unwrap();
            assert!(c.hidden.is_none());
            assert!(
                c.kotlin_log.iter().any(|(p, k)| *p == "merged continuation"
                    && matches!(k, KLog::Refused(r) if r.contains("not inverted"))),
                "expected refusal log, got {:?}",
                c.kotlin_log
            );
        }

        // Negative 2: both inverted, but printed code still references MergedCont -> must refuse.
        {
            let mut host =
                ClassAst::new(host_cid, host_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            host.members
                .push(MemberAst::Method(make_suspend_fn(f1_id, "f1", true, true)));
            host.members
                .push(MemberAst::Method(make_suspend_fn(f2_id, "f2", true, false)));
            let cont = ClassAst::new(cont_cid, cont_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            let mut unit = kotlin_unit_ast(host_cid, vec![host, cont]);

            let changed = run_r8_pass(program, full_plan, uid, &mut unit, "merged continuation");
            assert!(!changed, "must refuse when printed refs remain");
            assert!(unit.class(cont_cid).unwrap().hidden.is_none());
        }

        // Negative 3: NonConstMergedCont has a creation passing a non-constant parameter id -> must refuse.
        {
            let mut host =
                ClassAst::new(host_cid, host_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            host.members
                .push(MemberAst::Method(make_suspend_fn(f1_id, "f1", true, false)));
            host.members
                .push(MemberAst::Method(make_suspend_fn(f2_id, "f2", true, false)));
            let bad = ClassAst::new(bad_cid, bad_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            let mut unit = kotlin_unit_ast(host_cid, vec![host, bad]);

            let changed = run_r8_pass(program, full_plan, uid, &mut unit, "merged continuation");
            assert!(!changed, "must refuse non-constant class id");
            let c = unit.class(bad_cid).unwrap();
            assert!(c.hidden.is_none());
            assert!(
                c.kotlin_log.iter().any(|(p, k)| *p == "merged continuation"
                    && matches!(k, KLog::Refused(r) if r.contains("non-constant"))),
                "expected non-constant refusal, got {:?}",
                c.kotlin_log
            );
        }

        // Positive: both f1 and f2 inverted and zero printed refs to MergedCont -> hides class!
        {
            let mut host =
                ClassAst::new(host_cid, host_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            host.members
                .push(MemberAst::Method(make_suspend_fn(f1_id, "f1", true, false)));
            host.members
                .push(MemberAst::Method(make_suspend_fn(f2_id, "f2", true, false)));
            let cont = ClassAst::new(cont_cid, cont_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            let mut unit = kotlin_unit_ast(host_cid, vec![host, cont]);

            let changed = run_r8_pass(program, full_plan, uid, &mut unit, "merged continuation");
            assert!(changed, "expected merged continuation to be hidden");
            let c = unit.class(cont_cid).unwrap();
            assert!(
                matches!(
                    c.hidden.as_ref().map(|h| &h.why),
                    Some(HideKind::Kotlin(KotlinHide::Continuation { .. }))
                ),
                "expected KotlinHide::Continuation, got {:?}",
                c.hidden
            );
            assert!(
                c.kotlin_log
                    .iter()
                    .any(|(p, k)| *p == "merged continuation" && *k == KLog::Rewrite)
            );
        }
    });
}

#[test]
fn merged_continuation_recognises_real_r8o_merged_suspend_lambda() {
    // In `kotlin-coroutines.r8o.dex`, class `Lo;` is R8 9.5.28's 5-way horizontally merged
    // SuspendLambda with `byte e` ($r8$classId). Verify `MERGED_CONTINUATION` recognises `Lo;`
    // when grouped into `CoroutinesKt`'s unit and refuses cleanly when `invokeSuspend` is missing
    // or creation sites are not structured, leaving `Lo;` unhidden (atomic refusal).
    let dex = fixture_dex("kotlin-coroutines.r8o.dex");
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: Vec::new(),
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    plan_util::with_program(&dex, |program| {
        let (o_cid, o_ty) = lookup_class(program, "Lo;");
        let (host_cid, host_ty) = lookup_class(program, "Lfx/kotlin/coroutines/CoroutinesKt;");
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        assert!(
            kp.facts().machine(o_cid).is_some(),
            "Lo; should be recognised as a coroutine state machine"
        );
        let mut units = vec![UnitParts {
            top: host_cid,
            classes: vec![host_cid, o_cid],
        }];
        for c in program.classes() {
            if c.id != host_cid && c.id != o_cid {
                units.push(UnitParts {
                    top: c.id,
                    classes: vec![c.id],
                });
            }
        }
        let base_plan = Plan::new(
            program,
            PlanParts {
                units,
                ..PlanParts::default()
            },
        )
        .unwrap();
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);
        let planned = Arc::new(KotlinPlanned {
            program: kp,
            units: ku,
        });
        let full_plan =
            base_plan.with_kotlin(Arc::clone(&planned) as Arc<dyn dexrs_idioms::KotlinPlan>);
        let uid = full_plan.unit_of(host_cid).unwrap();

        let host = ClassAst::new(host_cid, host_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
        let o_cls = ClassAst::new(o_cid, o_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
        let mut unit = kotlin_unit_ast(host_cid, vec![host, o_cls]);
        let changed = run_r8_pass(program, &full_plan, uid, &mut unit, "merged continuation");
        assert!(
            !changed,
            "missing invokeSuspend must refuse cleanly without hiding"
        );
        let c = unit.class(o_cid).unwrap();
        assert!(c.hidden.is_none());
        assert!(
            c.kotlin_log
                .iter()
                .any(|(p, k)| *p == "merged continuation" && matches!(k, KLog::Refused(_))),
            "expected merged continuation recognition & refusal log on Lo;, got {:?}",
            c.kotlin_log
        );
    });
}

// ============================================================================
// Row 2: OUTLINE ("outline")
// ============================================================================

#[test]
fn outline_inlines_straight_line_and_refuses_control_flow_monitor_handler_static() {
    let dex = data_dex("r8_outline.dex");
    with_planned_dex(&dex, |program, full_plan, _planned| {
        let (caller_cid, caller_ty) = lookup_class(program, "Lfx/r8test/CallerA;");
        let use_all = lookup_method(
            program,
            "Lfx/r8test/CallerA;->useAll(IILjava/lang/String;Ljava/lang/String;Ljava/lang/Object;)I",
        );
        let m0 = lookup_method(program, "Lfx/r8test/O$$ExternalSyntheticOutline0;->m0(II)I");
        let m1 = lookup_method(
            program,
            "Lfx/r8test/O$$ExternalSyntheticOutline0;->m1(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
        );
        let m2 = lookup_method(
            program,
            "Lfx/r8test/O$$ExternalSyntheticOutline0;->m2(Ljava/lang/String;)V",
        );
        let m3 = lookup_method(program, "Lfx/r8test/O$$ExternalSyntheticOutline0;->m3(I)I");
        let m4 = lookup_method(
            program,
            "Lfx/r8test/O$$ExternalSyntheticOutline0;->m4(Ljava/lang/Object;)I",
        );
        let m5 = lookup_method(
            program,
            "Lfx/r8test/O$$ExternalSyntheticOutline0;->m5(Ljava/lang/String;)I",
        );
        let m6 = lookup_method(program, "Lfx/r8test/O$$ExternalSyntheticOutline0;->m6(I)I");
        let single_m = lookup_method(program, "Lfx/r8test/SingleCaller;->onlyOne(II)I");
        let non_synth_m = lookup_method(program, "Lfx/r8test/NonSynthHelper;->helper(II)I");

        let str_ty = JType::class(program.symbols().lookup_type("Ljava/lang/String;").unwrap());
        let obj_ty = JType::class(program.symbols().lookup_type("Ljava/lang/Object;").unwrap());
        let uid = full_plan.unit_of(caller_cid).unwrap();

        let static_call = |m: MethodId, ret: JType, args: Vec<Expr>| {
            Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args,
                },
                ret,
            )
        };

        // Positive 1, 2, 3: m0 (arithmetic), m1 (StringBuilder), m2 (throw)
        {
            let mut body = Body::new();
            let p0 = body.add_local(LocalDecl::param(JType::INT)).unwrap();
            let p1 = body.add_local(LocalDecl::param(JType::INT)).unwrap();
            let p2 = body.add_local(LocalDecl::param(str_ty.clone())).unwrap();
            let p3 = body.add_local(LocalDecl::param(str_ty.clone())).unwrap();
            let v_arith = body.add_local(LocalDecl::var(JType::INT)).unwrap();
            let v_str = body.add_local(LocalDecl::var(str_ty.clone())).unwrap();

            body.stmts = vec![
                Stmt::Declare {
                    local: v_arith,
                    init: Some(static_call(
                        m0,
                        JType::INT,
                        vec![Expr::local(p0, JType::INT), Expr::local(p1, JType::INT)],
                    )),
                },
                Stmt::Declare {
                    local: v_str,
                    init: Some(static_call(
                        m1,
                        str_ty.clone(),
                        vec![
                            Expr::local(p2, str_ty.clone()),
                            Expr::local(p3, str_ty.clone()),
                        ],
                    )),
                },
                Stmt::If {
                    cond: Expr::synth(
                        ExprKind::Binary {
                            op: JBinOp::Eq,
                            l: Box::new(Expr::local(v_arith, JType::INT)),
                            r: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                        },
                        JType::BOOLEAN,
                    ),
                    then: vec![Stmt::Expr(static_call(
                        m2,
                        JType::VOID,
                        vec![Expr::local(v_str, str_ty.clone())],
                    ))],
                    else_: Vec::new(),
                },
                Stmt::Return(Some(Expr::local(v_arith, JType::INT))),
            ];

            let mut m_ast = mk_method(
                use_all,
                AccessFlags::PUBLIC | AccessFlags::STATIC,
                JType::INT,
                vec![jparam(p0), jparam(p1), jparam(p2), jparam(p3)],
                body,
            );
            m_ast.kotlin = Some(Box::new(KotlinFunDecl {
                name: "usePositive".into(),
                modifiers: KModifiers::PUBLIC_FINAL,
                type_params: Vec::new(),
                receiver: None,
                receiver_local: None,
                params: vec![
                    KParam {
                        local: p0,
                        name: "a".into(),
                        ty: KType::not_null(JType::INT),
                        default: None,
                        vararg: false,
                    },
                    KParam {
                        local: p1,
                        name: "b".into(),
                        ty: KType::not_null(JType::INT),
                        default: None,
                        vararg: false,
                    },
                    KParam {
                        local: p2,
                        name: "s1".into(),
                        ty: KType::not_null(str_ty.clone()),
                        default: None,
                        vararg: false,
                    },
                    KParam {
                        local: p3,
                        name: "s2".into(),
                        ty: KType::not_null(str_ty.clone()),
                        default: None,
                        vararg: false,
                    },
                ],
                ret: KType::not_null(JType::INT),
            }));

            let mut cls = ClassAst::new(
                caller_cid,
                caller_ty,
                AccessFlags::PUBLIC | AccessFlags::FINAL,
            );
            cls.kotlin = Some(Box::new(KotlinClassDecl::new(KClassKind::Object)));
            cls.members.push(MemberAst::Method(m_ast));
            let mut unit = kotlin_unit_ast(caller_cid, vec![cls]);

            let changed = run_r8_pass(program, full_plan, uid, &mut unit, "outline");
            assert!(changed, "expected m0, m1, m2 to be inlined");

            let (c, m) = unit.method(use_all).unwrap();
            let rewrites = m
                .kotlin_log
                .iter()
                .filter(|(p, k)| *p == "outline" && *k == KLog::Rewrite)
                .count();
            assert_eq!(
                rewrites, 3,
                "expected 3 outline rewrites, got {:?}",
                m.kotlin_log
            );

            // Verify structural validity of the rewritten Kotlin AST!
            verify_kotlin_method(c, m, Some(program.symbols()))
                .expect("verify_kotlin_method must pass on inlined outlines");

            // Print to Kotlin and compile with ktcheck!
            let aliases = AliasTable::default();
            let env = NameEnv::new();
            let opts = PrintOptions::default();
            let ctx = PrintContext {
                symbols: program.symbols(),
                aliases: &aliases,
                env: &env,
                options: &opts,
            };
            let printed = print_kotlin(&unit, &ctx).file_text();
            assert!(
                !printed.contains("ExternalSyntheticOutline0"),
                "outline class references should be gone:\n{printed}"
            );
            assert!(
                printed.contains("StringBuilder") && printed.contains("IllegalStateException"),
                "expected inlined StringBuilder and throw IllegalStateException:\n{printed}"
            );
            if let Some(tool) = ktcheck_or_skip("k4_r8") {
                ktcheck_compile_kotlin(tool, "outline_pos", &[("CallerA.kt", &printed)]);
            }
        }

        // Negative cases: control flow (m3), monitor (m4), handler (m5), static read (m6),
        // single-caller class (SingleCaller), non-synthetic helper (NonSynthHelper).
        for (label, target, args, expect_refusal_substr) in [
            (
                "control flow",
                m3,
                vec![Expr::lit(Literal::Int(5), JType::INT)],
                Some("control flow"),
            ),
            (
                "monitor",
                m4,
                vec![Expr::local(LocalId(0), obj_ty.clone())],
                Some("monitor"),
            ),
            (
                "exception handler",
                m5,
                vec![Expr::local(LocalId(1), str_ty.clone())],
                Some("exception handler"),
            ),
            (
                "static read",
                m6,
                vec![Expr::lit(Literal::Int(1), JType::INT)],
                Some("non-parameter"),
            ),
            (
                "single caller",
                single_m,
                vec![
                    Expr::lit(Literal::Int(1), JType::INT),
                    Expr::lit(Literal::Int(2), JType::INT),
                ],
                None,
            ),
            (
                "non-synthetic helper",
                non_synth_m,
                vec![
                    Expr::lit(Literal::Int(1), JType::INT),
                    Expr::lit(Literal::Int(2), JType::INT),
                ],
                None,
            ),
        ] {
            let mut body = Body::new();
            let _p_obj = body.add_local(LocalDecl::param(obj_ty.clone())).unwrap();
            let _p_str = body.add_local(LocalDecl::param(str_ty.clone())).unwrap();
            body.stmts = vec![Stmt::Return(Some(static_call(target, JType::INT, args)))];
            let m_ast = mk_method(
                use_all,
                AccessFlags::PUBLIC | AccessFlags::STATIC,
                JType::INT,
                Vec::new(),
                body,
            );
            let mut cls = ClassAst::new(
                caller_cid,
                caller_ty,
                AccessFlags::PUBLIC | AccessFlags::FINAL,
            );
            cls.members.push(MemberAst::Method(m_ast));
            let mut unit = kotlin_unit_ast(caller_cid, vec![cls]);

            let changed = run_r8_pass(program, full_plan, uid, &mut unit, "outline");
            assert!(!changed, "outline case `{label}` must NOT be inlined");
            let (_, m) = unit.method(use_all).unwrap();
            if let Some(sub) = expect_refusal_substr {
                assert!(
                    m.kotlin_log.iter().any(|(p, k)| *p == "outline"
                        && matches!(k, KLog::Refused(r) if r.contains(sub))),
                    "case `{label}` expected refusal containing `{sub}`, got {:?}",
                    m.kotlin_log
                );
            }
        }
    });
}

// ============================================================================
// Row 3: ENUM_UNBOXING ("enum unboxing")
// ============================================================================

#[test]
fn enum_unboxing_retypes_intra_method_and_refuses_arithmetic_and_cross_signature() {
    let dex = data_dex("r8_enum_unboxing.dex");
    with_planned_dex(&dex, |program, full_plan, _planned| {
        let (user_cid, user_ty) = lookup_class(program, "Lfx/r8test/EnumUser;");
        let (_, color_ty) = lookup_class(program, "Lfx/r8test/Color;");
        let dummy_m = lookup_method(program, "Lfx/r8test/EnumUser;->dummy()V");
        let saved_field = lookup_field(program, "Lfx/r8test/EnumUser;", "savedEnum");

        let util_name = lookup_method(
            program,
            "Lfx/r8test/Color$EnumUnboxingLocalUtility;->name(I)Ljava/lang/String;",
        );
        let util_str_val = lookup_method(
            program,
            "Lfx/r8test/Color$EnumUnboxingLocalUtility;->stringValueOf(I)Ljava/lang/String;",
        );
        let util_val_of = lookup_method(
            program,
            "Lfx/r8test/Color$EnumUnboxingLocalUtility;->valueOf(Ljava/lang/String;)I",
        );
        let shared_ordinal = lookup_method(
            program,
            "Lfx/r8test/$EnumUnboxingSharedUtility;->ordinal(I)I",
        );
        let shared_cmp = lookup_method(
            program,
            "Lfx/r8test/$EnumUnboxingSharedUtility;->compareTo(II)I",
        );
        let shared_eq = lookup_method(
            program,
            "Lfx/r8test/$EnumUnboxingSharedUtility;->equals(II)Z",
        );
        let gone_name = lookup_method(
            program,
            "Lfx/r8test/Gone$EnumUnboxingLocalUtility;->name(I)Ljava/lang/String;",
        );

        let str_ty = JType::class(program.symbols().lookup_type("Ljava/lang/String;").unwrap());
        let uid = full_plan.unit_of(user_cid).unwrap();

        let call = |m: MethodId, ret: JType, args: Vec<Expr>| {
            Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args,
                },
                ret,
            )
        };

        // Positive 1: intra-method non-null local + name() + ordinal() + compareTo() + equals() + switch
        {
            let mut body = Body::new();
            let p_str = body.add_local(LocalDecl::param(str_ty.clone())).unwrap();
            let c_var = body.add_local(LocalDecl::var(JType::INT)).unwrap();
            let mut s_decl = LocalDecl::var(str_ty.clone());
            s_decl.kotlin = Some(dexrs_ast::KLocal {
                ty: KType::not_null(str_ty.clone()),
                null: dexrs_ast::KNull::NotNull,
                explicit_type: false,
            });
            let s_var = body.add_local(s_decl).unwrap();
            let o_var = body.add_local(LocalDecl::var(JType::INT)).unwrap();
            let cmp_var = body.add_local(LocalDecl::var(JType::INT)).unwrap();
            let eq_var = body.add_local(LocalDecl::var(JType::BOOLEAN)).unwrap();

            body.stmts = vec![
                Stmt::Declare {
                    local: c_var,
                    init: Some(call(
                        util_val_of,
                        JType::INT,
                        vec![Expr::local(p_str, str_ty.clone())],
                    )),
                },
                Stmt::Declare {
                    local: s_var,
                    init: Some(call(
                        util_name,
                        str_ty.clone(),
                        vec![Expr::local(c_var, JType::INT)],
                    )),
                },
                Stmt::Declare {
                    local: o_var,
                    init: Some(call(
                        shared_ordinal,
                        JType::INT,
                        vec![Expr::local(c_var, JType::INT)],
                    )),
                },
                Stmt::Declare {
                    local: cmp_var,
                    init: Some(call(
                        shared_cmp,
                        JType::INT,
                        vec![
                            Expr::local(c_var, JType::INT),
                            Expr::lit(Literal::Int(1), JType::INT),
                        ],
                    )),
                },
                Stmt::Declare {
                    local: eq_var,
                    init: Some(call(
                        shared_eq,
                        JType::BOOLEAN,
                        vec![
                            Expr::local(c_var, JType::INT),
                            Expr::lit(Literal::Int(2), JType::INT),
                        ],
                    )),
                },
                Stmt::Switch {
                    subject: Expr::local(c_var, JType::INT),
                    cases: vec![
                        Case {
                            labels: vec![CaseLabel::Lit(Literal::Int(1))],
                            is_default: false,
                            body: vec![Stmt::Return(Some(Expr::local(s_var, str_ty.clone())))],
                        },
                        Case {
                            labels: vec![CaseLabel::Lit(Literal::Int(2))],
                            is_default: false,
                            body: vec![
                                Stmt::Expr(Expr::local(o_var, JType::INT)),
                                Stmt::Expr(Expr::local(cmp_var, JType::INT)),
                                Stmt::Expr(Expr::local(eq_var, JType::BOOLEAN)),
                                Stmt::Break(None),
                            ],
                        },
                    ],
                },
                Stmt::Return(Some(Expr::local(s_var, str_ty.clone()))),
            ];

            let mut m_ast = mk_method(
                dummy_m,
                AccessFlags::PUBLIC | AccessFlags::STATIC,
                str_ty.clone(),
                vec![jparam(p_str)],
                body,
            );
            m_ast.kotlin = Some(Box::new(KotlinFunDecl {
                name: "intraEnum".into(),
                modifiers: KModifiers::PUBLIC_FINAL,
                type_params: Vec::new(),
                receiver: None,
                receiver_local: None,
                params: vec![KParam {
                    local: p_str,
                    name: "input".into(),
                    ty: KType::not_null(str_ty.clone()),
                    default: None,
                    vararg: false,
                }],
                ret: KType::not_null(str_ty.clone()),
            }));

            let mut cls =
                ClassAst::new(user_cid, user_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            cls.kotlin = Some(Box::new(KotlinClassDecl::new(KClassKind::Object)));
            cls.members.push(MemberAst::Method(m_ast));
            let mut unit = kotlin_unit_ast(user_cid, vec![cls]);

            let changed = run_r8_pass(program, full_plan, uid, &mut unit, "enum unboxing");
            assert!(changed, "expected intra-method enum flow to be retyped");

            let (c, m) = unit.method(dummy_m).unwrap();
            assert_eq!(m.body.local(c_var).unwrap().ty, JType::class(color_ty));
            assert!(
                m.kotlin_log
                    .iter()
                    .any(|(p, k)| *p == "enum unboxing" && *k == KLog::Rewrite)
            );
            verify_kotlin_method(c, m, Some(program.symbols()))
                .expect("verify_kotlin_method must pass on retyped enum");

            let aliases = AliasTable::default();
            let env = NameEnv::new();
            let opts = PrintOptions::default();
            let ctx = PrintContext {
                symbols: program.symbols(),
                aliases: &aliases,
                env: &env,
                options: &opts,
            };
            let printed = print_kotlin(&unit, &ctx).file_text();
            assert!(
                printed.contains("Color.valueOf(")
                    && printed.contains(".name")
                    && printed.contains(".ordinal")
                    && printed.contains("Color.RED")
                    && printed.contains("Color.GREEN"),
                "unexpected printed enum unboxing output:\n{printed}"
            );
            if let Some(tool) = ktcheck_or_skip("k4_r8") {
                let enum_src = "package fx.r8test\nenum class Color { RED, GREEN, BLUE }\n";
                ktcheck_compile_kotlin(
                    tool,
                    "enum_unboxing_pos",
                    &[("Color.kt", enum_src), ("EnumUser.kt", &printed)],
                );
            }
        }

        // Positive 2: nullable flow (`0` as `null`, `stringValueOf(c)`).
        {
            let mut body = Body::new();
            let p_flag = body.add_local(LocalDecl::param(JType::BOOLEAN)).unwrap();
            let c_var = body.add_local(LocalDecl::var(JType::INT)).unwrap();
            body.stmts = vec![
                Stmt::Declare {
                    local: c_var,
                    init: Some(Expr::lit(Literal::Int(0), JType::INT)),
                },
                Stmt::If {
                    cond: Expr::local(p_flag, JType::BOOLEAN),
                    then: vec![Stmt::Expr(Expr::synth(
                        ExprKind::Assign {
                            target: Box::new(Expr::local(c_var, JType::INT)),
                            op: None,
                            value: Box::new(Expr::lit(Literal::Int(2), JType::INT)),
                        },
                        JType::INT,
                    ))],
                    else_: Vec::new(),
                },
                Stmt::Return(Some(call(
                    util_str_val,
                    str_ty.clone(),
                    vec![Expr::local(c_var, JType::INT)],
                ))),
            ];
            let mut m_ast = mk_method(
                dummy_m,
                AccessFlags::PUBLIC | AccessFlags::STATIC,
                str_ty.clone(),
                vec![jparam(p_flag)],
                body,
            );
            m_ast.kotlin = Some(Box::new(KotlinFunDecl {
                name: "nullableEnum".into(),
                modifiers: KModifiers::PUBLIC_FINAL,
                type_params: Vec::new(),
                receiver: None,
                receiver_local: None,
                params: vec![KParam {
                    local: p_flag,
                    name: "flag".into(),
                    ty: KType::not_null(JType::BOOLEAN),
                    default: None,
                    vararg: false,
                }],
                ret: KType::not_null(str_ty.clone()),
            }));
            let mut cls =
                ClassAst::new(user_cid, user_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            cls.kotlin = Some(Box::new(KotlinClassDecl::new(KClassKind::Object)));
            cls.members.push(MemberAst::Method(m_ast));
            let mut unit = kotlin_unit_ast(user_cid, vec![cls]);

            let changed = run_r8_pass(program, full_plan, uid, &mut unit, "enum unboxing");
            assert!(changed);
            let (_, m) = unit.method(dummy_m).unwrap();
            let decl = m.body.local(c_var).unwrap();
            assert_eq!(decl.ty, JType::class(color_ty));
            assert!(decl.kotlin.as_ref().unwrap().ty.nullable);

            let aliases = AliasTable::default();
            let env = NameEnv::new();
            let opts = PrintOptions::default();
            let ctx = PrintContext {
                symbols: program.symbols(),
                aliases: &aliases,
                env: &env,
                options: &opts,
            };
            let printed = print_kotlin(&unit, &ctx).file_text();
            assert!(
                printed.contains("null") && printed.contains("Color.GREEN"),
                "expected null and Color.GREEN:\n{printed}"
            );
            if let Some(tool) = ktcheck_or_skip("k4_r8") {
                let enum_src = "package fx.r8test\nenum class Color { RED, GREEN, BLUE }\n";
                ktcheck_compile_kotlin(
                    tool,
                    "enum_unboxing_nullable",
                    &[("Color.kt", enum_src), ("EnumUser.kt", &printed)],
                );
            }
        }

        // Negative 1: arithmetic on unboxed local -> refused, stays int!
        {
            let mut body = Body::new();
            let c_var = body.add_local(LocalDecl::var(JType::INT)).unwrap();
            body.stmts = vec![
                Stmt::Declare {
                    local: c_var,
                    init: Some(Expr::lit(Literal::Int(1), JType::INT)),
                },
                Stmt::Expr(Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Add,
                        l: Box::new(Expr::local(c_var, JType::INT)),
                        r: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                    },
                    JType::INT,
                )),
                Stmt::Return(Some(call(
                    util_name,
                    str_ty.clone(),
                    vec![Expr::local(c_var, JType::INT)],
                ))),
            ];
            let m_ast = mk_method(
                dummy_m,
                AccessFlags::PUBLIC | AccessFlags::STATIC,
                str_ty.clone(),
                Vec::new(),
                body,
            );
            let mut cls =
                ClassAst::new(user_cid, user_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            cls.members.push(MemberAst::Method(m_ast));
            let mut unit = kotlin_unit_ast(user_cid, vec![cls]);

            let changed = run_r8_pass(program, full_plan, uid, &mut unit, "enum unboxing");
            assert!(!changed, "arithmetic must be refused");
            let (_, m) = unit.method(dummy_m).unwrap();
            assert_eq!(m.body.local(c_var).unwrap().ty, JType::INT);
            assert!(m.kotlin_log.iter().any(|(p, k)| *p == "enum unboxing"
                && matches!(k, KLog::Refused(r) if r.contains("arithmetic"))));
        }

        // Negative 2: cross-signature parameter -> kept int + constant-name comment (idempotent!)
        {
            let mut body = Body::new();
            let p_c = body.add_local(LocalDecl::param(JType::INT)).unwrap();
            body.stmts = vec![Stmt::Return(Some(call(
                util_name,
                str_ty.clone(),
                vec![Expr::local(p_c, JType::INT)],
            )))];
            let m_ast = mk_method(
                dummy_m,
                AccessFlags::PUBLIC | AccessFlags::STATIC,
                str_ty.clone(),
                vec![jparam(p_c)],
                body,
            );
            let mut cls =
                ClassAst::new(user_cid, user_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            cls.members.push(MemberAst::Method(m_ast));
            let mut unit = kotlin_unit_ast(user_cid, vec![cls]);

            let changed1 = run_r8_pass(program, full_plan, uid, &mut unit, "enum unboxing");
            assert!(
                changed1,
                "expected constant-name comment to be inserted once"
            );
            let (_, m) = unit.method(dummy_m).unwrap();
            assert_eq!(m.body.local(p_c).unwrap().ty, JType::INT);
            assert!(m.body.stmts.iter().any(
                |s| matches!(s, Stmt::Comment(c) if c.contains("1=RED") && c.contains("2=GREEN") && c.contains("3=BLUE"))
            ));
            // Second pass must be idempotent (changed == false)!
            let changed2 = run_r8_pass(program, full_plan, uid, &mut unit, "enum unboxing");
            assert!(!changed2, "comment insertion must be idempotent");
        }

        // Negative 3 & 4: return and field crossing signature -> kept int + comment
        {
            let mut body = Body::new();
            let c_var = body.add_local(LocalDecl::var(JType::INT)).unwrap();
            body.stmts = vec![
                Stmt::Declare {
                    local: c_var,
                    init: Some(Expr::synth(
                        ExprKind::Field {
                            obj: Some(Box::new(Expr::synth(ExprKind::This, JType::class(user_ty)))),
                            field: saved_field,
                        },
                        JType::INT,
                    )),
                },
                Stmt::Expr(call(
                    util_name,
                    str_ty.clone(),
                    vec![Expr::local(c_var, JType::INT)],
                )),
                Stmt::Return(Some(Expr::local(c_var, JType::INT))),
            ];
            let m_ast = mk_method(dummy_m, AccessFlags::PUBLIC, JType::INT, Vec::new(), body);
            let mut cls =
                ClassAst::new(user_cid, user_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            cls.members.push(MemberAst::Method(m_ast));
            let mut unit = kotlin_unit_ast(user_cid, vec![cls]);

            let _ = run_r8_pass(program, full_plan, uid, &mut unit, "enum unboxing");
            let (_, m) = unit.method(dummy_m).unwrap();
            assert_eq!(m.body.local(c_var).unwrap().ty, JType::INT);
            assert!(m.kotlin_log.iter().any(|(p, k)| *p == "enum unboxing"
                && matches!(k, KLog::Refused(r) if r.contains("crosses signature"))));
        }

        // Negative 5: out-of-range constant `99` -> refused, stays int!
        {
            let mut body = Body::new();
            let c_var = body.add_local(LocalDecl::var(JType::INT)).unwrap();
            body.stmts = vec![
                Stmt::Declare {
                    local: c_var,
                    init: Some(Expr::lit(Literal::Int(99), JType::INT)),
                },
                Stmt::Return(Some(call(
                    util_name,
                    str_ty.clone(),
                    vec![Expr::local(c_var, JType::INT)],
                ))),
            ];
            let m_ast = mk_method(
                dummy_m,
                AccessFlags::PUBLIC | AccessFlags::STATIC,
                str_ty.clone(),
                Vec::new(),
                body,
            );
            let mut cls =
                ClassAst::new(user_cid, user_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            cls.members.push(MemberAst::Method(m_ast));
            let mut unit = kotlin_unit_ast(user_cid, vec![cls]);

            let changed = run_r8_pass(program, full_plan, uid, &mut unit, "enum unboxing");
            assert!(!changed);
            let (_, m) = unit.method(dummy_m).unwrap();
            assert_eq!(m.body.local(c_var).unwrap().ty, JType::INT);
            assert!(m.kotlin_log.iter().any(|(p, k)| *p == "enum unboxing"
                && matches!(k, KLog::Refused(r) if r.contains("out of range"))));
        }

        // Negative 6: removed enum class (`Gone$EnumUnboxingLocalUtility`) -> kept int + comment
        {
            let mut body = Body::new();
            let g_var = body.add_local(LocalDecl::var(JType::INT)).unwrap();
            body.stmts = vec![
                Stmt::Declare {
                    local: g_var,
                    init: Some(Expr::lit(Literal::Int(1), JType::INT)),
                },
                Stmt::Return(Some(call(
                    gone_name,
                    str_ty.clone(),
                    vec![Expr::local(g_var, JType::INT)],
                ))),
            ];
            let m_ast = mk_method(
                dummy_m,
                AccessFlags::PUBLIC | AccessFlags::STATIC,
                str_ty.clone(),
                Vec::new(),
                body,
            );
            let mut cls =
                ClassAst::new(user_cid, user_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            cls.members.push(MemberAst::Method(m_ast));
            let mut unit = kotlin_unit_ast(user_cid, vec![cls]);

            let _ = run_r8_pass(program, full_plan, uid, &mut unit, "enum unboxing");
            let (_, m) = unit.method(dummy_m).unwrap();
            assert_eq!(m.body.local(g_var).unwrap().ty, JType::INT);
            assert!(m.body.stmts.iter().any(
                |s| matches!(s, Stmt::Comment(c) if c.contains("1=ALPHA") && c.contains("2=BETA"))
            ));
        }
    });
}

// ============================================================================
// Row 4: INLINED_ACCESSOR ("inlined accessor")
// ============================================================================

#[test]
fn inlined_accessor_rewrites_final_default_getters_and_refuses_custom_and_open() {
    let dex = data_dex("r8_inlined_accessor.dex");
    with_planned_dex(&dex, |program, full_plan, _planned| {
        let (box_cid, box_ty) = lookup_class(program, "Lfx/r8test/Box;");
        let (_, open_ty) = lookup_class(program, "Lfx/r8test/OpenBox;");
        let (reader_cid, reader_ty) = lookup_class(program, "Lfx/r8test/Reader;");
        let (_, plain_ty) = lookup_class(program, "Lfx/r8test/PlainHolder;");

        let f_value = lookup_field(program, "Lfx/r8test/Box;", "value");
        let f_mutable = lookup_field(program, "Lfx/r8test/Box;", "mutableProp");
        let f_custom = lookup_field(program, "Lfx/r8test/Box;", "customBacked");
        let f_open = lookup_field(program, "Lfx/r8test/OpenBox;", "openVal");
        let f_plain_a = lookup_field(program, "Lfx/r8test/PlainHolder;", "a");
        let f_plain_b = lookup_field(program, "Lfx/r8test/PlainHolder;", "b");

        let read_final_m =
            lookup_method(program, "Lfx/r8test/Reader;->readFinal(Lfx/r8test/Box;)I");
        let read_custom_m =
            lookup_method(program, "Lfx/r8test/Reader;->readCustom(Lfx/r8test/Box;)I");
        let read_open_m = lookup_method(
            program,
            "Lfx/r8test/Reader;->readOpen(Lfx/r8test/OpenBox;)I",
        );
        let write_mut_m = lookup_method(
            program,
            "Lfx/r8test/Reader;->writeMutable(Lfx/r8test/Box;I)V",
        );
        let box_read_self_m = lookup_method(program, "Lfx/r8test/Box;->readSelf()I");
        let box_get_value_m = lookup_method(program, "Lfx/r8test/Box;->getValue()I");
        let plain_get_count_m = lookup_method(program, "Lfx/r8test/PlainHolder;->getCount()I");

        let uid = full_plan.unit_of(reader_cid).unwrap();

        // Positive 1: cross-class direct read of `Box.value` (same-unit folded property AND
        // cross-unit property) -> rewritten to `PropRef::Kotlin` -> prints `b.value`!
        {
            let mut body = Body::new();
            let p_b = body
                .add_local(LocalDecl::param(JType::class(box_ty)))
                .unwrap();
            body.stmts = vec![Stmt::Return(Some(Expr::synth(
                ExprKind::Field {
                    obj: Some(Box::new(Expr::local(p_b, JType::class(box_ty)))),
                    field: f_value,
                },
                JType::INT,
            )))];
            let mut m_ast = mk_method(
                read_final_m,
                AccessFlags::PUBLIC | AccessFlags::FINAL,
                JType::INT,
                vec![jparam(p_b)],
                body,
            );
            m_ast.kotlin = Some(Box::new(KotlinFunDecl {
                name: "readFinal".into(),
                modifiers: KModifiers::PUBLIC_FINAL,
                type_params: Vec::new(),
                receiver: None,
                receiver_local: None,
                params: vec![KParam {
                    local: p_b,
                    name: "b".into(),
                    ty: KType::not_null(JType::class(box_ty)),
                    default: None,
                    vararg: false,
                }],
                ret: KType::not_null(JType::INT),
            }));

            let mut reader_cls = ClassAst::new(
                reader_cid,
                reader_ty,
                AccessFlags::PUBLIC | AccessFlags::FINAL,
            );
            reader_cls.kotlin = Some(Box::new(KotlinClassDecl::new(KClassKind::Object)));
            reader_cls.members.push(MemberAst::Method(m_ast));

            // Also include Box in the same unit with `value` already folded as a Kotlin property.
            let mut box_cls =
                ClassAst::new(box_cid, box_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            let mut box_kd = KotlinClassDecl::new(KClassKind::Class);
            box_kd.properties.push(PropertyAst {
                name: "value".into(),
                ty: KType::not_null(JType::INT),
                mutable: false,
                field: Some(f_value),
                getter: Some(box_get_value_m),
                setter: None,
                setter_access: None,
                lateinit: false,
                constant: false,
                jvm_field: false,
                init: Some(Expr::lit(Literal::Int(0), JType::INT)),
                delegate: None,
                get_body: None,
                set_body: None,
                annotations: Vec::new(),
                modifiers: KModifiers::PUBLIC_FINAL,
            });
            box_cls.kotlin = Some(Box::new(box_kd));

            let mut unit = kotlin_unit_ast(reader_cid, vec![reader_cls, box_cls]);
            let changed = run_r8_pass(program, full_plan, uid, &mut unit, "inlined accessor");
            assert!(
                changed,
                "expected Box.value cross-class read to be rewritten"
            );

            let (c, m) = unit.method(read_final_m).unwrap();
            let Stmt::Return(Some(ret_e)) = &m.body.stmts[0] else {
                panic!("expected return");
            };
            assert!(
                matches!(
                    ret_e.kind,
                    ExprKind::PropertyRead {
                        prop: PropRef::Kotlin(_),
                        ..
                    }
                ),
                "expected PropertyRead::Kotlin, got {:?}",
                ret_e.kind
            );
            verify_kotlin_method(c, m, Some(program.symbols())).unwrap();

            let aliases = AliasTable::default();
            let mut env = NameEnv::new();
            let pid = dexrs_ast::PropertyId {
                class: box_cid,
                index: 0,
            };
            env.add_kotlin_property(pid, "value");
            env.add_kotlin_property_owner(pid, box_ty);
            let opts = PrintOptions::default();
            let ctx = PrintContext {
                symbols: program.symbols(),
                aliases: &aliases,
                env: &env,
                options: &opts,
            };
            let printed = print_kotlin(&unit, &ctx).file_text();
            assert!(
                printed.contains("b.value"),
                "expected `b.value`:\n{printed}"
            );
            if let Some(tool) = ktcheck_or_skip("k4_r8") {
                let box_src = "package fx.r8test\nclass Box(val value: Int)\n";
                ktcheck_compile_kotlin(
                    tool,
                    "inlined_acc_pos",
                    &[("Box.kt", box_src), ("Reader.kt", &printed)],
                );
            }
        }

        // Positive 2: non-metadata class `PlainHolder` with publicized obfuscated field `a` and
        // kept public final default getter `getCount()` -> rewritten to `PropRef::JavaGetter` (`h.count`).
        {
            let mut body = Body::new();
            let p_h = body
                .add_local(LocalDecl::param(JType::class(plain_ty)))
                .unwrap();
            body.stmts = vec![Stmt::Return(Some(Expr::synth(
                ExprKind::Field {
                    obj: Some(Box::new(Expr::local(p_h, JType::class(plain_ty)))),
                    field: f_plain_a,
                },
                JType::INT,
            )))];
            let m_ast = mk_method(
                read_final_m,
                AccessFlags::PUBLIC | AccessFlags::FINAL,
                JType::INT,
                vec![jparam(p_h)],
                body,
            );
            let mut reader_cls = ClassAst::new(
                reader_cid,
                reader_ty,
                AccessFlags::PUBLIC | AccessFlags::FINAL,
            );
            reader_cls.members.push(MemberAst::Method(m_ast));
            let mut unit = kotlin_unit_ast(reader_cid, vec![reader_cls]);

            let changed = run_r8_pass(program, full_plan, uid, &mut unit, "inlined accessor");
            assert!(
                changed,
                "expected PlainHolder.a to rewrite to JavaGetter getCount"
            );
            let (_, m) = unit.method(read_final_m).unwrap();
            let Stmt::Return(Some(ret_e)) = &m.body.stmts[0] else {
                panic!("expected return");
            };
            assert!(
                matches!(
                    ret_e.kind,
                    ExprKind::PropertyRead {
                        prop: PropRef::JavaGetter { get, set: None },
                        ..
                    } if get == plain_get_count_m
                ),
                "expected PropRef::JavaGetter(getCount), got {:?}",
                ret_e.kind
            );
        }

        // Negative 1: custom getter body (`Box.customBacked` has `get() = field + 1`) -> refused!
        {
            let mut body = Body::new();
            let p_b = body
                .add_local(LocalDecl::param(JType::class(box_ty)))
                .unwrap();
            body.stmts = vec![Stmt::Return(Some(Expr::synth(
                ExprKind::Field {
                    obj: Some(Box::new(Expr::local(p_b, JType::class(box_ty)))),
                    field: f_custom,
                },
                JType::INT,
            )))];
            let m_ast = mk_method(
                read_custom_m,
                AccessFlags::PUBLIC | AccessFlags::FINAL,
                JType::INT,
                vec![jparam(p_b)],
                body,
            );
            let mut reader_cls = ClassAst::new(
                reader_cid,
                reader_ty,
                AccessFlags::PUBLIC | AccessFlags::FINAL,
            );
            reader_cls.members.push(MemberAst::Method(m_ast));
            let mut unit = kotlin_unit_ast(reader_cid, vec![reader_cls]);

            let changed = run_r8_pass(program, full_plan, uid, &mut unit, "inlined accessor");
            assert!(!changed, "custom getter body must be refused");
            let (_, m) = unit.method(read_custom_m).unwrap();
            assert!(
                m.kotlin_log.iter().any(|(p, k)| *p == "inlined accessor"
                    && matches!(k, KLog::Refused(r) if r.contains("custom getter"))),
                "expected custom getter refusal, got {:?}",
                m.kotlin_log
            );
        }

        // Negative 2: non-final getter (`OpenBox.openVal`) -> refused!
        {
            let mut body = Body::new();
            let p_o = body
                .add_local(LocalDecl::param(JType::class(open_ty)))
                .unwrap();
            body.stmts = vec![Stmt::Return(Some(Expr::synth(
                ExprKind::Field {
                    obj: Some(Box::new(Expr::local(p_o, JType::class(open_ty)))),
                    field: f_open,
                },
                JType::INT,
            )))];
            let m_ast = mk_method(
                read_open_m,
                AccessFlags::PUBLIC | AccessFlags::FINAL,
                JType::INT,
                vec![jparam(p_o)],
                body,
            );
            let mut reader_cls = ClassAst::new(
                reader_cid,
                reader_ty,
                AccessFlags::PUBLIC | AccessFlags::FINAL,
            );
            reader_cls.members.push(MemberAst::Method(m_ast));
            let mut unit = kotlin_unit_ast(reader_cid, vec![reader_cls]);

            let changed = run_r8_pass(program, full_plan, uid, &mut unit, "inlined accessor");
            assert!(!changed, "non-final getter must be refused");
            let (_, m) = unit.method(read_open_m).unwrap();
            assert!(
                m.kotlin_log.iter().any(|(p, k)| *p == "inlined accessor"
                    && matches!(k, KLog::Refused(r) if r.contains("not final"))),
                "expected not-final refusal, got {:?}",
                m.kotlin_log
            );
        }

        // Negative 3: PlainHolder.b has custom getter `getAdjusted()` -> refused!
        {
            let mut body = Body::new();
            let p_h = body
                .add_local(LocalDecl::param(JType::class(plain_ty)))
                .unwrap();
            body.stmts = vec![Stmt::Return(Some(Expr::synth(
                ExprKind::Field {
                    obj: Some(Box::new(Expr::local(p_h, JType::class(plain_ty)))),
                    field: f_plain_b,
                },
                JType::INT,
            )))];
            let m_ast = mk_method(
                read_final_m,
                AccessFlags::PUBLIC | AccessFlags::FINAL,
                JType::INT,
                vec![jparam(p_h)],
                body,
            );
            let mut reader_cls = ClassAst::new(
                reader_cid,
                reader_ty,
                AccessFlags::PUBLIC | AccessFlags::FINAL,
            );
            reader_cls.members.push(MemberAst::Method(m_ast));
            let mut unit = kotlin_unit_ast(reader_cid, vec![reader_cls]);

            let changed = run_r8_pass(program, full_plan, uid, &mut unit, "inlined accessor");
            assert!(!changed, "PlainHolder custom getter must be refused");
        }

        // Negative 4: field WRITE `b.mutableProp = v` -> must NOT be rewritten!
        {
            let mut body = Body::new();
            let p_b = body
                .add_local(LocalDecl::param(JType::class(box_ty)))
                .unwrap();
            let p_v = body.add_local(LocalDecl::param(JType::INT)).unwrap();
            body.stmts = vec![Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::synth(
                        ExprKind::Field {
                            obj: Some(Box::new(Expr::local(p_b, JType::class(box_ty)))),
                            field: f_mutable,
                        },
                        JType::INT,
                    )),
                    op: None,
                    value: Box::new(Expr::local(p_v, JType::INT)),
                },
                JType::INT,
            ))];
            let m_ast = mk_method(
                write_mut_m,
                AccessFlags::PUBLIC | AccessFlags::FINAL,
                JType::VOID,
                vec![jparam(p_b), jparam(p_v)],
                body,
            );
            let mut reader_cls = ClassAst::new(
                reader_cid,
                reader_ty,
                AccessFlags::PUBLIC | AccessFlags::FINAL,
            );
            reader_cls.members.push(MemberAst::Method(m_ast));
            let mut unit = kotlin_unit_ast(reader_cid, vec![reader_cls]);

            let changed = run_r8_pass(program, full_plan, uid, &mut unit, "inlined accessor");
            assert!(!changed, "field writes must not be rewritten");
        }

        // Negative 5: same-class read `this.value` inside `Box` -> untouched!
        {
            let mut body = Body::new();
            body.stmts = vec![Stmt::Return(Some(Expr::synth(
                ExprKind::Field {
                    obj: Some(Box::new(Expr::synth(ExprKind::This, JType::class(box_ty)))),
                    field: f_value,
                },
                JType::INT,
            )))];
            let m_ast = mk_method(
                box_read_self_m,
                AccessFlags::PUBLIC | AccessFlags::FINAL,
                JType::INT,
                Vec::new(),
                body,
            );
            let mut box_cls =
                ClassAst::new(box_cid, box_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            box_cls.members.push(MemberAst::Method(m_ast));
            let box_uid = full_plan.unit_of(box_cid).unwrap();
            let mut unit = kotlin_unit_ast(box_cid, vec![box_cls]);

            let changed = run_r8_pass(program, full_plan, box_uid, &mut unit, "inlined accessor");
            assert!(!changed, "same-class read must not be rewritten");
        }
    });
}

// ============================================================================
// Registry & Corpus Sanity
// ============================================================================

#[test]
fn r8_rows_registered_in_section_4_15_with_kotlin_target() {
    let rows: Vec<_> = passes().iter().filter(|r| r.section == "4.15").collect();
    let names: Vec<_> = rows.iter().map(|r| r.name()).collect();
    assert_eq!(
        names,
        [
            "merged continuation",
            "outline",
            "enum unboxing",
            "inlined accessor",
        ]
    );
    for r in rows {
        assert_eq!(r.pass().targets(), &[dexrs_idioms::IdiomTarget::Kotlin]);
        assert!(!r.is_early());
    }
}

/// Plan-level smoke test: the four rows over field-only class ASTs of every `.r8`/`.r8o`
/// fixture. Bodies replayed from the fixtures' real call and field-read sites are exercised by
/// `k4_r8_fixes.rs` (`r8_passes_rewrite_replayed_bodies_on_r8_fixtures`).
#[test]
fn r8_passes_run_cleanly_on_r8_and_r8o_fixtures() {
    for set in [
        "basics",
        "classes",
        "control",
        "coroutines",
        "coroutinesx",
        "objects",
    ] {
        for suffix in [".r8", ".r8o"] {
            let dex = fixture_dex(&format!("kotlin-{set}{suffix}.dex"));
            with_planned_dex(&dex, |program, full_plan, planned| {
                let mut total_units = 0usize;
                for (i, u) in full_plan.units().iter().enumerate() {
                    let uid = UnitId(i as u32);
                    if !planned.units.is_kotlin_unit(uid) {
                        continue;
                    }
                    total_units += 1;
                    let classes: Vec<ClassAst> = u
                        .classes()
                        .iter()
                        .filter_map(|&cid| {
                            let def = program.get_class_by_id(cid)?;
                            let mut ca = ClassAst::new(cid, def.ty, def.access);
                            for f in &def.fields {
                                let fs = program.symbols().get_field(f.id)?;
                                let fty = match program.symbols().prim(fs.ty) {
                                    Some(p) => JType::Prim(p),
                                    None => JType::class(fs.ty),
                                };
                                ca.members
                                    .push(MemberAst::Field(FieldAst::new(f.id, f.access, fty)));
                            }
                            Some(ca)
                        })
                        .collect();
                    let mut unit = kotlin_unit_ast(u.top(), classes);
                    for pass_name in [
                        "merged continuation",
                        "outline",
                        "enum unboxing",
                        "inlined accessor",
                    ] {
                        let _ = run_r8_pass(program, full_plan, uid, &mut unit, pass_name);
                    }
                }
                eprintln!("kotlin-{set}{suffix}: scanned {total_units} Kotlin units cleanly");
            });
        }
    }
}

#[test]
fn outline_hoists_non_pure_args_preserving_evaluation_order() {
    let dex = data_dex("r8_outline.dex");
    with_planned_dex(&dex, |program, full_plan, _planned| {
        let (caller_cid, caller_ty) = lookup_class(program, "Lfx/r8test/CallerA;");
        let use_all = lookup_method(
            program,
            "Lfx/r8test/CallerA;->useAll(IILjava/lang/String;Ljava/lang/String;Ljava/lang/Object;)I",
        );
        let m7 = lookup_method(program, "Lfx/r8test/O$$ExternalSyntheticOutline0;->m7(II)I");
        let helper = lookup_method(program, "Lfx/r8test/NonSynthHelper;->helper(II)I");
        let uid = full_plan.unit_of(caller_cid).unwrap();

        let side_effect_arg = |k: i32| {
            Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(helper),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::lit(Literal::Int(k), JType::INT),
                        Expr::lit(Literal::Int(1), JType::INT),
                    ],
                },
                JType::INT,
            )
        };

        let mut body = Body::new();
        body.stmts = vec![Stmt::Return(Some(Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(m7),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args: vec![side_effect_arg(10), side_effect_arg(20)],
            },
            JType::INT,
        )))];

        let mut m_ast = mk_method(
            use_all,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::INT,
            Vec::new(),
            body,
        );
        m_ast.kotlin = Some(Box::new(KotlinFunDecl {
            name: "evalOrder".into(),
            modifiers: KModifiers::PUBLIC_FINAL,
            type_params: Vec::new(),
            receiver: None,
            receiver_local: None,
            params: Vec::new(),
            ret: KType::not_null(JType::INT),
        }));
        let mut cls = ClassAst::new(
            caller_cid,
            caller_ty,
            AccessFlags::PUBLIC | AccessFlags::FINAL,
        );
        cls.kotlin = Some(Box::new(KotlinClassDecl::new(KClassKind::Object)));
        cls.members.push(MemberAst::Method(m_ast));
        let mut unit = kotlin_unit_ast(caller_cid, vec![cls]);

        let changed = run_r8_pass(program, full_plan, uid, &mut unit, "outline");
        assert!(changed);
        let (c, m) = unit.method(use_all).unwrap();
        // Both non-pure arguments must be hoisted into `val` declarations BEFORE the expression
        // so `helper(10, 1)` runs once before `helper(20, 1)` and is never duplicated.
        let decl_count = m
            .body
            .stmts
            .iter()
            .filter(|s| matches!(s, Stmt::Declare { .. }))
            .count();
        assert_eq!(
            decl_count, 2,
            "expected 2 hoisted argument vals, got {:?}",
            m.body.stmts
        );
        verify_kotlin_method(c, m, Some(program.symbols())).unwrap();
    });
}

#[test]
fn enum_unboxing_rewrites_existing_when_on_int_and_zero_check() {
    let dex = data_dex("r8_enum_unboxing.dex");
    with_planned_dex(&dex, |program, full_plan, _planned| {
        let (user_cid, user_ty) = lookup_class(program, "Lfx/r8test/EnumUser;");
        let (_, color_ty) = lookup_class(program, "Lfx/r8test/Color;");
        let dummy_m = lookup_method(program, "Lfx/r8test/EnumUser;->dummy()V");
        let util_name = lookup_method(
            program,
            "Lfx/r8test/Color$EnumUnboxingLocalUtility;->name(I)Ljava/lang/String;",
        );
        let shared_zero = lookup_method(
            program,
            "Lfx/r8test/$EnumUnboxingSharedUtility;->zeroCheck(I)V",
        );
        let str_ty = JType::class(program.symbols().lookup_type("Ljava/lang/String;").unwrap());
        let uid = full_plan.unit_of(user_cid).unwrap();

        let mut body = Body::new();
        let c_var = body.add_local(LocalDecl::var(JType::INT)).unwrap();
        let out_var = body.add_local(LocalDecl::var(JType::INT)).unwrap();
        body.stmts = vec![
            Stmt::Declare {
                local: c_var,
                init: Some(Expr::lit(Literal::Int(1), JType::INT)),
            },
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(shared_zero),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![Expr::local(c_var, JType::INT)],
                },
                JType::VOID,
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(util_name),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![Expr::local(c_var, JType::INT)],
                },
                str_ty,
            )),
            // Simulate a `when` already produced by §4.6's `when on Int` pass!
            Stmt::Declare {
                local: out_var,
                init: Some(Expr::lit(Literal::Int(0), JType::INT)),
            },
            Stmt::Expr(Expr::synth(
                ExprKind::When(Box::new(dexrs_ast::WhenExpr {
                    subject: Some(dexrs_ast::WhenSubject {
                        e: Expr::local(c_var, JType::INT),
                        binding: None,
                    }),
                    arms: vec![
                        dexrs_ast::WhenArm {
                            conds: vec![dexrs_ast::WhenCond::Value(Expr::lit(
                                Literal::Int(1),
                                JType::INT,
                            ))],
                            body: dexrs_ast::KBlock::stmts(vec![Stmt::Expr(Expr::synth(
                                ExprKind::Assign {
                                    target: Box::new(Expr::local(out_var, JType::INT)),
                                    op: None,
                                    value: Box::new(Expr::lit(Literal::Int(10), JType::INT)),
                                },
                                JType::INT,
                            ))]),
                        },
                        dexrs_ast::WhenArm {
                            conds: vec![dexrs_ast::WhenCond::Value(Expr::lit(
                                Literal::Int(3),
                                JType::INT,
                            ))],
                            body: dexrs_ast::KBlock::stmts(vec![Stmt::Expr(Expr::synth(
                                ExprKind::Assign {
                                    target: Box::new(Expr::local(out_var, JType::INT)),
                                    op: None,
                                    value: Box::new(Expr::lit(Literal::Int(30), JType::INT)),
                                },
                                JType::INT,
                            ))]),
                        },
                    ],
                    else_: None,
                    origin: dexrs_ast::WhenOrigin::IntSwitch,
                    exhaustive: None,
                })),
                JType::VOID,
            )),
            Stmt::Return(Some(Expr::local(out_var, JType::INT))),
        ];
        let mut m_ast = mk_method(
            dummy_m,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::INT,
            Vec::new(),
            body,
        );
        m_ast.kotlin = Some(Box::new(KotlinFunDecl {
            name: "whenAfterIntSwitch".into(),
            modifiers: KModifiers::PUBLIC_FINAL,
            type_params: Vec::new(),
            receiver: None,
            receiver_local: None,
            params: Vec::new(),
            ret: KType::not_null(JType::INT),
        }));
        let mut cls = ClassAst::new(user_cid, user_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
        cls.kotlin = Some(Box::new(KotlinClassDecl::new(KClassKind::Object)));
        cls.members.push(MemberAst::Method(m_ast));
        let mut unit = kotlin_unit_ast(user_cid, vec![cls]);

        let changed = run_r8_pass(program, full_plan, uid, &mut unit, "enum unboxing");
        assert!(changed);
        let (c, m) = unit.method(dummy_m).unwrap();
        assert_eq!(m.body.local(c_var).unwrap().ty, JType::class(color_ty));
        verify_kotlin_method(c, m, Some(program.symbols())).unwrap();

        let aliases = AliasTable::default();
        let env = NameEnv::new();
        let opts = PrintOptions::default();
        let ctx = PrintContext {
            symbols: program.symbols(),
            aliases: &aliases,
            env: &env,
            options: &opts,
        };
        let printed = print_kotlin(&unit, &ctx).file_text();
        assert!(
            printed.contains("Color.RED")
                && printed.contains("Color.BLUE")
                && printed.contains("else ->")
                && printed.contains("!!"),
            "unexpected printed output:\n{printed}"
        );
        if let Some(tool) = ktcheck_or_skip("k4_r8") {
            let enum_src = "package fx.r8test\nenum class Color { RED, GREEN, BLUE }\n";
            ktcheck_compile_kotlin(
                tool,
                "enum_unboxing_when_int",
                &[("Color.kt", enum_src), ("EnumUser.kt", &printed)],
            );
        }
    });
}

/// Real-application test (env-gated by `DEXRS_APKS`) checking `mobywatel`'s fixed K01 census
/// candidate counts; the R8 rows over replayed `mobywatel` bodies run in `k4_r8_fixes.rs`
/// (`apk_mobywatel_r8_replayed_bodies`).
#[test]
#[ignore = "real APK test; run with DEXRS_APKS=..."]
fn apk_mobywatel_r8_inversions() {
    let apks = std::env::var("DEXRS_APKS").unwrap_or_default();
    let Some(moby) = apks.split(':').map(PathBuf::from).find(|p| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().contains("mobywatel"))
    }) else {
        eprintln!("DEXRS_APKS does not include mobywatel; skipping");
        return;
    };
    with_planned_dex(&moby, |_program, _full_plan, planned| {
        let census = planned.units.census();
        let mc = census.candidate(dexrs_kotlin::Construct::MachineContinuation);
        let ms = census.candidate(dexrs_kotlin::Construct::MachineSuspendLambda);
        let tof = census.candidate(dexrs_kotlin::Construct::ThrowOnFailure);
        let rbi = census.candidate(dexrs_kotlin::Construct::ResumeBeforeInvoke);
        assert_eq!(mc, 2_972, "machine.continuation candidate count changed");
        assert_eq!(ms, 8_215, "machine.suspend_lambda candidate count changed");
        assert_eq!(tof, 22_631, "throw_on_failure candidate count changed");
        assert_eq!(rbi, 11_195, "resume_before_invoke candidate count changed");
        eprintln!(
            "apk_mobywatel_r8_inversions: census OK (cont={mc}, sl={ms}, tof={tof}, rbi={rbi})"
        );
    });
}
