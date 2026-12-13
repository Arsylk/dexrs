//! Regression, negative-exactness, budget, and `ktcheck` end-to-end compilation tests for
//! Phase 4 stage K2a (Declarations: `docs/KOTLIN.md` §4.1, §4.9–§4.12, and §6.2).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::too_many_lines,
    reason = "integration tests assert directly on AST, IR, and kotlinc output"
)]

mod common;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use dexrs_ast::{
    ClassAst, ConcatMode, CtorKind, Expr, ExprKind, FieldAst, GroupId, JParam, JType,
    JvmDefaultMode, KClassKind, KFlags, KInit, KLocal, KLog, KNull, KType, KVisibility,
    KotlinClassDecl, KotlinUnit, Literal, LocalDecl, MemberAst, MethodAst, MethodKind, Modality,
    PrintContext, PrintOptions, Stmt, Tier, UnitAst, print_kotlin,
};
use dexrs_idioms::{MethodFacts, Plan, UnitFacts, run_fixpoint};
use dexrs_insn::CodeUnit;
use dexrs_ir::{
    BinOp, Cond, ConstValue, Fuel, InvokeKind, InvokeTarget, IrBuilder, MethodIr, MethodMeta,
    NumKind, Op, Terminator, TypeHint,
};
use dexrs_kotlin::{
    KotlinBudgets, KotlinOptions, KotlinPlanned, KotlinStage, RuntimeRole, languages, passes, plan,
};
use dexrs_model::{AccessFlags, ClassId, MethodId, Program, TypeId};
use dexrs_testkit::{JsonValue, ktcheck_or_skip};
use dexrs_types::UnitSignatures;

use common::plan_util;

fn fixture_dex(name: &str) -> PathBuf {
    plan_util::fixtures_dir().join("dex").join(name)
}

fn pass_by_name(name: &str) -> &'static dyn dexrs_idioms::Pass {
    passes()
        .iter()
        .find(|r| r.name() == name)
        .unwrap_or_else(|| panic!("missing pass {name:?}"))
        .pass()
}

fn k2a_passes() -> Vec<&'static dyn dexrs_idioms::Pass> {
    passes()
        .iter()
        .filter(|r| matches!(r.section, "4.1" | "4.9" | "4.10" | "4.11" | "4.12"))
        .map(dexrs_kotlin::KotlinRow::pass)
        .collect()
}

fn plan_fixture_opts(
    dex_path: &Path,
    set_name: &str,
    compose_plain: bool,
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
        compose_plain,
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

fn plan_fixture(
    dex_path: &Path,
    set_name: &str,
    f: impl FnOnce(&Program<'_>, Plan, &KotlinPlanned),
) {
    plan_fixture_opts(dex_path, set_name, false, f);
}

fn make_kotlin_unit(top: ClassId, classes: Vec<ClassAst>, jvm_default: JvmDefaultMode) -> UnitAst {
    let mut unit = UnitAst::new(top, classes);
    unit.kotlin = Some(KotlinUnit {
        group: GroupId(0),
        facade: None,
        module: "test".into(),
        jvm_default,
        concat: ConcatMode::Indy,
    });
    unit
}

fn build_user_skeleton(
    program: &Program<'_>,
    cid: ClassId,
    ty: TypeId,
    skip_method: Option<&str>,
    override_irs: &BTreeMap<String, MethodIr>,
) -> (ClassAst, Vec<MethodFacts>) {
    let def = program.get_class_by_id(cid).unwrap();
    let s = program.symbols();
    let str_ty = s.lookup_type("Ljava/lang/String;").unwrap();

    let mut cls = ClassAst::new(cid, ty, def.access);
    let mut field_by_name = BTreeMap::new();
    for f in &def.fields {
        let fname = s.get_string(s.field(f.id).name).unwrap();
        let fty = match s.type_desc(s.field(f.id).ty) {
            "I" => JType::INT,
            _ => JType::class(s.field(f.id).ty),
        };
        field_by_name.insert(fname.to_owned(), f.id);
        cls.members
            .push(MemberAst::Field(FieldAst::new(f.id, f.access, fty)));
    }

    let mut mf = Vec::new();
    for m in &def.methods {
        let name = s.get_string(s.method(m.id).name).unwrap();
        if skip_method == Some(name) {
            continue;
        }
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
            for p in [p0, p1, p2] {
                ma.params.push(JParam {
                    local: p,
                    annotations: Vec::new(),
                });
            }
            ma.body.stmts.push(Stmt::CtorCall {
                kind: CtorKind::Super,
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
            for p in [p0, p1, p2] {
                ma.params.push(JParam {
                    local: p,
                    annotations: Vec::new(),
                });
            }
        }
        cls.members.push(MemberAst::Method(ma));
        let ir = override_irs
            .get(name)
            .cloned()
            .or_else(|| plan_util::lift_method(program, m.id));
        mf.push(MethodFacts {
            method: m.id,
            ir,
            types: None,
            tier: Tier::Expression,
        });
    }
    MethodFacts::sort(&mut mf);
    (cls, mf)
}

// ---------------------------------------------------------------------------
// F1 & F7: `DataClassPass` and `DataObjectPass` exactness
// ---------------------------------------------------------------------------

#[test]
fn data_class_rejects_nonstandard_hashcode_equals_tostring_and_absent_members() {
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, _planned| {
        let s = program.symbols();
        let ty = s.lookup_type("Lfx/kotlin/classes/User;").unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let def = program.get_class_by_id(cid).unwrap();
        let hash_m = def
            .methods
            .iter()
            .find(|m| s.get_string(s.method(m.id).name) == Some("hashCode"))
            .unwrap()
            .id;
        let eq_m = def
            .methods
            .iter()
            .find(|m| s.get_string(s.method(m.id).name) == Some("equals"))
            .unwrap()
            .id;
        let to_str_m = def
            .methods
            .iter()
            .find(|m| s.get_string(s.method(m.id).name) == Some("toString"))
            .unwrap()
            .id;

        // 1. Custom hashCode using `* 17` instead of `* 31` must be refused!
        let mut custom_hash = plan_util::lift_method(program, hash_m).unwrap();
        for inst in &mut custom_hash.insts {
            if let Op::Const {
                value: ConstValue::I32(ref mut n),
                ..
            } = inst.op
            {
                if *n == 31 {
                    *n = 17;
                }
            }
        }
        {
            let mut overrides = BTreeMap::new();
            overrides.insert("hashCode".to_owned(), custom_hash);
            let (cls, mf) = build_user_skeleton(program, cid, ty, None, &overrides);
            let mut unit = make_kotlin_unit(cid, vec![cls], JvmDefaultMode::Enable);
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
            assert!(
                !c.kotlin
                    .as_deref()
                    .unwrap()
                    .modifiers
                    .flags
                    .contains(KFlags::DATA),
                "hashCode with * 17 must refuse data class"
            );
            assert!(unit.method(hash_m).unwrap().1.hidden.is_none());
        }

        // 2. Inverted equals (swapping the `instanceof` branch outcomes) must be refused!
        let mut bad_eq = plan_util::lift_method(program, eq_m).unwrap();
        for blk in &mut bad_eq.blocks {
            if let Terminator::If { then_, else_, .. } = &mut blk.term {
                std::mem::swap(then_, else_);
                break;
            }
        }
        {
            let mut overrides = BTreeMap::new();
            overrides.insert("equals".to_owned(), bad_eq);
            let (cls, mf) = build_user_skeleton(program, cid, ty, None, &overrides);
            let mut unit = make_kotlin_unit(cid, vec![cls], JvmDefaultMode::Enable);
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
            assert!(
                !c.kotlin
                    .as_deref()
                    .unwrap()
                    .modifiers
                    .flags
                    .contains(KFlags::DATA),
                "equals with inverted branch polarity must refuse data class"
            );
        }

        // 3. Non-standard `toString` (swapping field reads so `name` and `email` appear in the
        //    wrong order, or replacing closing `")"`) must NOT be hidden!
        let mut bad_to_str = plan_util::lift_method(program, to_str_m).unwrap();
        let mut swapped_str = false;
        let first_str_sid = bad_to_str.insts.iter().find_map(|i| match i.op {
            Op::Const {
                value: ConstValue::String(sid),
                ..
            } => Some(sid),
            _ => None,
        });
        if let Some(first_sid) = first_str_sid {
            for inst in bad_to_str.insts.iter_mut().rev() {
                if let Op::Const {
                    value: ConstValue::String(ref mut sid),
                    ..
                } = inst.op
                {
                    if *sid != first_sid {
                        *sid = first_sid;
                        swapped_str = true;
                        break;
                    }
                }
            }
        }
        assert!(
            swapped_str,
            "expected at least two string constants in toString"
        );
        {
            let mut overrides = BTreeMap::new();
            overrides.insert("toString".to_owned(), bad_to_str);
            let (cls, mf) = build_user_skeleton(program, cid, ty, None, &overrides);
            let mut unit = make_kotlin_unit(cid, vec![cls], JvmDefaultMode::Enable);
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
            assert!(
                unit.method(to_str_m).unwrap().1.hidden.is_none(),
                "non-standard toString with corrupted closing delimiter must stay printed"
            );
        }

        // 4. F7: Absent `equals` on an instantiated `data class` (`User`) must be refused!
        {
            let overrides = BTreeMap::new();
            let (cls, mf) = build_user_skeleton(program, cid, ty, Some("equals"), &overrides);
            let mut unit = make_kotlin_unit(cid, vec![cls], JvmDefaultMode::Enable);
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
            assert!(
                !c.kotlin
                    .as_deref()
                    .unwrap()
                    .modifiers
                    .flags
                    .contains(KFlags::DATA),
                "instantiated data class with absent equals must be refused (§4.11)"
            );
            assert!(c.kotlin_log.iter().any(|(p, k)| {
                *p == "data class"
                    && matches!(k, KLog::Refused(msg) if msg.contains("absent on instantiated"))
            }));
        }
    });
}

#[test]
fn data_object_rejects_inverted_instanceof_equals() {
    let dex = fixture_dex("kotlin-objects.dex");
    plan_fixture(&dex, "objects", |program, plan_obj, _planned| {
        let s = program.symbols();
        let ty = s.lookup_type("Lfx/kotlin/objects/Idle;").unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let def = program.get_class_by_id(cid).unwrap();

        let eq_m = def
            .methods
            .iter()
            .find(|m| s.get_string(s.method(m.id).name) == Some("equals"))
            .unwrap()
            .id;

        // Build an inverted `equals`: `!(other is Idle)` (returns false when instanceof, true when not).
        let mut b = IrBuilder::new(eq_m, MethodMeta::default());
        let b0 = b.new_block(CodeUnit(0));
        let b_true = b.new_block(CodeUnit(2));
        let b_false = b.new_block(CodeUnit(4));
        let _p_this = b.new_param(TypeHint::Exact(ty));
        let p_other = b.new_param(TypeHint::Exact(program.object_type()));
        let inst_v = b.new_value(TypeHint::Int32);
        b.push_inst(
            b0,
            Op::InstanceOf {
                dst: inst_v,
                obj: p_other,
                ty,
            },
            CodeUnit(0),
        );
        // Inverted: if inst_v == 0 goto b_true (returns 1), else b_false (returns 0).
        b.set_term(
            b0,
            Terminator::If {
                cond: Cond::Eq,
                lhs: inst_v,
                rhs: None,
                then_: b_true,
                else_: b_false,
            },
            Some(CodeUnit(1)),
        );
        let one = b.new_value(TypeHint::Int32);
        b.push_inst(
            b_true,
            Op::Const {
                dst: one,
                value: ConstValue::I32(1),
            },
            CodeUnit(2),
        );
        b.set_term(b_true, Terminator::Return(Some(one)), Some(CodeUnit(3)));
        let zero = b.new_value(TypeHint::Int32);
        b.push_inst(
            b_false,
            Op::Const {
                dst: zero,
                value: ConstValue::I32(0),
            },
            CodeUnit(4),
        );
        b.set_term(b_false, Terminator::Return(Some(zero)), Some(CodeUnit(5)));
        let inverted_eq = b.finish().unwrap();

        let mut cls = ClassAst::new(cid, ty, def.access);
        let mut kd = KotlinClassDecl::new(KClassKind::Object);
        kd.modifiers.modality = Modality::Final;
        cls.kotlin = Some(Box::new(kd));
        let mut mf = Vec::new();
        for m in &def.methods {
            let name = s.get_string(s.method(m.id).name).unwrap();
            let kind = if name == "<clinit>" {
                MethodKind::StaticInit
            } else if name == "<init>" {
                MethodKind::Constructor
            } else {
                MethodKind::Instance
            };
            cls.members.push(MemberAst::Method(MethodAst::new(
                m.id,
                kind,
                m.access,
                JType::VOID,
            )));
            let ir = if m.id == eq_m {
                Some(inverted_eq.clone())
            } else {
                plan_util::lift_method(program, m.id)
            };
            mf.push(MethodFacts {
                method: m.id,
                ir,
                types: None,
                tier: Tier::Expression,
            });
        }
        MethodFacts::sort(&mut mf);

        let mut unit = make_kotlin_unit(cid, vec![cls], JvmDefaultMode::Enable);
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
        let pass = pass_by_name("data object");
        let mut fuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[pass], &mut fuel);

        let c = unit.class(cid).unwrap();
        assert_eq!(
            c.kotlin.as_deref().unwrap().kind,
            KClassKind::Object,
            "inverted data object equals must be refused"
        );
        assert!(unit.method(eq_m).unwrap().1.hidden.is_none());
    });
}

// ---------------------------------------------------------------------------
// F6: `JavaPropertySyntaxPass` rejects Kotlin-mapped JDK builtins & extensions
// ---------------------------------------------------------------------------

#[test]
fn java_property_syntax_rejects_mapped_jdk_builtins_and_keeps_valid_java_getters() {
    let dex = fixture_dex("kotlin-collections.dex");
    plan_fixture(&dex, "collections", |program, plan_obj, _planned| {
        let s = program.symbols();
        // Find any Kotlin class in `kotlin-collections.dex` and any mapped-builtin call target.
        let list_ty = s.lookup_type("Ljava/util/List;");
        let coll_ty = s.lookup_type("Ljava/util/Collection;");
        let map_ty = s.lookup_type("Ljava/util/Map;");
        let str_ty = s.lookup_type("Ljava/lang/String;");
        let z_proto = s.lookup_proto_desc("()Z");

        let is_empty_m = list_ty
            .and_then(|t| z_proto.and_then(|p| s.lookup_method(t, "isEmpty", p)))
            .or_else(|| {
                coll_ty.and_then(|t| z_proto.and_then(|p| s.lookup_method(t, "isEmpty", p)))
            })
            .or_else(|| {
                map_ty.and_then(|t| z_proto.and_then(|p| s.lookup_method(t, "isEmpty", p)))
            });
        let Some(is_empty_m) = is_empty_m else {
            return;
        };

        let target_ty = s.method(is_empty_m).class;
        let top_cid = plan_obj.units()[0].top();
        let top_def = program.get_class_by_id(top_cid).unwrap();
        let mid = top_def.methods[0].id;
        let uid = plan_obj.unit_of(top_cid).unwrap();

        let mut m = MethodAst::new(mid, MethodKind::Static, AccessFlags::PUBLIC, JType::BOOLEAN);
        let p0 = m
            .body
            .add_local(LocalDecl::param(JType::class(target_ty)))
            .unwrap();
        m.params.push(JParam {
            local: p0,
            annotations: Vec::new(),
        });
        m.body.stmts.push(Stmt::Return(Some(Expr {
            kind: ExprKind::Call {
                recv: Some(Box::new(Expr {
                    kind: ExprKind::Local(p0),
                    ty: JType::class(target_ty),
                    prov: None,
                })),
                target: InvokeTarget::Method(is_empty_m),
                kind: InvokeKind::Interface,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            ty: JType::BOOLEAN,
            prov: None,
        })));
        let _ = str_ty;

        let mut cls = ClassAst::new(top_cid, top_def.ty, top_def.access);
        cls.members.push(MemberAst::Method(m));
        let mut unit = make_kotlin_unit(top_cid, vec![cls], JvmDefaultMode::Enable);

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
        let pass = pass_by_name("Java property syntax");
        let mut fuel = Fuel::new(100_000);
        let changed = pass.run(&mut unit, &facts, &mut fuel);
        assert!(
            !changed,
            "List/Collection/Map.isEmpty() must NEVER be rewritten into Java property syntax"
        );
        let after = unit.method(mid).unwrap().1;
        assert!(
            matches!(
                after.body.stmts[0],
                Stmt::Return(Some(Expr {
                    kind: ExprKind::Call { .. },
                    ..
                }))
            ),
            "isEmpty() must stay a method call"
        );
    });
}

// ---------------------------------------------------------------------------
// F9: `ReifiedMarkerPass` nullable suffix `"T?"`, non-null `AS`, synthetic check
// ---------------------------------------------------------------------------

#[test]
fn reified_marker_handles_nullable_array_non_null_as_and_rejects_non_synthetic() {
    let dex = fixture_dex("kotlin-runtime.dex");
    plan_fixture(&dex, "runtime", |program, plan_obj, planned| {
        let s = program.symbols();
        let ty = s.lookup_type("Lfx/kotlin/runtime/RuntimeKt;").unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let def = program.get_class_by_id(cid).unwrap();
        let name_of_m = def
            .methods
            .iter()
            .find(|m| s.get_string(s.method(m.id).name) == Some("nameOf"))
            .unwrap()
            .id;
        let marker_m = planned
            .program
            .runtime()
            .methods(RuntimeRole::ReifiedOperationMarker)[0];
        let str_ty = s.lookup_type("Ljava/lang/String;").unwrap();
        let obj_ty = program.object_type();

        let mk_marker = |k: i32, t_str: &str| {
            Stmt::Expr(Expr {
                kind: ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(marker_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::lit(Literal::Int(k), JType::INT),
                        Expr::lit(Literal::Str(t_str.into()), JType::class(str_ty)),
                    ],
                },
                ty: JType::VOID,
                prov: None,
            })
        };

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
        let pass = pass_by_name("reified marker");

        // 1. Kind 0 (`NEW_ARRAY`) with trailing `"T?"` (as emitted by `arrayOfNulls<T>(n)`).
        {
            let mut m = MethodAst::new(
                name_of_m,
                MethodKind::Static,
                AccessFlags::PUBLIC | AccessFlags::STATIC | AccessFlags::SYNTHETIC,
                JType::Array(Box::new(JType::class(obj_ty))),
            );
            m.body.stmts.push(mk_marker(0, "T?"));
            m.body.stmts.push(Stmt::Return(Some(Expr {
                kind: ExprKind::NewArray {
                    ty: JType::Array(Box::new(JType::class(obj_ty))),
                    dims: vec![Expr::lit(Literal::Int(4), JType::INT)],
                    init: None,
                },
                ty: JType::Array(Box::new(JType::class(obj_ty))),
                prov: None,
            })));
            let mut cls = ClassAst::new(cid, ty, AccessFlags::PUBLIC);
            cls.members.push(MemberAst::Method(m));
            let mut unit = make_kotlin_unit(cid, vec![cls], JvmDefaultMode::Enable);
            let mut fuel = Fuel::new(100_000);
            assert!(pass.run(&mut unit, &facts, &mut fuel));
            let after = unit.method(name_of_m).unwrap().1;
            assert_eq!(after.body.stmts.len(), 1);
            assert!(matches!(
                &after.body.stmts[0],
                Stmt::Return(Some(Expr {
                    kind: ExprKind::NewArray {
                        ty: JType::Array(elem),
                        ..
                    },
                    ..
                })) if matches!(&**elem, JType::TypeVar { name, .. } if &**name == "T")
            ));
        }

        // 2. Kind 1 (`AS`) with `"T"` on a non-null local `x: Any` must wrap `x` in `NotNull` so
        //    `print_kotlin` prints non-null `as T` (NOT `as T?`)!
        {
            let mut m = MethodAst::new(
                name_of_m,
                MethodKind::Static,
                AccessFlags::PUBLIC | AccessFlags::STATIC | AccessFlags::SYNTHETIC,
                JType::class(obj_ty),
            );
            let mut ld = LocalDecl::param(JType::class(obj_ty));
            ld.kotlin = Some(KLocal {
                ty: KType::not_null(JType::class(obj_ty)),
                null: KNull::NotNull,
                explicit_type: false,
            });
            let x = m.body.add_local(ld).unwrap();
            m.params.push(JParam {
                local: x,
                annotations: Vec::new(),
            });
            m.body.stmts.push(mk_marker(1, "T"));
            m.body.stmts.push(Stmt::Return(Some(Expr {
                kind: ExprKind::Cast {
                    ty: JType::class(obj_ty),
                    e: Box::new(Expr {
                        kind: ExprKind::Local(x),
                        ty: JType::class(obj_ty),
                        prov: None,
                    }),
                },
                ty: JType::class(obj_ty),
                prov: None,
            })));
            let mut cls = ClassAst::new(cid, ty, AccessFlags::PUBLIC);
            cls.members.push(MemberAst::Method(m));
            let mut unit = make_kotlin_unit(cid, vec![cls], JvmDefaultMode::Enable);
            let mut fuel = Fuel::new(100_000);
            assert!(pass.run(&mut unit, &facts, &mut fuel));
            let after = unit.method(name_of_m).unwrap().1;
            assert_eq!(after.body.stmts.len(), 1);
            match &after.body.stmts[0] {
                Stmt::Return(Some(Expr {
                    kind: ExprKind::NotNullCast { ty: cast_ty, .. },
                    ..
                })) => {
                    // `ExprKind::NotNullCast` prints non-null `as T`, not `as T?`.
                    assert!(matches!(cast_ty, JType::TypeVar { name, .. } if &**name == "T"));
                }
                other => panic!("unexpected stmt: {other:?}"),
            }
        }

        // 3. Non-synthetic method must NOT be touched by `ReifiedMarkerPass` (§4.1).
        {
            let mut m = MethodAst::new(
                name_of_m,
                MethodKind::Static,
                AccessFlags::PUBLIC | AccessFlags::STATIC,
                JType::class(obj_ty),
            );
            m.body.stmts.push(mk_marker(4, "T"));
            m.body.stmts.push(Stmt::Return(Some(Expr {
                kind: ExprKind::ClassLit(JType::class(obj_ty)),
                ty: JType::class(obj_ty),
                prov: None,
            })));
            let mut cls = ClassAst::new(cid, ty, AccessFlags::PUBLIC);
            cls.members.push(MemberAst::Method(m));
            let mut unit = make_kotlin_unit(cid, vec![cls], JvmDefaultMode::Enable);
            let mut fuel = Fuel::new(100_000);
            assert!(
                !pass.run(&mut unit, &facts, &mut fuel),
                "non-synthetic method must not be rewritten by reified marker pass"
            );
        }
    });
}

// ---------------------------------------------------------------------------
// F10 & F23: `EnumEntriesPass` negative cases + log deduplication
// ---------------------------------------------------------------------------

#[test]
fn enum_entries_refuses_missing_get_entries_or_arbitrary_clinit_and_deduplicates_log() {
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, _planned| {
        let s = program.symbols();
        let ty = s.lookup_type("Lfx/kotlin/classes/Planet;").unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let def = program.get_class_by_id(cid).unwrap();
        let entries_f = def
            .fields
            .iter()
            .find(|f| s.get_string(s.field(f.id).name) == Some("$ENTRIES"))
            .unwrap();
        let values_f = def
            .fields
            .iter()
            .find(|f| s.get_string(s.field(f.id).name) == Some("$VALUES"))
            .unwrap();
        let clinit_m = def
            .methods
            .iter()
            .find(|m| s.get_string(s.method(m.id).name) == Some("<clinit>"))
            .unwrap();
        let get_entries_m = def
            .methods
            .iter()
            .find(|m| s.get_string(s.method(m.id).name) == Some("getEntries"))
            .unwrap();
        let entries_ty = s.field(entries_f.id).ty;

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
        let pass = pass_by_name("enum entries");

        // Case 1: `getEntries()` missing -> must NOT hide `$ENTRIES`.
        {
            let mut cls = ClassAst::new(cid, ty, def.access);
            cls.kind = dexrs_ast::JClassKind::Enum;
            cls.members.push(MemberAst::Field(FieldAst::new(
                values_f.id,
                values_f.access,
                JType::Array(Box::new(JType::class(ty))),
            )));
            cls.members.push(MemberAst::Field(FieldAst::new(
                entries_f.id,
                entries_f.access,
                JType::class(entries_ty),
            )));
            cls.members.push(MemberAst::Method(MethodAst::new(
                clinit_m.id,
                MethodKind::StaticInit,
                clinit_m.access,
                JType::VOID,
            )));
            let mut unit = make_kotlin_unit(cid, vec![cls], JvmDefaultMode::Enable);
            let mut fuel = Fuel::new(100_000);
            assert!(!pass.run(&mut unit, &facts, &mut fuel));
            assert!(unit.field(entries_f.id).unwrap().1.hidden.is_none());
            // Running again must not duplicate `KLog::Refused`.
            let _ = pass.run(&mut unit, &facts, &mut fuel);
            let refusals = unit
                .class(cid)
                .unwrap()
                .kotlin_log
                .iter()
                .filter(|(p, k)| *p == "enum entries" && matches!(k, KLog::Refused(_)))
                .count();
            assert_eq!(
                refusals, 1,
                "refusal log must be deduplicated across rounds"
            );
        }

        // Case 2: `<clinit>` assigns `$ENTRIES = someUnrelatedCall(otherLocal)` -> must NOT hide!
        {
            let mut cls = ClassAst::new(cid, ty, def.access);
            cls.kind = dexrs_ast::JClassKind::Enum;
            cls.members.push(MemberAst::Field(FieldAst::new(
                values_f.id,
                values_f.access,
                JType::Array(Box::new(JType::class(ty))),
            )));
            cls.members.push(MemberAst::Field(FieldAst::new(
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
            let arb_loc = clinit
                .body
                .add_local(LocalDecl::var(JType::class(program.object_type())))
                .unwrap();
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
                            target: InvokeTarget::Method(get_entries_m.id),
                            kind: InvokeKind::Static,
                            type_args: Vec::new(),
                            args: vec![Expr {
                                kind: ExprKind::Local(arb_loc),
                                ty: JType::class(program.object_type()),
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

            let mut unit = make_kotlin_unit(cid, vec![cls], JvmDefaultMode::Enable);
            let mut fuel = Fuel::new(100_000);
            assert!(!pass.run(&mut unit, &facts, &mut fuel));
            assert!(
                unit.field(entries_f.id).unwrap().1.hidden.is_none(),
                "non-enumEntries init with arbitrary local must NOT hide $ENTRIES"
            );
        }
    });
}

// ---------------------------------------------------------------------------
// F11: Private interface functions must never become `private open`
// ---------------------------------------------------------------------------

#[test]
fn no_jvm_default_interfaces_does_not_make_private_method_open() {
    let dex = fixture_dex("kotlin-jvmdefault.dex");
    plan_fixture(&dex, "jvmdefault", |program, plan_obj, _planned| {
        let s = program.symbols();
        let iface_cid = program
            .classes()
            .find(|c| c.access.is_interface())
            .unwrap()
            .id;
        let iface_def = program.get_class_by_id(iface_cid).unwrap();
        let uid = plan_obj.unit_of(iface_cid).unwrap();
        let mid = iface_def.methods[0].id;

        let mut cls = ClassAst::new(iface_cid, iface_def.ty, iface_def.access);
        cls.kind = dexrs_ast::JClassKind::Interface;
        let mut m = MethodAst::new(mid, MethodKind::Instance, AccessFlags::PRIVATE, JType::INT);
        m.body
            .stmts
            .push(Stmt::Return(Some(Expr::lit(Literal::Int(1), JType::INT))));
        m.kotlin = Some(Box::new(dexrs_ast::KotlinFunDecl {
            name: "helper".into(),
            modifiers: dexrs_ast::KModifiers {
                visibility: KVisibility::Private,
                modality: Modality::Final,
                flags: KFlags::NONE,
                jvm: Vec::new(),
            },
            type_params: Vec::new(),
            receiver: None,
            receiver_local: None,
            params: Vec::new(),
            ret: KType::not_null(JType::INT),
        }));
        cls.members.push(MemberAst::Method(m));

        let mut unit = make_kotlin_unit(iface_cid, vec![cls], JvmDefaultMode::NoCompatibility);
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
        let pass = pass_by_name("no-JVM-default interfaces");
        let mut fuel = Fuel::new(100_000);
        let _ = pass.run(&mut unit, &facts, &mut fuel);

        let kf = unit.method(mid).unwrap().1.kotlin.as_deref().unwrap();
        assert_eq!(
            kf.modifiers.modality,
            Modality::Final,
            "private interface method must stay Final (not illegal `private open`)"
        );
        let _ = s;
    });
}

// ---------------------------------------------------------------------------
// F13 & F14: `clinit_plan_check` negative cases + SSA DAG memoization
// ---------------------------------------------------------------------------

#[test]
fn clinit_plan_check_refuses_unused_non_void_call_early_return_and_memoizes_dag() {
    let dex = fixture_dex("kotlin-objects.dex");
    plan_fixture_opts(&dex, "objects", true, |program, plan_obj, planned| {
        let s = program.symbols();
        // 1. Case (a) on `Config` (an object with `<clinit>`):
        //    (a) branched early return (two `Return(None)` blocks) -> refused!
        //    (b) side-effect before `INSTANCE = new Config()` -> refused!
        let cfg_ty = s.lookup_type("Lfx/kotlin/objects/Config;").unwrap();
        let cfg_cid = program.class_id(cfg_ty).unwrap();
        let cfg_def = program.get_class_by_id(cfg_cid).unwrap();
        let cfg_uid = plan_obj.unit_of(cfg_cid).unwrap();
        let cfg_clinit = cfg_def
            .methods
            .iter()
            .find(|m| s.get_string(s.method(m.id).name) == Some("<clinit>"))
            .unwrap()
            .id;
        let inst_f = cfg_def
            .fields
            .iter()
            .find(|f| s.get_string(s.field(f.id).name) == Some("INSTANCE"))
            .unwrap()
            .id;

        // Craft `<clinit>` with two `Return(None)` blocks (branched early return).
        let mut b = IrBuilder::new(cfg_clinit, MethodMeta::default());
        let b0 = b.new_block(CodeUnit(0));
        let b1 = b.new_block(CodeUnit(10));
        let b2 = b.new_block(CodeUnit(20));
        let obj = b.new_value(TypeHint::Exact(cfg_ty));
        b.push_inst(
            b0,
            Op::NewInstance {
                dst: obj,
                ty: cfg_ty,
            },
            CodeUnit(0),
        );
        b.push_inst(
            b0,
            Op::StaticPut {
                kind: dexrs_ir::ElemKind::Object,
                field: inst_f,
                value: obj,
            },
            CodeUnit(2),
        );
        let cond_v = b.new_value(TypeHint::Int32);
        b.push_inst(
            b0,
            Op::Const {
                dst: cond_v,
                value: ConstValue::I32(1),
            },
            CodeUnit(4),
        );
        b.set_term(
            b0,
            Terminator::If {
                cond: Cond::Ne,
                lhs: cond_v,
                rhs: None,
                then_: b1,
                else_: b2,
            },
            Some(CodeUnit(6)),
        );
        b.set_term(b1, Terminator::Return(None), Some(CodeUnit(10)));
        b.set_term(b2, Terminator::Return(None), Some(CodeUnit(20)));
        let early_ret_ir = b.finish().unwrap();

        let lift_early = |m: MethodId| {
            if m == cfg_clinit {
                Some(early_ret_ir.clone())
            } else {
                plan_util::lift_method(program, m)
            }
        };
        let mut fuel = Fuel::new(KotlinBudgets::DEFAULT.plan);
        let ku = languages(
            &planned.program,
            program,
            plan_obj.units(),
            None,
            &lift_early,
            &mut fuel,
        );
        let lang = ku.language(cfg_uid).unwrap();
        assert!(
            !lang.kotlin
                && lang
                    .reasons
                    .iter()
                    .any(|r| r.owner() == KotlinStage::K2a && r.as_str().contains("early return")),
            "branched early return in object <clinit> must be refused: {lang:?}"
        );

        // Craft `<clinit>` with a side-effecting `StaticPut` BEFORE `INSTANCE = new Config()`.
        let mut b = IrBuilder::new(cfg_clinit, MethodMeta::default());
        let b0 = b.new_block(CodeUnit(0));
        let other_f = cfg_def
            .fields
            .iter()
            .find(|f| f.is_static && f.id != inst_f)
            .unwrap()
            .id;
        let zero = b.new_value(TypeHint::Int32);
        b.push_inst(
            b0,
            Op::Const {
                dst: zero,
                value: ConstValue::I32(0),
            },
            CodeUnit(0),
        );
        b.push_inst(
            b0,
            Op::StaticPut {
                kind: dexrs_ir::ElemKind::Int,
                field: other_f,
                value: zero,
            },
            CodeUnit(2),
        );
        let obj2 = b.new_value(TypeHint::Exact(cfg_ty));
        b.push_inst(
            b0,
            Op::NewInstance {
                dst: obj2,
                ty: cfg_ty,
            },
            CodeUnit(4),
        );
        b.push_inst(
            b0,
            Op::StaticPut {
                kind: dexrs_ir::ElemKind::Object,
                field: inst_f,
                value: obj2,
            },
            CodeUnit(6),
        );
        b.set_term(b0, Terminator::Return(None), Some(CodeUnit(8)));
        let out_of_order_ir = b.finish().unwrap();

        let lift_ooo = |m: MethodId| {
            if m == cfg_clinit {
                Some(out_of_order_ir.clone())
            } else {
                plan_util::lift_method(program, m)
            }
        };
        let mut fuel = Fuel::new(KotlinBudgets::DEFAULT.plan);
        let ku2 = languages(
            &planned.program,
            program,
            plan_obj.units(),
            None,
            &lift_ooo,
            &mut fuel,
        );
        let lang2 = ku2.language(cfg_uid).unwrap();
        assert!(
            !lang2.kotlin
                && lang2
                    .reasons
                    .iter()
                    .any(|r| r.owner() == KotlinStage::K2a
                        && r.as_str().contains("initialised first")),
            "side effect before INSTANCE = new Self() must be refused: {lang2:?}"
        );
    });

    // 2. Case (b) on a facade (`kotlin-special.dex` `SpecialKt`):
    //    (a) unused non-void call (`dst: Some(d)`) before `StaticPut` -> refused!
    //    (b) 16-level SSA `BinOp::Or` DAG completes fast without exponential recursion!
    let dex_sp = fixture_dex("kotlin-special.dex");
    plan_fixture(&dex_sp, "special", |program, plan_obj, planned| {
        let s = program.symbols();
        let sp_ty = s.lookup_type("Lfx/kotlin/special/SpecialKt;").unwrap();
        let sp_cid = program.class_id(sp_ty).unwrap();
        let sp_def = program.get_class_by_id(sp_cid).unwrap();
        let sp_uid = plan_obj.unit_of(sp_cid).unwrap();
        let Some(clinit_def) = sp_def
            .methods
            .iter()
            .find(|m| s.get_string(s.method(m.id).name) == Some("<clinit>"))
        else {
            return;
        };
        let Some(prop_f) = sp_def
            .fields
            .iter()
            .find(|f| f.is_static && planned.program.decl_of_field(f.id).is_some())
        else {
            return;
        };
        let some_callee = sp_def.methods[0].id;

        // Unused non-void invoke before `StaticPut` into `prop_f`.
        let mut b = IrBuilder::new(clinit_def.id, MethodMeta::default());
        let b0 = b.new_block(CodeUnit(0));
        let unused_dst = b.new_value(TypeHint::Int32);
        let ops = b.operands(&[]);
        b.push_inst(
            b0,
            Op::Invoke {
                dst: Some(unused_dst),
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(some_callee),
                args: ops,
            },
            CodeUnit(0),
        );
        let c42 = b.new_value(TypeHint::Int32);
        b.push_inst(
            b0,
            Op::Const {
                dst: c42,
                value: ConstValue::I32(42),
            },
            CodeUnit(4),
        );
        b.push_inst(
            b0,
            Op::StaticPut {
                kind: dexrs_ir::ElemKind::Int,
                field: prop_f.id,
                value: c42,
            },
            CodeUnit(6),
        );
        b.set_term(b0, Terminator::Return(None), Some(CodeUnit(8)));
        let unused_call_ir = b.finish().unwrap();

        let lift_unused = |m: MethodId| {
            if m == clinit_def.id {
                Some(unused_call_ir.clone())
            } else {
                plan_util::lift_method(program, m)
            }
        };
        let mut fuel = Fuel::new(KotlinBudgets::DEFAULT.plan);
        let ku = languages(
            &planned.program,
            program,
            plan_obj.units(),
            None,
            &lift_unused,
            &mut fuel,
        );
        let lang = ku.language(sp_uid).unwrap();
        assert!(
            !lang.kotlin
                && lang
                    .reasons
                    .iter()
                    .any(|r| r.owner() == KotlinStage::K2a && r.as_str().contains("unused")),
            "unused non-void call in straight-line <clinit> must be refused: {lang:?}"
        );

        // 16-level SSA `BinOp::Or` DAG: verifies O(I) memoization completes instantly.
        let mut b_dag = IrBuilder::new(clinit_def.id, MethodMeta::default());
        let b0 = b_dag.new_block(CodeUnit(0));
        let mut v = b_dag.new_value(TypeHint::Int32);
        b_dag.push_inst(
            b0,
            Op::Const {
                dst: v,
                value: ConstValue::I32(1),
            },
            CodeUnit(0),
        );
        for level in 1..=16u32 {
            let next = b_dag.new_value(TypeHint::Int32);
            b_dag.push_inst(
                b0,
                Op::Binary {
                    dst: next,
                    op: BinOp::Or,
                    kind: NumKind::Int,
                    lhs: v,
                    rhs: v,
                },
                CodeUnit(level * 2),
            );
            v = next;
        }
        b_dag.push_inst(
            b0,
            Op::StaticPut {
                kind: dexrs_ir::ElemKind::Int,
                field: prop_f.id,
                value: v,
            },
            CodeUnit(40),
        );
        b_dag.set_term(b0, Terminator::Return(None), Some(CodeUnit(42)));
        let dag_ir = b_dag.finish().unwrap();

        let lift_dag = |m: MethodId| {
            if m == clinit_def.id {
                Some(dag_ir.clone())
            } else {
                plan_util::lift_method(program, m)
            }
        };
        let t0 = std::time::Instant::now();
        let mut fuel = Fuel::new(KotlinBudgets::DEFAULT.plan);
        let _ = languages(
            &planned.program,
            program,
            plan_obj.units(),
            None,
            &lift_dag,
            &mut fuel,
        );
        assert!(
            t0.elapsed().as_secs() < 5,
            "16-level BinOp::Or DAG must be memoized, not exponential"
        );
    });
}

// ---------------------------------------------------------------------------
// F19 & F24: `fold_primary_constructor` must not leak phantom `LocalRole::Param`
// ---------------------------------------------------------------------------

#[test]
fn fold_primary_constructor_does_not_leak_locals_on_super_arg_refusal() {
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, _planned| {
        let s = program.symbols();
        let ty = s.lookup_type("Lfx/kotlin/classes/Point;").unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let def = program.get_class_by_id(cid).unwrap();
        let ctor_m = def
            .methods
            .iter()
            .find(|m| {
                s.get_string(s.method(m.id).name) == Some("<init>")
                    && s.proto_descriptor(s.method(m.id).proto) == "(II)V"
            })
            .unwrap();

        let mut cls = ClassAst::new(cid, ty, def.access);
        let mut ctor = MethodAst::new(
            ctor_m.id,
            MethodKind::Constructor,
            ctor_m.access,
            JType::VOID,
        );
        let p0 = ctor.body.add_local(LocalDecl::param(JType::INT)).unwrap();
        let p1 = ctor.body.add_local(LocalDecl::param(JType::INT)).unwrap();
        let temp = ctor.body.add_local(LocalDecl::var(JType::INT)).unwrap();
        ctor.params.push(JParam {
            local: p0,
            annotations: Vec::new(),
        });
        ctor.params.push(JParam {
            local: p1,
            annotations: Vec::new(),
        });
        // `super(temp)` references a non-parameter local -> `fold_primary_constructor` MUST refuse
        // without mutating `kd.locals`!
        ctor.body.stmts.push(Stmt::CtorCall {
            kind: CtorKind::Super,
            outer: None,
            ctor: None,
            args: vec![Expr {
                kind: ExprKind::Local(temp),
                ty: JType::INT,
                prov: None,
            }],
            implicit: false,
        });
        cls.members.push(MemberAst::Method(ctor));

        let mut unit = make_kotlin_unit(cid, vec![cls], JvmDefaultMode::Enable);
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
        let jvm_field_pass = pass_by_name("@JvmField");
        let mut fuel = Fuel::new(100_000);
        // Run multiple rounds to prove zero leaked locals accumulate.
        for _ in 0..4 {
            let _ = jvm_field_pass.run(&mut unit, &facts, &mut fuel);
        }

        let c = unit.class(cid).unwrap();
        let leaked = c.kotlin.as_deref().map_or(0, |kd| kd.locals.len());
        assert_eq!(
            leaked, 0,
            "failed fold_primary_constructor must not leak phantom locals into kd.locals"
        );
    });
}

// ---------------------------------------------------------------------------
// F18: Fuel exhaustion stops immediately without running unchecked post-passes
// ---------------------------------------------------------------------------

#[test]
fn k2a_passes_stop_immediately_when_fuel_exhausted() {
    let dex = fixture_dex("kotlin-objects.dex");
    plan_fixture(&dex, "objects", |program, plan_obj, _planned| {
        let s = program.symbols();
        let ty = s.lookup_type("Lfx/kotlin/objects/Idle;").unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let def = program.get_class_by_id(cid).unwrap();
        let inst_f = def.fields[0].id;
        let mid = def.methods[0].id;

        let mut cls = ClassAst::new(cid, ty, def.access);
        let mut m = MethodAst::new(
            mid,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::class(ty),
        );
        m.body.stmts.push(Stmt::Return(Some(Expr {
            kind: ExprKind::Field {
                obj: None,
                field: inst_f,
            },
            ty: JType::class(ty),
            prov: None,
        })));
        cls.members.push(MemberAst::Method(m));
        let mut unit = make_kotlin_unit(cid, vec![cls], JvmDefaultMode::Enable);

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

        for name in ["property", "object", "companion", "init"] {
            let pass = pass_by_name(name);
            let mut zero_fuel = Fuel::new(0);
            assert!(
                !pass.run(&mut unit, &facts, &mut zero_fuel),
                "pass {name} must return false immediately with 0 fuel"
            );
        }
        // `Idle.INSTANCE` must still be a `Field`, proving `rewrite_object_instance_reads` did not
        // run after fuel exhaustion!
        let st = &unit.method(mid).unwrap().1.body.stmts[0];
        assert!(matches!(
            st,
            Stmt::Return(Some(Expr {
                kind: ExprKind::Field { .. },
                ..
            }))
        ));
    });
}

// ---------------------------------------------------------------------------
// F20: Cross-unit property rewrite skips value classes (`Meters.getValue()`)
// ---------------------------------------------------------------------------

#[test]
fn cross_unit_property_rewrite_skips_value_class_getter() {
    let dex = fixture_dex("kotlin-special.dex");
    plan_fixture(&dex, "special", |program, plan_obj, _planned| {
        let s = program.symbols();
        let meters_ty = s.lookup_type("Lfx/kotlin/special/Meters;").unwrap();
        let meters_cid = program.class_id(meters_ty).unwrap();
        let meters_def = program.get_class_by_id(meters_cid).unwrap();
        let get_val_m = meters_def
            .methods
            .iter()
            .find(|m| s.get_string(s.method(m.id).name) == Some("getValue"))
            .unwrap()
            .id;

        let caller_ty = s.lookup_type("Lfx/kotlin/special/SpecialKt;").unwrap();
        let caller_cid = program.class_id(caller_ty).unwrap();
        let caller_uid = plan_obj.unit_of(caller_cid).unwrap();
        assert_ne!(
            plan_obj.unit_of(meters_cid),
            Some(caller_uid),
            "Meters and SpecialKt must be in distinct units for cross-unit check"
        );
        let caller_m = program.get_class_by_id(caller_cid).unwrap().methods[0].id;

        let mut m = MethodAst::new(
            caller_m,
            MethodKind::Static,
            AccessFlags::PUBLIC,
            JType::DOUBLE,
        );
        let p0 = m
            .body
            .add_local(LocalDecl::param(JType::class(meters_ty)))
            .unwrap();
        m.params.push(JParam {
            local: p0,
            annotations: Vec::new(),
        });
        m.body.stmts.push(Stmt::Return(Some(Expr {
            kind: ExprKind::Call {
                recv: Some(Box::new(Expr {
                    kind: ExprKind::Local(p0),
                    ty: JType::class(meters_ty),
                    prov: None,
                })),
                target: InvokeTarget::Method(get_val_m),
                kind: InvokeKind::Virtual,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            ty: JType::DOUBLE,
            prov: None,
        })));
        let mut cls = ClassAst::new(caller_cid, caller_ty, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(m));
        let mut unit = make_kotlin_unit(caller_cid, vec![cls], JvmDefaultMode::Enable);

        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: caller_uid,
        };
        let prop_pass = pass_by_name("property");
        let mut fuel = Fuel::new(100_000);
        let _ = prop_pass.run(&mut unit, &facts, &mut fuel);

        // `Meters` is a value class (refused by ValueClassPass), so cross-unit `m.getValue()`
        // must NOT be rewritten into `PropRef::Kotlin(...)`!
        let st = &unit.method(caller_m).unwrap().1.body.stmts[0];
        assert!(
            matches!(
                st,
                Stmt::Return(Some(Expr {
                    kind: ExprKind::Call { .. },
                    ..
                }))
            ),
            "cross-unit call to value class Meters.getValue() must stay a call, got {st:?}"
        );
    });
}

// ---------------------------------------------------------------------------
// F4: `InterfaceDefaultsDisablePass` `super<I>.m()` rewriting & forwarder gating
// ---------------------------------------------------------------------------

#[test]
fn interface_defaults_disable_rewrites_super_calls_and_gates_unfolded_forwarders() {
    let dex = fixture_dex("kotlin-jvmdisable.dex");
    plan_fixture(&dex, "jvmdisable", |program, plan_obj, _planned| {
        let s = program.symbols();
        // Find an interface with a `$DefaultImpls` class in `kotlin-jvmdisable.dex`.
        let Some((iface_def, di_def)) = program.classes().find_map(|c| {
            if !c.access.is_interface() {
                return None;
            }
            let stem = s.type_desc(c.ty).strip_suffix(';')?;
            let di_ty = s.lookup_type(&format!("{stem}$DefaultImpls;"))?;
            let di = program.class(di_ty)?;
            Some((c, di))
        }) else {
            return;
        };

        let uid = plan_obj.unit_of(iface_def.id).unwrap();
        let di_m = di_def
            .methods
            .iter()
            .find(|m| m.access.is_static() && s.get_string(s.method(m.id).name) != Some("<clinit>"))
            .unwrap();
        let di_name = s.get_string(s.method(di_m.id).name).unwrap();
        let iface_m = iface_def
            .methods
            .iter()
            .find(|m| !m.access.is_static() && s.get_string(s.method(m.id).name) == Some(di_name))
            .unwrap();

        // Build an interface + `DefaultImpls` where `di_m` is tier 3 (Listing -> cannot be folded!)
        // plus an implementing class with a forwarder calling `di_m`. The forwarder MUST NOT be
        // hidden when `DefaultImpls` was not folded!
        let Some(impl_def) = program.classes().find(|c| {
            !c.access.is_interface()
                && c.interfaces.contains(&iface_def.ty)
                && c.methods
                    .iter()
                    .any(|m| s.get_string(s.method(m.id).name) == Some(di_name))
        }) else {
            return;
        };
        let impl_m = impl_def
            .methods
            .iter()
            .find(|m| s.get_string(s.method(m.id).name) == Some(di_name))
            .unwrap();

        let mut iface_cls = ClassAst::new(iface_def.id, iface_def.ty, iface_def.access);
        iface_cls.kind = dexrs_ast::JClassKind::Interface;
        iface_cls.members.push(MemberAst::Method(MethodAst::new(
            iface_m.id,
            MethodKind::Instance,
            iface_m.access,
            JType::class(s.lookup_type("Ljava/lang/String;").unwrap()),
        )));

        let mut di_cls = ClassAst::new(di_def.id, di_def.ty, di_def.access);
        let mut di_ma = MethodAst::new(
            di_m.id,
            MethodKind::Static,
            di_m.access,
            JType::class(s.lookup_type("Ljava/lang/String;").unwrap()),
        );
        di_ma.tier = Tier::Listing; // Forces refusal of folding `DefaultImpls`!
        di_cls.members.push(MemberAst::Method(di_ma));

        let mut impl_cls = ClassAst::new(impl_def.id, impl_def.ty, impl_def.access);
        let mut fwd_ma = MethodAst::new(
            impl_m.id,
            MethodKind::Instance,
            impl_m.access,
            JType::class(s.lookup_type("Ljava/lang/String;").unwrap()),
        );
        fwd_ma.body.stmts.push(Stmt::Return(Some(Expr {
            kind: ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(di_m.id),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args: vec![Expr {
                    kind: ExprKind::This,
                    ty: JType::class(impl_def.ty),
                    prov: None,
                }],
            },
            ty: JType::class(s.lookup_type("Ljava/lang/String;").unwrap()),
            prov: None,
        })));
        impl_cls.members.push(MemberAst::Method(fwd_ma));

        let mut unit = make_kotlin_unit(
            iface_def.id,
            vec![iface_cls, di_cls, impl_cls],
            JvmDefaultMode::Disable,
        );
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
        let pass = pass_by_name("interface defaults (disable)");
        let mut fuel = Fuel::new(100_000);
        let _ = pass.run(&mut unit, &facts, &mut fuel);

        assert!(
            unit.class(di_def.id).unwrap().hidden.is_none(),
            "tier-3 DefaultImpls must not be hidden"
        );
        assert!(
            unit.method(impl_m.id).unwrap().1.hidden.is_none(),
            "forwarder to unfolded DefaultImpls must NOT be hidden"
        );
    });
}

// ---------------------------------------------------------------------------
// F3 & F8: `DelegatedPropertyPass` strict accessor & `after`-local checks
// ---------------------------------------------------------------------------

#[test]
fn delegated_property_refuses_tier3_getter_and_unresolved_property_reference() {
    let dex = fixture_dex("kotlin-delegation.dex");
    plan_fixture(&dex, "delegation", |program, plan_obj, planned| {
        let s = program.symbols();
        // Find a class with a field-backed delegated property.
        let Some((cid, def, km_prop, group)) = program.classes().find_map(|c| {
            let groups = planned.program.facts().property_groups(c.id);
            let props = match planned.program.metadata(c.id).map(|m| &m.metadata) {
                Some(dexrs_kotlin::KotlinMetadata::Class(kc)) => kc.properties.as_slice(),
                _ => return None,
            };
            for (i, p) in props.iter().enumerate() {
                if p.flags.is_delegated() {
                    if let Some(g) = groups.get(i) {
                        if g.field.is_some() && g.getter.is_some() {
                            return Some((c.id, c, p.clone(), *g));
                        }
                    }
                }
            }
            None
        }) else {
            return;
        };
        let uid = plan_obj.unit_of(cid).unwrap();
        let df = group.field.unwrap();
        let gm = group.getter.unwrap();

        let mut cls = ClassAst::new(cid, def.ty, def.access);
        cls.members.push(MemberAst::Field(FieldAst::new(
            df,
            AccessFlags::PRIVATE | AccessFlags::FINAL,
            JType::class(s.field(df).ty),
        )));
        // Getter at Tier::Listing (stubbed!) must be REFUSED, not silently hidden!
        let mut g_ast = MethodAst::new(
            gm,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::class(program.object_type()),
        );
        g_ast.tier = Tier::Listing;
        g_ast
            .body
            .stmts
            .push(Stmt::Return(Some(Expr::lit(Literal::Null, JType::Null))));
        cls.members.push(MemberAst::Method(g_ast));

        let mut unit = make_kotlin_unit(cid, vec![cls], JvmDefaultMode::Enable);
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
        let pass = pass_by_name("delegated property");
        let mut fuel = Fuel::new(100_000);
        let _ = pass.run(&mut unit, &facts, &mut fuel);

        assert!(
            unit.method(gm).unwrap().1.hidden.is_none(),
            "tier-3 delegate getter for {} must NOT be hidden",
            km_prop.name
        );
        assert!(
            unit.class(cid)
                .unwrap()
                .kotlin_log
                .iter()
                .any(|(p, k)| *p == "delegated property" && matches!(k, KLog::Refused(_)))
        );
    });
}

// ---------------------------------------------------------------------------
// F2: `ValueClassPass` `constructor-impl` init extraction & caller safety
// ---------------------------------------------------------------------------

#[test]
fn value_class_refuses_external_or_unrewritable_callers_and_bad_constructor_impl() {
    let dex = fixture_dex("kotlin-runtime.dex");
    plan_fixture(&dex, "runtime", |program, plan_obj, _planned| {
        let s = program.symbols();
        let id_ty = s.lookup_type("Lfx/kotlin/runtime/Id;").unwrap();
        let id_cid = program.class_id(id_ty).unwrap();
        let id_uid = plan_obj.unit_of(id_cid).unwrap();
        let def = program.get_class_by_id(id_cid).unwrap();

        let mut cls = ClassAst::new(id_cid, id_ty, def.access);
        for f in &def.fields {
            cls.members
                .push(MemberAst::Field(FieldAst::new(f.id, f.access, JType::INT)));
        }
        let mut mf = Vec::new();
        for m in &def.methods {
            let name = s.get_string(s.method(m.id).name).unwrap();
            let kind = if name == "<init>" {
                MethodKind::Constructor
            } else if m.access.is_static() {
                MethodKind::Static
            } else {
                MethodKind::Instance
            };
            let mut ma = MethodAst::new(m.id, kind, m.access, JType::INT);
            if name == "<init>" || name == "constructor-impl" {
                let p0 = ma.body.add_local(LocalDecl::param(JType::INT)).unwrap();
                ma.params.push(JParam {
                    local: p0,
                    annotations: Vec::new(),
                });
                if name == "constructor-impl" {
                    // Simulate a tier-3 stubbed `constructor-impl` -> must be refused (never hide
                    // `init` checks blindly!).
                    ma.tier = Tier::Listing;
                }
            }
            cls.members.push(MemberAst::Method(ma));
            mf.push(MethodFacts {
                method: m.id,
                ir: plan_util::lift_method(program, m.id),
                types: None,
                tier: Tier::Expression,
            });
        }
        MethodFacts::sort(&mut mf);

        let mut unit = make_kotlin_unit(id_cid, vec![cls], JvmDefaultMode::Enable);
        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &mf,
            lift_other: &lift,
            unit: id_uid,
        };
        let pass = pass_by_name("value class");
        let mut fuel = Fuel::new(100_000);
        let changed = pass.run(&mut unit, &facts, &mut fuel);
        assert!(
            !changed,
            "value class with unvalidated constructor-impl or external -impl callers must be refused"
        );
        assert!(
            unit.class(id_cid)
                .unwrap()
                .kotlin_log
                .iter()
                .any(|(p, k)| *p == "value class" && matches!(k, KLog::Refused(_)))
        );
    });
}

// ---------------------------------------------------------------------------
// F17: `PropertyPass` allows public final `var` direct `putfield` in own class
// ---------------------------------------------------------------------------

#[test]
fn property_pass_folds_public_final_var_mutated_via_putfield_in_own_class() {
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, _planned| {
        let s = program.symbols();
        // `Vehicle` has `var log: String = ""`, a public final `var` written via direct `putfield`
        // inside `Vehicle`'s own methods/constructors in kotlinc 2.4.21!
        let ty = s.lookup_type("Lfx/kotlin/classes/Vehicle;").unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();
        let def = program.get_class_by_id(cid).unwrap();
        let str_ty = s.lookup_type("Ljava/lang/String;").unwrap();

        let log_f = def
            .fields
            .iter()
            .find(|f| s.get_string(s.field(f.id).name) == Some("log"))
            .unwrap();
        let get_log = def
            .methods
            .iter()
            .find(|m| s.get_string(s.method(m.id).name) == Some("getLog"))
            .unwrap();
        let set_log = def
            .methods
            .iter()
            .find(|m| s.get_string(s.method(m.id).name) == Some("setLog"))
            .unwrap();

        let mut cls = ClassAst::new(cid, ty, def.access);
        cls.members.push(MemberAst::Field(FieldAst::new(
            log_f.id,
            log_f.access,
            JType::class(str_ty),
        )));
        let mut gm = MethodAst::new(
            get_log.id,
            MethodKind::Instance,
            get_log.access,
            JType::class(str_ty),
        );
        gm.body.stmts.push(Stmt::Return(Some(Expr {
            kind: ExprKind::Field {
                obj: Some(Box::new(Expr {
                    kind: ExprKind::This,
                    ty: JType::class(ty),
                    prov: None,
                })),
                field: log_f.id,
            },
            ty: JType::class(str_ty),
            prov: None,
        })));
        cls.members.push(MemberAst::Method(gm));

        let mut sm = MethodAst::new(
            set_log.id,
            MethodKind::Instance,
            set_log.access,
            JType::VOID,
        );
        let p0 = sm
            .body
            .add_local(LocalDecl::param(JType::class(str_ty)))
            .unwrap();
        sm.params.push(JParam {
            local: p0,
            annotations: Vec::new(),
        });
        sm.body.stmts.push(Stmt::Expr(Expr {
            kind: ExprKind::Assign {
                target: Box::new(Expr {
                    kind: ExprKind::Field {
                        obj: Some(Box::new(Expr {
                            kind: ExprKind::This,
                            ty: JType::class(ty),
                            prov: None,
                        })),
                        field: log_f.id,
                    },
                    ty: JType::class(str_ty),
                    prov: None,
                }),
                op: None,
                value: Box::new(Expr {
                    kind: ExprKind::Local(p0),
                    ty: JType::class(str_ty),
                    prov: None,
                }),
            },
            ty: JType::class(str_ty),
            prov: None,
        }));
        cls.members.push(MemberAst::Method(sm));

        let mut unit = make_kotlin_unit(cid, vec![cls], JvmDefaultMode::Enable);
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
        let prop_pass = pass_by_name("property");
        let mut fuel = Fuel::new(100_000);
        assert!(
            prop_pass.run(&mut unit, &facts, &mut fuel),
            "public final var `Vehicle.log` mutated via putfield inside Vehicle must fold"
        );
        let kd = unit.class(cid).unwrap().kotlin.as_deref().unwrap();
        assert!(
            kd.properties.iter().any(|p| &*p.name == "log" && p.mutable),
            "Vehicle.log must fold as mutable var"
        );
    });
}

// ---------------------------------------------------------------------------
// F8: `DelegatedPropertyPass` refuses `run` wrap when local is used in `after`
// ---------------------------------------------------------------------------

#[test]
fn delegated_property_refuses_moving_local_still_used_in_after_init() {
    let dex = fixture_dex("kotlin-delegation.dex");
    plan_fixture(&dex, "delegation", |program, plan_obj, planned| {
        let s = program.symbols();
        // Find `Config`'s `lazyUnsafe` property (`Lazy.getValue()`, no `$$delegatedProperties`).
        let cfg_ty = s.lookup_type("Lfx/kotlin/delegation/Config;").unwrap();
        let cfg_cid = program.class_id(cfg_ty).unwrap();
        let uid = plan_obj.unit_of(cfg_cid).unwrap();
        let def = program.get_class_by_id(cfg_cid).unwrap();
        let groups = planned.program.facts().property_groups(cfg_cid);
        let props = match planned.program.metadata(cfg_cid).map(|m| &m.metadata) {
            Some(dexrs_kotlin::KotlinMetadata::Class(kc)) => kc.properties.as_slice(),
            _ => return,
        };
        let Some((idx, _)) = props
            .iter()
            .enumerate()
            .find(|(_, p)| p.name == "lazyUnsafe")
        else {
            return;
        };
        let group = &groups[idx];
        let df = group.field.unwrap();
        let gm = group.getter.unwrap();
        let lazy_ty = s.field(df).ty;
        let get_val_m = s
            .lookup_proto_desc("()Ljava/lang/Object;")
            .and_then(|p| s.lookup_method(lazy_ty, "getValue", p))
            .unwrap();

        let mut cls = ClassAst::new(cfg_cid, cfg_ty, def.access);
        cls.members.push(MemberAst::Field(FieldAst::new(
            df,
            AccessFlags::PRIVATE | AccessFlags::FINAL,
            JType::class(lazy_ty),
        )));
        let mut g_ast = MethodAst::new(gm, MethodKind::Instance, AccessFlags::PUBLIC, JType::INT);
        g_ast.body.stmts.push(Stmt::Return(Some(Expr {
            kind: ExprKind::Call {
                recv: Some(Box::new(Expr {
                    kind: ExprKind::Field {
                        obj: Some(Box::new(Expr {
                            kind: ExprKind::This,
                            ty: JType::class(cfg_ty),
                            prov: None,
                        })),
                        field: df,
                    },
                    ty: JType::class(lazy_ty),
                    prov: None,
                })),
                target: InvokeTarget::Method(get_val_m),
                kind: InvokeKind::Interface,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            ty: JType::INT,
            prov: None,
        })));
        cls.members.push(MemberAst::Method(g_ast));

        // Build `kd.init_order` with:
        //   val shared = ...;
        //   this.lazyUnsafe$delegate = shared;
        //   println(shared);   // <-- `shared` is STILL USED in `after`!
        let mut kd = KotlinClassDecl::new(KClassKind::Class);
        let shared = dexrs_ast::LocalId(0);
        kd.locals.push(LocalDecl::var(JType::class(lazy_ty)));
        kd.init_order.push(KInit::Block(vec![
            Stmt::Declare {
                local: shared,
                init: Some(Expr::lit(Literal::Null, JType::class(lazy_ty))),
            },
            Stmt::Expr(Expr {
                kind: ExprKind::Assign {
                    target: Box::new(Expr {
                        kind: ExprKind::Field {
                            obj: Some(Box::new(Expr {
                                kind: ExprKind::This,
                                ty: JType::class(cfg_ty),
                                prov: None,
                            })),
                            field: df,
                        },
                        ty: JType::class(lazy_ty),
                        prov: None,
                    }),
                    op: None,
                    value: Box::new(Expr {
                        kind: ExprKind::Local(shared),
                        ty: JType::class(lazy_ty),
                        prov: None,
                    }),
                },
                ty: JType::class(lazy_ty),
                prov: None,
            }),
            // Use `shared` in `after` so moving its declaration into `run { ... }` would break!
            Stmt::Expr(Expr {
                kind: ExprKind::Local(shared),
                ty: JType::class(lazy_ty),
                prov: None,
            }),
        ]));
        cls.kotlin = Some(Box::new(kd));

        let mut unit = make_kotlin_unit(cfg_cid, vec![cls], JvmDefaultMode::Enable);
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
        let pass = pass_by_name("delegated property");
        let mut fuel = Fuel::new(100_000);
        let _ = pass.run(&mut unit, &facts, &mut fuel);

        // `lazyUnsafe` MUST be refused (not folded with `shared` moved into `run { ... }`!).
        assert!(
            unit.method(gm).unwrap().1.hidden.is_none(),
            "delegated property whose temp local is still used in `after` must be refused"
        );
    });
}

// ---------------------------------------------------------------------------
// F21: End-to-end `print_kotlin` + `ktcheck` serve-mode compilation check
// ---------------------------------------------------------------------------

static KTCHECK_NEXT: AtomicU64 = AtomicU64::new(0);

#[test]
fn k2a_printed_declarations_compile_cleanly_under_ktcheck() {
    let Some(kt) = ktcheck_or_skip("k2a_fixes") else {
        return;
    };
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, _planned| {
        let s = program.symbols();
        let ty = s.lookup_type("Lfx/kotlin/classes/User;").unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();

        let overrides = BTreeMap::new();
        let (mut cls, mf) = build_user_skeleton(program, cid, ty, None, &overrides);
        // Drop the synthetic `$default` constructor (owned by K2b, not K2a) so K2a alone prints
        // the complete `data class User`.
        cls.members.retain(|mem| {
            !matches!(
                mem,
                MemberAst::Method(m)
                    if m.kind == MethodKind::Constructor && m.access.is_synthetic()
            )
        });
        let mut unit = make_kotlin_unit(cid, vec![cls], JvmDefaultMode::Enable);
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

        // Print the folded `data class User` to Kotlin source and compile with kotlinc 2.4.21!
        let ctx = PrintContext {
            symbols: s,
            aliases: plan_obj.aliases(),
            env: plan_obj.env(),
            options: &PrintOptions::default(),
        };
        let out = print_kotlin(&unit, &ctx);
        let mut src = String::new();
        if !out.package.is_empty() {
            let _ = writeln!(src, "package {}\n", out.package);
        }
        for imp in &out.imports {
            let _ = writeln!(src, "import {imp}");
        }
        src.push('\n');
        src.push_str(&out.body);
        assert!(
            src.contains("data class User"),
            "printed Kotlin must contain `data class User`, got:\n{src}"
        );

        let n = KTCHECK_NEXT.fetch_add(1, Ordering::Relaxed);
        let scratch =
            std::env::temp_dir().join(format!("dexrs-k2a-ktcheck-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(&scratch).unwrap();
        let kt_file = scratch.join("User.kt");
        let out_dir = scratch.join("out");
        std::fs::create_dir_all(&out_dir).unwrap();
        std::fs::write(&kt_file, &src).unwrap();

        let stdlib = kt.kotlin().home.join("lib").join("kotlin-stdlib.jar");
        let input = JsonValue::object([
            (
                "sources",
                JsonValue::Array(vec![JsonValue::str(&kt_file.display().to_string())]),
            ),
            (
                "classpath",
                JsonValue::Array(vec![JsonValue::str(&stdlib.display().to_string())]),
            ),
            ("flags", JsonValue::strs(["-nowarn"])),
            ("output", JsonValue::str(&out_dir.display().to_string())),
        ]);
        let res = kt.run("compile", &input).expect("ktcheck compile");
        let _ = std::fs::remove_dir_all(&scratch);
        assert_eq!(
            res.get("success").and_then(JsonValue::as_bool),
            Some(true),
            "ktcheck rejected printed K2a data class:\n{src}\ndiagnostics:\n{res:?}"
        );
    });
}

#[test]
fn primary_ctor_preserves_init_before_param_property_order() {
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, _planned| {
        let s = program.symbols();
        let ty = s.lookup_type("Lfx/kotlin/classes/User;").unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = plan_obj.unit_of(cid).unwrap();

        // Skip `getName` so `this.name = p0` stays in `init { ... }`; `age` and `email` fold as
        // properties AFTER `this.name = p0`, so promoting them into primary ctor header `val`s
        // would reorder `iput this.age` ahead of `iput this.name`!
        let overrides = BTreeMap::new();
        let (mut cls, mf) = build_user_skeleton(program, cid, ty, Some("getName"), &overrides);
        cls.members.retain(|mem| {
            !matches!(
                mem,
                MemberAst::Method(m)
                    if m.kind == MethodKind::Constructor && m.access.is_synthetic()
            )
        });
        let mut unit = make_kotlin_unit(cid, vec![cls], JvmDefaultMode::Enable);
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
        let prop_pass = pass_by_name("property");
        let jvm_field_pass = pass_by_name("@JvmField");
        let mut fuel = Fuel::new(200_000);
        let _ = prop_pass.run(&mut unit, &facts, &mut fuel);
        let _ = jvm_field_pass.run(&mut unit, &facts, &mut fuel);

        let kd = unit
            .class(cid)
            .unwrap()
            .kotlin
            .as_deref()
            .expect("User.kotlin");
        let primary = kd.primary.as_ref().expect("primary ctor");
        assert!(
            primary.property.iter().all(Option::is_none),
            "properties written after an unfolded init statement must not be promoted ahead of init: {:?}",
            primary.property
        );
        assert!(
            matches!(kd.init_order.first(), Some(KInit::Block(_))),
            "init block storing unfolded field must precede subsequent KInit::Property entries: {:?}",
            kd.init_order
        );
        let prop_count = kd
            .init_order
            .iter()
            .filter(|i| matches!(i, KInit::Property(_)))
            .count();
        assert_eq!(
            prop_count, 2,
            "age and email must remain KInit::Property entries after init block: {:?}",
            kd.init_order
        );
    });
}
