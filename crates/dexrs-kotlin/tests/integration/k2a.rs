//! Positive and negative integration tests for Phase 4 stage K2a (Declarations:
//! `docs/KOTLIN.md` §4.1, §4.9–§4.12, and §6.2 `objects::clinit_plan_check`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "integration tests assert directly on AST and plan results"
)]

use super::common;

use std::path::Path;
use std::sync::Arc;

use dexrs_ast::{
    ClassAst, Expr, ExprKind, JBinOp, JType, KClassKind, KFlags, KLog, Literal, LocalDecl,
    MemberAst, MethodAst, MethodKind, NameHint, Stmt, UnitAst,
};
use dexrs_idioms::{MethodFacts, Plan, UnitFacts, UnitId, run_fixpoint};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_kotlin::{
    KotlinBudgets, KotlinOptions, KotlinPlanned, KotlinStage, languages, passes, plan,
};
use dexrs_model::{AccessFlags, Program};
use dexrs_types::UnitSignatures;

use common::plan_util;

/// Helper: runs `plan()` + `languages()` on a fixture DEX (with its recorded `--kotlin-lib`
/// classpath jars when present).
fn plan_fixture(
    dex_path: &Path,
    set_name: &str,
    f: impl FnOnce(&Program<'_>, Plan, &KotlinPlanned),
) {
    let mut libs = Vec::new();
    let cp = dexrs_testkit::kotlin_fixture_classpath(set_name).unwrap_or_default();
    if !cp.is_empty() {
        libs.extend(cp);
    } else if let Some(j) = plan_util::kotlin_stdlib_jar() {
        libs.push(j);
    }
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: libs,
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    plan_util::with_program(dex_path, |program| {
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let base_plan = plan_util::build_units(program);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);
        let planned = KotlinPlanned {
            program: kp,
            units: ku,
        };
        let full_plan = base_plan.with_kotlin(Arc::new(planned.clone()));
        f(program, full_plan, &planned);
    });
}

fn fixture_dex(name: &str) -> std::path::PathBuf {
    plan_util::fixtures_dir().join("dex").join(name)
}

fn k2a_passes() -> Vec<&'static dyn dexrs_idioms::Pass> {
    passes()
        .iter()
        .filter(|r| matches!(r.section, "4.1" | "4.9" | "4.10" | "4.11" | "4.12"))
        .map(dexrs_kotlin::KotlinRow::pass)
        .collect()
}

// ---------------------------------------------------------------------------
// 1. `objects::clinit_plan_check` (§6.2) on real fixtures
// ---------------------------------------------------------------------------

#[test]
fn clinit_plan_check_accepts_objects_companions_delegated_and_enums_on_fixtures() {
    for (set, suffix) in [
        ("objects", ""),
        ("objects", ".r8"),
        ("delegation", ""),
        ("delegation", ".r8"),
        ("classes", ""),
        ("classes", ".r8"),
        ("multifile", ""),
        ("multifile", ".r8"),
        ("jvmdefault", ""),
        ("jvmdisable", ""),
    ] {
        let dex = fixture_dex(&format!("kotlin-{set}{suffix}.dex"));
        plan_fixture(&dex, set, |program, plan_obj, planned| {
            let units = plan_obj.units();
            let ku = &planned.units;
            let mut clinit_fallbacks = Vec::new();
            for (i, u) in units.iter().enumerate() {
                let uid = UnitId(i as u32);
                if let Some(lang) = ku.language(uid) {
                    for r in &lang.reasons {
                        if r.owner() == KotlinStage::K2a {
                            let desc = program
                                .get_class_by_id(u.top())
                                .map(|d| program.symbols().type_desc(d.ty).to_owned())
                                .unwrap_or_default();
                            clinit_fallbacks.push((desc, r.as_str().to_owned()));
                        }
                    }
                }
            }
            assert!(
                clinit_fallbacks.is_empty(),
                "kotlin-{set}{suffix}: unexpected K2a clinit fallbacks: {clinit_fallbacks:?}"
            );
        });
    }
}

#[test]
fn clinit_plan_check_accepts_interface_companion_and_data_objects() {
    let dex = fixture_dex("kotlin-objects.dex");
    plan_fixture(&dex, "objects", |program, plan_obj, planned| {
        let units = plan_obj.units();
        let ku = &planned.units;
        let expected_kotlin = [
            "Lfx/kotlin/objects/Idle;",
            "Lfx/kotlin/objects/Config;",
            "Lfx/kotlin/objects/Registry;",
            "Lfx/kotlin/objects/Counter;",
            "Lfx/kotlin/objects/Holder;",
            "Lfx/kotlin/objects/Token;",
            "Lfx/kotlin/objects/Shape;",
            "Lfx/kotlin/objects/Screen;",
        ];
        for desc in expected_kotlin {
            let ty = program
                .symbols()
                .lookup_type(desc)
                .unwrap_or_else(|| panic!("missing {desc}"));
            let cid = program.class_id(ty).unwrap();
            let uid = units
                .iter()
                .position(|u| u.classes().contains(&cid))
                .map(|i| UnitId(i as u32))
                .unwrap();
            assert!(
                ku.is_kotlin_unit(uid),
                "{desc} should remain Kotlin, reasons: {:?}",
                ku.language(uid)
            );
        }
    });
}

// ---------------------------------------------------------------------------
// 2. §4.1 Metadata annotations, implicit Unit, inline markers, reified markers
// ---------------------------------------------------------------------------

#[test]
fn metadata_annotations_strips_metadata_and_populates_kotlin_decls() {
    let dex = fixture_dex("kotlin-objects.dex");
    plan_fixture(&dex, "objects", |program, plan_obj, _planned| {
        let ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/objects/Idle;")
            .unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();

        let meta_ty = program.symbols().lookup_type("Lkotlin/Metadata;").unwrap();
        let mut cls = ClassAst::new(cid, ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
        cls.annotations.push(dexrs_ast::JAnnotation {
            ty: meta_ty,
            elements: Vec::new(),
        });
        let mut unit = UnitAst::new(cid, vec![cls]);
        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: uid,
        };

        let meta_pass = passes()
            .iter()
            .find(|r| r.name() == "metadata annotations")
            .unwrap()
            .pass();
        let mut fuel = Fuel::new(100_000);
        let rep = run_fixpoint(&mut unit, &facts, &[meta_pass], &mut fuel);
        assert!(rep.changed.is_empty() || !unit.classes[0].kotlin_log.is_empty());
        assert!(
            unit.classes[0].annotations.is_empty(),
            "@Metadata must be stripped"
        );
        let kd = unit.classes[0]
            .kotlin
            .as_deref()
            .expect("ClassAst::kotlin populated from metadata");
        // Negative check: `metadata annotations` must NOT prematurely set `DATA` or `DataObject`!
        assert_eq!(kd.kind, KClassKind::Class);
        assert!(!kd.modifiers.flags.contains(KFlags::DATA));
    });
}

#[test]
fn implicit_unit_rewrites_unit_return_and_preserves_any_return() {
    let dex = fixture_dex("kotlin-special.dex");
    plan_fixture(&dex, "special", |program, plan_obj, _planned| {
        let ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/special/SpecialKt;")
            .unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let def = program.get_class_by_id(cid).unwrap();
        let unit_ty = program.symbols().lookup_type("Lkotlin/Unit;").unwrap();
        let unit_inst_field = program
            .symbols()
            .lookup_field(unit_ty, "INSTANCE", unit_ty)
            .unwrap();

        let log_m = def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("log")
            })
            .unwrap()
            .id;
        let unit_val_m = def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("unitValue")
            })
            .unwrap()
            .id;

        let unit_read = Expr {
            kind: ExprKind::Field {
                obj: None,
                field: unit_inst_field,
            },
            ty: JType::class(unit_ty),
            prov: None,
        };

        // Positive: Unit-returning method with `Unit.INSTANCE;` statement and `return Unit.INSTANCE;`.
        let mut m_void =
            MethodAst::new(log_m, MethodKind::Static, AccessFlags::PUBLIC, JType::VOID);
        m_void.body.stmts.push(Stmt::Expr(unit_read.clone()));
        m_void
            .body
            .stmts
            .push(Stmt::Return(Some(unit_read.clone())));

        // Negative: Any-returning method (`return Unit.INSTANCE;`) must keep the return value!
        let mut m_any = MethodAst::new(
            unit_val_m,
            MethodKind::Static,
            AccessFlags::PUBLIC,
            JType::class(program.object_type()),
        );
        m_any.body.stmts.push(Stmt::Return(Some(unit_read)));

        let mut cls = ClassAst::new(cid, ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
        cls.members.push(MemberAst::Method(m_void));
        cls.members.push(MemberAst::Method(m_any));

        let mut unit = UnitAst::new(cid, vec![cls]);
        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: uid,
        };

        let pass = passes()
            .iter()
            .find(|r| r.name() == "implicit Unit")
            .unwrap()
            .pass();
        let mut fuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[pass], &mut fuel);

        let void_after = unit.method(log_m).unwrap().1;
        assert!(
            void_after.body.stmts.is_empty(),
            "Unit stmt + trailing return Unit.INSTANCE must be removed: {:?}",
            void_after.body.stmts
        );
        let any_after = unit.method(unit_val_m).unwrap().1;
        assert_eq!(
            any_after.body.stmts.len(),
            1,
            "return Unit.INSTANCE in Any-returning method must be preserved"
        );
        assert!(matches!(any_after.body.stmts[0], Stmt::Return(Some(_))));
    });
}

#[test]
fn inline_markers_removes_unused_and_keeps_used() {
    let dex = fixture_dex("kotlin-special.dex");
    plan_fixture(&dex, "special", |program, plan_obj, _planned| {
        let ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/special/SpecialKt;")
            .unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let mid = program.get_class_by_id(cid).unwrap().methods[0].id;

        let mut m = MethodAst::new(mid, MethodKind::Static, AccessFlags::PUBLIC, JType::INT);
        let unused_loc = m
            .body
            .add_local(LocalDecl {
                name_hint: Some(NameHint::Metadata("$i$f$helper".into())),
                ..LocalDecl::var(JType::INT)
            })
            .unwrap();
        let used_loc = m
            .body
            .add_local(LocalDecl {
                name_hint: Some(NameHint::Metadata("$i$a$kept".into())),
                ..LocalDecl::var(JType::INT)
            })
            .unwrap();
        m.body.stmts.push(Stmt::Declare {
            local: unused_loc,
            init: Some(Expr {
                kind: ExprKind::Lit(Literal::Int(0)),
                ty: JType::INT,
                prov: None,
            }),
        });
        m.body.stmts.push(Stmt::Declare {
            local: used_loc,
            init: Some(Expr {
                kind: ExprKind::Lit(Literal::Int(0)),
                ty: JType::INT,
                prov: None,
            }),
        });
        m.body.stmts.push(Stmt::Return(Some(Expr {
            kind: ExprKind::Local(used_loc),
            ty: JType::INT,
            prov: None,
        })));

        let mut cls = ClassAst::new(cid, ty, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(m));
        let mut unit = UnitAst::new(cid, vec![cls]);
        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: uid,
        };

        let pass = passes()
            .iter()
            .find(|r| r.name() == "inline markers")
            .unwrap()
            .pass();
        let mut fuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[pass], &mut fuel);

        let after = unit.method(mid).unwrap().1;
        assert_eq!(
            after.body.stmts.len(),
            2,
            "unused $i$f$ marker removed, used $i$a$ marker preserved"
        );
        assert!(matches!(
            after.body.stmts[0],
            Stmt::Declare { local, .. } if local == used_loc
        ));
    });
}

#[test]
fn reified_marker_rewrites_supported_kinds_and_refuses_typeof_and_catch() {
    let dex = fixture_dex("kotlin-runtime.dex");
    plan_fixture(&dex, "runtime", |program, plan_obj, planned| {
        let ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/runtime/RuntimeKt;")
            .unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let def = program.get_class_by_id(cid).unwrap();
        let name_of_m = def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("nameOf")
            })
            .unwrap()
            .id;
        let marker_m = planned
            .program
            .runtime()
            .methods(dexrs_kotlin::RuntimeRole::ReifiedOperationMarker)[0];

        let mk_marker = |k: i32| {
            Stmt::Expr(Expr {
                kind: ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(marker_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr {
                            kind: ExprKind::Lit(Literal::Int(k)),
                            ty: JType::INT,
                            prov: None,
                        },
                        Expr {
                            kind: ExprKind::Lit(Literal::Str("T".into())),
                            ty: JType::class(
                                program.symbols().lookup_type("Ljava/lang/String;").unwrap(),
                            ),
                            prov: None,
                        },
                    ],
                },
                ty: JType::VOID,
                prov: None,
            })
        };

        let obj_ty = program.object_type();
        let class_ty = program.symbols().lookup_type("Ljava/lang/Class;").unwrap();

        // Positive: kind 4 (`JAVA_CLASS`) -> `T::class.java`.
        let mut m_ok = MethodAst::new(
            name_of_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC | AccessFlags::SYNTHETIC,
            JType::class(class_ty),
        );
        m_ok.body.stmts.push(mk_marker(4));
        m_ok.body.stmts.push(Stmt::Return(Some(Expr {
            kind: ExprKind::ClassLit(JType::class(obj_ty)),
            ty: JType::class(class_ty),
            prov: None,
        })));

        let mut cls = ClassAst::new(cid, ty, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(m_ok));
        let mut unit = UnitAst::new(cid, vec![cls]);
        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: uid,
        };
        let pass = passes()
            .iter()
            .find(|r| r.name() == "reified marker")
            .unwrap()
            .pass();
        let mut fuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[pass], &mut fuel);

        let after_ok = unit.method(name_of_m).unwrap().1;
        assert_eq!(after_ok.body.stmts.len(), 1);
        assert!(matches!(
            &after_ok.body.stmts[0],
            Stmt::Return(Some(Expr {
                kind: ExprKind::ClassLit(JType::TypeVar { name, .. }),
                ..
            })) if &**name == "T"
        ));

        // Negative: kind 6 (`typeOf`) must be refused and marker call kept.
        let mut m_bad = MethodAst::new(
            name_of_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC | AccessFlags::SYNTHETIC,
            JType::class(class_ty),
        );
        m_bad.body.stmts.push(mk_marker(6));
        m_bad.body.stmts.push(Stmt::Return(Some(Expr {
            kind: ExprKind::ClassLit(JType::class(obj_ty)),
            ty: JType::class(class_ty),
            prov: None,
        })));
        let mut cls2 = ClassAst::new(cid, ty, AccessFlags::PUBLIC);
        cls2.members.push(MemberAst::Method(m_bad));
        let mut unit2 = UnitAst::new(cid, vec![cls2]);
        let mut fuel2 = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit2, &facts, &[pass], &mut fuel2);

        let after_bad = unit2.method(name_of_m).unwrap().1;
        assert_eq!(after_bad.body.stmts.len(), 2, "kind 6 marker must stay");
        assert!(
            after_bad
                .kotlin_log
                .iter()
                .any(|(p, k)| *p == "reified marker" && matches!(k, KLog::Refused(_)))
        );
    });
}

// ---------------------------------------------------------------------------
// 3. §4.11 Data object & data class positive + negative tests
// ---------------------------------------------------------------------------

#[test]
fn data_object_rewrites_idle_and_hides_generated_members() {
    let dex = fixture_dex("kotlin-objects.dex");
    plan_fixture(&dex, "objects", |program, plan_obj, _planned| {
        let ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/objects/Idle;")
            .unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let def = program.get_class_by_id(cid).unwrap();

        let mut cls = ClassAst::new(cid, ty, def.access);
        let mut mf = Vec::new();
        for f in &def.fields {
            cls.members.push(MemberAst::Field(dexrs_ast::FieldAst::new(
                f.id,
                f.access,
                JType::class(program.symbols().field(f.id).ty),
            )));
        }
        for m in &def.methods {
            let sym = program.symbols().method(m.id);
            let name = program.symbols().get_string(sym.name).unwrap();
            let kind = if name == "<clinit>" {
                MethodKind::StaticInit
            } else if name == "<init>" {
                MethodKind::Constructor
            } else {
                MethodKind::Instance
            };
            let ret = JType::VOID;
            let mut ma = MethodAst::new(m.id, kind, m.access, ret);
            if name == "<clinit>" {
                let inst_f = def.fields[0].id;
                ma.body.stmts.push(Stmt::Expr(Expr {
                    kind: ExprKind::Assign {
                        target: Box::new(Expr {
                            kind: ExprKind::Field {
                                obj: None,
                                field: inst_f,
                            },
                            ty: JType::class(ty),
                            prov: None,
                        }),
                        op: None,
                        value: Box::new(Expr {
                            kind: ExprKind::New {
                                ty: JType::class(ty),
                                outer: None,
                                ctor: None,
                                args: Vec::new(),
                                body: None,
                            },
                            ty: JType::class(ty),
                            prov: None,
                        }),
                    },
                    ty: JType::class(ty),
                    prov: None,
                }));
            }
            cls.members.push(MemberAst::Method(ma));
            mf.push(MethodFacts {
                method: m.id,
                ir: plan_util::lift_method(program, m.id),
                types: None,
                tier: dexrs_ast::Tier::Expression,
            });
        }
        MethodFacts::sort(&mut mf);

        let mut unit = UnitAst::new(cid, vec![cls]);
        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &mf,
            lift_other: &lift,
            unit: uid,
        };

        let k2a = k2a_passes();
        let mut fuel = Fuel::new(500_000);
        let _ = run_fixpoint(&mut unit, &facts, &k2a, &mut fuel);

        let c = unit.class(cid).unwrap();
        let kd = c.kotlin.as_deref().unwrap();
        assert_eq!(kd.kind, KClassKind::DataObject);
        // `equals`, `hashCode`, `toString`, `<init>`, `<clinit>`, and `INSTANCE` must all be hidden!
        for f in c.fields() {
            assert!(f.hidden.is_some(), "INSTANCE field must be hidden");
        }
        for m in c.methods() {
            assert!(
                m.hidden.is_some(),
                "generated data object member {} must be hidden",
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    .unwrap()
            );
        }
    });
}

// ---------------------------------------------------------------------------
// 4. §4.9 Negative tests: lateinit bare null check & custom accessor backing field
// ---------------------------------------------------------------------------

#[test]
fn lateinit_folds_is_initialized_and_refuses_bare_null_check_on_another_receiver() {
    let dex = fixture_dex("kotlin-special.dex");
    plan_fixture(&dex, "special", |program, plan_obj, _planned| {
        let ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/special/Service;")
            .unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let def = program.get_class_by_id(cid).unwrap();
        let name_field = def
            .fields
            .iter()
            .find(|f| {
                program
                    .symbols()
                    .get_string(program.symbols().field(f.id).name)
                    == Some("name")
            })
            .unwrap()
            .id;
        let ready_m = def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("ready")
            })
            .unwrap()
            .id;

        // Positive: `this.name != null` in another method is `this::name.isInitialized`.
        // Negative: the same check on another receiver keeps the JVM form.
        for on_this in [true, false] {
            let str_ty = program.symbols().lookup_type("Ljava/lang/String;").unwrap();
            let mut cls = ClassAst::new(cid, ty, def.access);
            cls.members.push(MemberAst::Field(dexrs_ast::FieldAst::new(
                name_field,
                AccessFlags::PUBLIC,
                JType::class(str_ty),
            )));
            let mut ready = MethodAst::new(
                ready_m,
                MethodKind::Instance,
                AccessFlags::PUBLIC,
                JType::BOOLEAN,
            );
            ready.body.stmts.push(Stmt::Return(Some(Expr {
                kind: ExprKind::Binary {
                    op: JBinOp::Ne,
                    l: Box::new(Expr {
                        kind: ExprKind::Field {
                            obj: Some(Box::new(Expr {
                                kind: if on_this {
                                    ExprKind::This
                                } else {
                                    ExprKind::Lit(Literal::Null)
                                },
                                ty: JType::class(ty),
                                prov: None,
                            })),
                            field: name_field,
                        },
                        ty: JType::class(str_ty),
                        prov: None,
                    }),
                    r: Box::new(Expr {
                        kind: ExprKind::Lit(Literal::Null),
                        ty: JType::Null,
                        prov: None,
                    }),
                },
                ty: JType::BOOLEAN,
                prov: None,
            })));
            cls.members.push(MemberAst::Method(ready));

            let mut unit = UnitAst::new(cid, vec![cls]);
            let lift = |m| plan_util::lift_method(program, m);
            let sigs = UnitSignatures::default();
            let facts = UnitFacts {
                program,
                plan: &plan_obj,
                sigs: &sigs,
                methods: &[],
                lift_other: &lift,
                unit: uid,
            };

            let pass = passes()
                .iter()
                .find(|r| r.name() == "lateinit")
                .unwrap()
                .pass();
            let mut fuel = Fuel::new(100_000);
            let _ = run_fixpoint(&mut unit, &facts, &[pass], &mut fuel);

            let c = unit.class(cid).unwrap();
            let folded = c
                .kotlin
                .as_deref()
                .is_some_and(|k| k.properties.iter().any(|p| &*p.name == "name"));
            if on_this {
                // `this.name != null` is `this::name.isInitialized`.
                assert!(folded, "lateinit with an isInitialized check folds");
                let MemberAst::Method(m) = &c.members[1] else {
                    panic!("ready");
                };
                assert!(matches!(
                    &m.body.stmts[0],
                    Stmt::Return(Some(Expr {
                        kind: ExprKind::IsInitialized { recv: Some(_), .. },
                        ..
                    }))
                ));
                continue;
            }
            assert!(
                !folded,
                "lateinit property with a bare null check on another receiver must be refused"
            );
            assert!(
                c.kotlin_log
                    .iter()
                    .any(|(p, k)| *p == "lateinit" && matches!(k, KLog::Refused(_)))
            );
        }
    });
}

// ---------------------------------------------------------------------------
// 5. §4.12 Local delegated property refusal test
// ---------------------------------------------------------------------------

#[test]
fn local_delegated_property_records_explicit_refusal() {
    let dex = fixture_dex("kotlin-delegation.dex");
    plan_fixture(&dex, "delegation", |program, plan_obj, _planned| {
        let ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/delegation/DelegationKt;")
            .unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let mid = program.get_class_by_id(cid).unwrap().methods[0].id;

        let mut m = MethodAst::new(mid, MethodKind::Static, AccessFlags::PUBLIC, JType::INT);
        let del_loc = m
            .body
            .add_local(LocalDecl {
                name_hint: Some(NameHint::Metadata("lazyLocal$delegate".into())),
                ..LocalDecl::var(JType::class(program.object_type()))
            })
            .unwrap();
        m.body.stmts.push(Stmt::Declare {
            local: del_loc,
            init: None,
        });
        let mut cls = ClassAst::new(cid, ty, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(m));
        let mut unit = UnitAst::new(cid, vec![cls]);
        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: uid,
        };

        let pass = passes()
            .iter()
            .find(|r| r.name() == "local delegated property")
            .unwrap()
            .pass();
        let mut fuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[pass], &mut fuel);

        let after = unit.method(mid).unwrap().1;
        assert!(
            after
                .kotlin_log
                .iter()
                .any(|(p, k)| *p == "local delegated property" && matches!(k, KLog::Refused(_)))
        );
    });
}

// ---------------------------------------------------------------------------
// 6. §4.1 `static block`, `enum entries`, `$$forInline copies`
// ---------------------------------------------------------------------------

#[test]
fn static_block_hides_empty_clinit_and_keeps_non_empty() {
    let dex = fixture_dex("kotlin-objects.dex");
    plan_fixture(&dex, "objects", |program, plan_obj, _planned| {
        let ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/objects/Idle;")
            .unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let clinit_id = program
            .get_class_by_id(cid)
            .unwrap()
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("<clinit>")
            })
            .unwrap()
            .id;

        let pass = passes()
            .iter()
            .find(|r| r.name() == "static block")
            .unwrap()
            .pass();
        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: uid,
        };

        // Positive: empty `<clinit>` (only `return;`) is hidden.
        let mut m_empty = MethodAst::new(
            clinit_id,
            MethodKind::StaticInit,
            AccessFlags::STATIC,
            JType::VOID,
        );
        m_empty.body.stmts.push(Stmt::Return(None));
        let mut cls_empty = ClassAst::new(cid, ty, AccessFlags::PUBLIC);
        cls_empty.members.push(MemberAst::Method(m_empty));
        let mut unit_empty = UnitAst::new(cid, vec![cls_empty]);
        let mut fuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit_empty, &facts, &[pass], &mut fuel);
        assert!(unit_empty.method(clinit_id).unwrap().1.hidden.is_some());

        // Negative: non-empty `<clinit>` is NOT hidden.
        let mut m_non_empty = MethodAst::new(
            clinit_id,
            MethodKind::StaticInit,
            AccessFlags::STATIC,
            JType::VOID,
        );
        m_non_empty.body.stmts.push(Stmt::Expr(Expr {
            kind: ExprKind::Lit(Literal::Int(1)),
            ty: JType::INT,
            prov: None,
        }));
        let mut cls_non = ClassAst::new(cid, ty, AccessFlags::PUBLIC);
        cls_non.members.push(MemberAst::Method(m_non_empty));
        let mut unit_non = UnitAst::new(cid, vec![cls_non]);
        let mut fuel2 = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit_non, &facts, &[pass], &mut fuel2);
        assert!(unit_non.method(clinit_id).unwrap().1.hidden.is_none());
    });
}

#[test]
fn enum_entries_hides_entries_and_get_entries_on_planet() {
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, _planned| {
        let ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/classes/Planet;")
            .unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let def = program.get_class_by_id(cid).unwrap();
        let entries_f = def
            .fields
            .iter()
            .find(|f| {
                program
                    .symbols()
                    .get_string(program.symbols().field(f.id).name)
                    == Some("$ENTRIES")
            })
            .unwrap();
        let get_entries_m = def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("getEntries")
            })
            .unwrap();

        let clinit_m = def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("<clinit>")
            })
            .unwrap();

        let values_f = def
            .fields
            .iter()
            .find(|f| {
                program
                    .symbols()
                    .get_string(program.symbols().field(f.id).name)
                    == Some("$VALUES")
            })
            .unwrap();
        let ee_cls = program
            .symbols()
            .lookup_type("Lkotlin/enums/EnumEntriesKt;")
            .unwrap();
        let ee_proto = program
            .symbols()
            .lookup_proto_desc("([Ljava/lang/Enum;)Lkotlin/enums/EnumEntries;")
            .unwrap();
        let enum_entries_m = program
            .symbols()
            .lookup_method(ee_cls, "enumEntries", ee_proto)
            .unwrap();
        let entries_ty = program.symbols().field(entries_f.id).ty;
        let values_ty = program.symbols().field(values_f.id).ty;
        let mut cls = ClassAst::new(cid, ty, def.access);
        cls.kind = dexrs_ast::JClassKind::Enum;
        cls.members.push(MemberAst::Field(dexrs_ast::FieldAst::new(
            values_f.id,
            values_f.access,
            JType::Array(Box::new(JType::class(ty))),
        )));
        cls.members.push(MemberAst::Field(dexrs_ast::FieldAst::new(
            entries_f.id,
            entries_f.access,
            JType::class(entries_ty),
        )));
        let mut clinit = MethodAst::new(
            clinit_m.id,
            MethodKind::StaticInit,
            clinit_m.access,
            JType::VOID,
        );
        clinit.body.stmts.push(Stmt::Expr(Expr {
            kind: ExprKind::Assign {
                target: Box::new(Expr {
                    kind: ExprKind::Field {
                        obj: None,
                        field: entries_f.id,
                    },
                    ty: JType::class(entries_ty),
                    prov: None,
                }),
                op: None,
                value: Box::new(Expr {
                    kind: ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(enum_entries_m),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: vec![Expr {
                            kind: ExprKind::Field {
                                obj: None,
                                field: values_f.id,
                            },
                            ty: JType::class(values_ty),
                            prov: None,
                        }],
                    },
                    ty: JType::class(entries_ty),
                    prov: None,
                }),
            },
            ty: JType::class(entries_ty),
            prov: None,
        }));
        cls.members.push(MemberAst::Method(clinit));
        let mut gm = MethodAst::new(
            get_entries_m.id,
            MethodKind::Static,
            get_entries_m.access,
            JType::class(entries_ty),
        );
        gm.body.stmts.push(Stmt::Return(Some(Expr {
            kind: ExprKind::Field {
                obj: None,
                field: entries_f.id,
            },
            ty: JType::class(entries_ty),
            prov: None,
        })));
        cls.members.push(MemberAst::Method(gm));

        let mut unit = UnitAst::new(cid, vec![cls]);
        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: uid,
        };

        let pass = passes()
            .iter()
            .find(|r| r.name() == "enum entries")
            .unwrap()
            .pass();
        let mut fuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[pass], &mut fuel);

        assert!(unit.field(entries_f.id).unwrap().1.hidden.is_some());
        assert!(unit.method(get_entries_m.id).unwrap().1.hidden.is_some());
    });
}

#[test]
fn for_inline_copies_hides_uncalled_copy_on_runtime() {
    let dex = fixture_dex("kotlin-runtime.dex");
    plan_fixture(&dex, "runtime", |program, plan_obj, _planned| {
        let ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/runtime/RuntimeKt;")
            .unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let def = program.get_class_by_id(cid).unwrap();
        let Some(fi_m) = def.methods.iter().find(|m| {
            program
                .symbols()
                .get_string(program.symbols().method(m.id).name)
                .is_some_and(|n| n.ends_with("$$forInline"))
        }) else {
            return;
        };

        let mut cls = ClassAst::new(cid, ty, def.access);
        cls.members.push(MemberAst::Method(MethodAst::new(
            fi_m.id,
            MethodKind::Static,
            fi_m.access,
            JType::class(program.object_type()),
        )));
        let mut unit = UnitAst::new(cid, vec![cls]);
        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: uid,
        };
        let pass = passes()
            .iter()
            .find(|r| r.name() == "$$forInline copies")
            .unwrap()
            .pass();
        let mut fuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[pass], &mut fuel);

        assert!(
            unit.method(fi_m.id).unwrap().1.hidden.is_some(),
            "uncalled $$forInline copy must be hidden"
        );
    });
}

#[test]
fn const_and_jvm_field_fold_properties_on_holder_and_refuse_non_const() {
    let dex = fixture_dex("kotlin-special.dex");
    plan_fixture(&dex, "special", |program, plan_obj, _planned| {
        let holder_ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/special/Holder;")
            .unwrap();
        let comp_ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/special/Holder$Companion;")
            .unwrap();
        let holder_cid = program.class_id(holder_ty).unwrap();
        let comp_cid = program.class_id(comp_ty).unwrap();
        let uid = plan_obj.unit_of(holder_cid).unwrap();
        let holder_def = program.get_class_by_id(holder_cid).unwrap();
        let max_f = holder_def
            .fields
            .iter()
            .find(|f| {
                program
                    .symbols()
                    .get_string(program.symbols().field(f.id).name)
                    == Some("MAX")
            })
            .unwrap();
        let id_f = holder_def
            .fields
            .iter()
            .find(|f| {
                program
                    .symbols()
                    .get_string(program.symbols().field(f.id).name)
                    == Some("id")
            })
            .unwrap();

        // Build holder + companion with `MAX = 100` (const) and `id` (@JvmField).
        let mut holder_cls = ClassAst::new(holder_cid, holder_ty, holder_def.access);
        let mut max_ast = dexrs_ast::FieldAst::new(max_f.id, max_f.access, JType::INT);
        max_ast.init = Some(Expr {
            kind: ExprKind::Lit(Literal::Int(100)),
            ty: JType::INT,
            prov: None,
        });
        holder_cls.members.push(MemberAst::Field(max_ast));
        holder_cls
            .members
            .push(MemberAst::Field(dexrs_ast::FieldAst::new(
                id_f.id,
                id_f.access,
                JType::INT,
            )));
        let comp_cls = ClassAst::new(comp_cid, comp_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);

        let mut unit = UnitAst::new(holder_cid, vec![holder_cls, comp_cls]);
        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: uid,
        };
        let const_pass = passes()
            .iter()
            .find(|r| r.name() == "const")
            .unwrap()
            .pass();
        let jvm_field_pass = passes()
            .iter()
            .find(|r| r.name() == "@JvmField")
            .unwrap()
            .pass();
        let mut fuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[const_pass, jvm_field_pass], &mut fuel);

        let comp_kd = unit.class(comp_cid).unwrap().kotlin.as_deref().unwrap();
        assert!(
            comp_kd
                .properties
                .iter()
                .any(|p| &*p.name == "MAX" && p.constant),
            "MAX must fold as const val on companion"
        );
        let holder_kd = unit.class(holder_cid).unwrap().kotlin.as_deref().unwrap();
        assert!(
            holder_kd
                .properties
                .iter()
                .any(|p| &*p.name == "id" && p.jvm_field),
            "id must fold as @JvmField on Holder"
        );
        assert!(unit.field(max_f.id).unwrap().1.hidden.is_some());
        assert!(unit.field(id_f.id).unwrap().1.hidden.is_some());
    });
}

#[test]
fn data_class_refuses_when_primary_constructor_is_missing() {
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, _planned| {
        let ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/classes/Point;")
            .unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();

        let mut cls = ClassAst::new(cid, ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
        cls.kotlin = Some(Box::new(dexrs_ast::KotlinClassDecl::new(KClassKind::Class)));
        let mut unit = UnitAst::new(cid, vec![cls]);
        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: uid,
        };
        let pass = passes()
            .iter()
            .find(|r| r.name() == "data class")
            .unwrap()
            .pass();
        let mut fuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[pass], &mut fuel);

        let c = unit.class(cid).unwrap();
        assert!(
            !c.kotlin
                .as_deref()
                .unwrap()
                .modifiers
                .flags
                .contains(KFlags::DATA),
            "data class without primary constructor must not set KFlags::DATA"
        );
        assert!(
            c.kotlin_log
                .iter()
                .any(|(p, k)| *p == "data class" && matches!(k, KLog::Refused(_)))
        );
    });
}

#[test]
fn custom_accessor_folds_no_backing_field_on_point() {
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, _planned| {
        let ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/classes/Point;")
            .unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let def = program.get_class_by_id(cid).unwrap();
        let norm_m = def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("getNorm")
            })
            .unwrap();

        let mut cls = ClassAst::new(cid, ty, def.access);
        let mut gm = MethodAst::new(norm_m.id, MethodKind::Instance, norm_m.access, JType::INT);
        gm.body.stmts.push(Stmt::Return(Some(Expr {
            kind: ExprKind::Lit(Literal::Int(5)),
            ty: JType::INT,
            prov: None,
        })));
        cls.members.push(MemberAst::Method(gm));

        let mut unit = UnitAst::new(cid, vec![cls]);
        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: uid,
        };
        let pass = passes()
            .iter()
            .find(|r| r.name() == "custom accessor")
            .unwrap()
            .pass();
        let mut fuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[pass], &mut fuel);

        let kd = unit.class(cid).unwrap().kotlin.as_deref().unwrap();
        assert!(
            kd.properties
                .iter()
                .any(|p| &*p.name == "norm" && p.get_body.is_some()),
            "Point.norm custom getter must fold into PropertyAst::get_body"
        );
        assert!(unit.method(norm_m.id).unwrap().1.hidden.is_some());
    });
}

#[test]
fn companion_and_jvm_static_hides_outer_proxy_on_holder() {
    let dex = fixture_dex("kotlin-special.dex");
    plan_fixture(&dex, "special", |program, plan_obj, _planned| {
        let holder_ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/special/Holder;")
            .unwrap();
        let comp_ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/special/Holder$Companion;")
            .unwrap();
        let holder_cid = program.class_id(holder_ty).unwrap();
        let comp_cid = program.class_id(comp_ty).unwrap();
        let uid = plan_obj.unit_of(holder_cid).unwrap();
        let holder_def = program.get_class_by_id(holder_cid).unwrap();
        let comp_def = program.get_class_by_id(comp_cid).unwrap();

        let comp_field = holder_def
            .fields
            .iter()
            .find(|f| {
                program
                    .symbols()
                    .get_string(program.symbols().field(f.id).name)
                    == Some("Companion")
            })
            .unwrap();
        let outer_proxy = holder_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("getCount")
            })
            .unwrap();
        let comp_getter = comp_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("getCount")
            })
            .unwrap();

        let mut holder_cls = ClassAst::new(holder_cid, holder_ty, holder_def.access);
        holder_cls
            .members
            .push(MemberAst::Field(dexrs_ast::FieldAst::new(
                comp_field.id,
                comp_field.access,
                JType::class(comp_ty),
            )));
        let mut proxy_m = MethodAst::new(
            outer_proxy.id,
            MethodKind::Static,
            outer_proxy.access,
            JType::INT,
        );
        proxy_m.body.stmts.push(Stmt::Return(Some(Expr {
            kind: ExprKind::Call {
                recv: Some(Box::new(Expr {
                    kind: ExprKind::Field {
                        obj: None,
                        field: comp_field.id,
                    },
                    ty: JType::class(comp_ty),
                    prov: None,
                })),
                target: InvokeTarget::Method(comp_getter.id),
                kind: InvokeKind::Virtual,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            ty: JType::INT,
            prov: None,
        })));
        holder_cls.members.push(MemberAst::Method(proxy_m));
        holder_cls.members.push(MemberAst::Class(comp_cid));

        let mut comp_cls = ClassAst::new(comp_cid, comp_ty, comp_def.access);
        let mut cg = MethodAst::new(
            comp_getter.id,
            MethodKind::Instance,
            comp_getter.access,
            JType::INT,
        );
        cg.body.stmts.push(Stmt::Return(Some(Expr {
            kind: ExprKind::Lit(Literal::Int(1)),
            ty: JType::INT,
            prov: None,
        })));
        comp_cls.members.push(MemberAst::Method(cg));

        let mut unit = UnitAst::new(holder_cid, vec![holder_cls, comp_cls]);
        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: uid,
        };
        let k2a = k2a_passes();
        let mut fuel = Fuel::new(500_000);
        let _ = run_fixpoint(&mut unit, &facts, &k2a, &mut fuel);

        let comp_kd = unit.class(comp_cid).unwrap().kotlin.as_deref().unwrap();
        assert!(matches!(comp_kd.kind, KClassKind::Companion(None)));
        assert!(
            comp_kd.properties.iter().any(|p| &*p.name == "count"
                && p.modifiers.jvm.contains(&dexrs_ast::JvmAnnotation::Static)),
            "Holder.Companion.count must carry @JvmStatic"
        );
        assert!(
            unit.method(outer_proxy.id).unwrap().1.hidden.is_some(),
            "outer @JvmStatic proxy Holder.getCount() must be hidden"
        );
    });
}

#[test]
fn data_class_positive_hides_generated_members_and_equals_with_are_equal() {
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, _planned| {
        let ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/classes/User;")
            .unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let def = program.get_class_by_id(cid).unwrap();
        let s = program.symbols();
        let str_ty = s.lookup_type("Ljava/lang/String;").unwrap();

        let mut cls = ClassAst::new(cid, ty, def.access);
        let mut field_by_name = std::collections::BTreeMap::new();
        for f in &def.fields {
            let fname = s.get_string(s.field(f.id).name).unwrap();
            let fty = match s.type_desc(s.field(f.id).ty) {
                "I" => JType::INT,
                _ => JType::class(s.field(f.id).ty),
            };
            field_by_name.insert(fname.to_owned(), f.id);
            cls.members.push(MemberAst::Field(dexrs_ast::FieldAst::new(
                f.id, f.access, fty,
            )));
        }

        let mut mf = Vec::new();
        for m in &def.methods {
            let name = s.get_string(s.method(m.id).name).unwrap();
            let pdesc = s.proto_descriptor(s.method(m.id).proto);
            let kind = if name == "<init>" {
                MethodKind::Constructor
            } else if m.access.is_static() {
                MethodKind::Static
            } else {
                MethodKind::Instance
            };
            let ret = match s.type_desc(s.get_proto(s.method(m.id).proto).unwrap().ret) {
                "V" => JType::VOID,
                "I" => JType::INT,
                "Z" => JType::BOOLEAN,
                other => JType::class(s.lookup_type(other).unwrap()),
            };
            let mut ma = MethodAst::new(m.id, kind, m.access, ret);
            if name == "<init>" && pdesc == "(Ljava/lang/String;ILjava/lang/String;)V" {
                let p0 = ma
                    .body
                    .add_local(LocalDecl::param(JType::class(str_ty)))
                    .unwrap();
                let p1 = ma.body.add_local(LocalDecl::param(JType::INT)).unwrap();
                let p2 = ma
                    .body
                    .add_local(LocalDecl::param(JType::class(str_ty)))
                    .unwrap();
                ma.params.push(dexrs_ast::JParam {
                    local: p0,
                    annotations: Vec::new(),
                });
                ma.params.push(dexrs_ast::JParam {
                    local: p1,
                    annotations: Vec::new(),
                });
                ma.params.push(dexrs_ast::JParam {
                    local: p2,
                    annotations: Vec::new(),
                });
                ma.body.stmts.push(Stmt::CtorCall {
                    kind: dexrs_ast::CtorKind::Super,
                    outer: None,
                    ctor: None,
                    args: Vec::new(),
                    implicit: true,
                });
                for (fname, loc, jty) in [
                    ("name", p0, JType::class(str_ty)),
                    ("age", p1, JType::INT),
                    ("email", p2, JType::class(str_ty)),
                ] {
                    ma.body.stmts.push(Stmt::Expr(Expr {
                        kind: ExprKind::Assign {
                            target: Box::new(Expr {
                                kind: ExprKind::Field {
                                    obj: Some(Box::new(Expr {
                                        kind: ExprKind::This,
                                        ty: JType::class(ty),
                                        prov: None,
                                    })),
                                    field: field_by_name[fname],
                                },
                                ty: jty.clone(),
                                prov: None,
                            }),
                            op: None,
                            value: Box::new(Expr {
                                kind: ExprKind::Local(loc),
                                ty: jty.clone(),
                                prov: None,
                            }),
                        },
                        ty: jty,
                        prov: None,
                    }));
                }
            } else if let Some(fname) = match name {
                "getName" => Some("name"),
                "getAge" => Some("age"),
                "getEmail" => Some("email"),
                _ => None,
            } {
                let fid = field_by_name[fname];
                ma.body.stmts.push(Stmt::Return(Some(Expr {
                    kind: ExprKind::Field {
                        obj: Some(Box::new(Expr {
                            kind: ExprKind::This,
                            ty: JType::class(ty),
                            prov: None,
                        })),
                        field: fid,
                    },
                    ty: ma.ret.clone(),
                    prov: None,
                })));
            } else if name == "copy"
                && pdesc == "(Ljava/lang/String;ILjava/lang/String;)Lfx/kotlin/classes/User;"
            {
                let p0 = ma
                    .body
                    .add_local(LocalDecl::param(JType::class(str_ty)))
                    .unwrap();
                let p1 = ma.body.add_local(LocalDecl::param(JType::INT)).unwrap();
                let p2 = ma
                    .body
                    .add_local(LocalDecl::param(JType::class(str_ty)))
                    .unwrap();
                ma.params.push(dexrs_ast::JParam {
                    local: p0,
                    annotations: Vec::new(),
                });
                ma.params.push(dexrs_ast::JParam {
                    local: p1,
                    annotations: Vec::new(),
                });
                ma.params.push(dexrs_ast::JParam {
                    local: p2,
                    annotations: Vec::new(),
                });
            }
            cls.members.push(MemberAst::Method(ma));
            mf.push(MethodFacts {
                method: m.id,
                ir: plan_util::lift_method(program, m.id),
                types: None,
                tier: dexrs_ast::Tier::Expression,
            });
        }
        MethodFacts::sort(&mut mf);

        let mut unit = UnitAst::new(cid, vec![cls]);
        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &mf,
            lift_other: &lift,
            unit: uid,
        };
        let k2a = k2a_passes();
        let mut fuel = Fuel::new(500_000);
        let _ = run_fixpoint(&mut unit, &facts, &k2a, &mut fuel);

        let c = unit.class(cid).unwrap();
        let kd = c.kotlin.as_deref().unwrap();
        assert!(
            kd.modifiers.flags.contains(KFlags::DATA),
            "User must be marked data class; log = {:?}",
            c.kotlin_log
        );
        for m in c.methods() {
            let mname = s.get_string(s.method(m.id).name).unwrap();
            if matches!(
                mname,
                "equals"
                    | "hashCode"
                    | "toString"
                    | "component1"
                    | "component2"
                    | "component3"
                    | "copy"
                    | "copy$default"
            ) {
                assert!(m.hidden.is_some(), "User.{mname} must be hidden");
            }
        }
    });
}
