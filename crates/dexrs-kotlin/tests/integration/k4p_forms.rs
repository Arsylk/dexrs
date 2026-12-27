//! Negative (and pass-level positive) cases of the K4p `dexrs-ast` forms
//! (`reports/k4p-api.md`): each pass keeps the JVM form when its exactness condition fails,
//! and the Kotlin AST verifier rejects a form outside the place it is valid. The end-to-end
//! positive cases print fixture units in `crates/dexrs-decompile/tests/k4p_forms.rs`.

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
    Body, BodyErrorKind, ClassAst, CtorKind, Expr, ExprKind, JType, KClassKind, KInit, KLog,
    KModifiers, KotlinBodyCx, KotlinClassDecl, Literal, LocalDecl, MemberAst, MethodAst,
    MethodKind, PropertyAst, Stmt, UnitAst, verify_kotlin, verify_kotlin_class,
};
use dexrs_idioms::{Plan, UnitFacts, run_fixpoint};
use dexrs_ir::Fuel;
use dexrs_kotlin::{KotlinBudgets, KotlinOptions, KotlinPlanned, languages, passes, plan};
use dexrs_model::{AccessFlags, MethodId, Program};
use dexrs_types::UnitSignatures;

use common::plan_util;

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

/// Runs the Kotlin row `name` to a fixpoint over `unit`.
fn run_row(name: &str, unit: &mut UnitAst, facts: &UnitFacts<'_>) {
    let pass = passes()
        .iter()
        .find(|r| r.name() == name)
        .unwrap_or_else(|| panic!("row {name}"))
        .pass();
    let mut fuel = Fuel::new(1_000_000);
    let _ = run_fixpoint(unit, facts, &[pass], &mut fuel);
}

fn method_named(program: &Program<'_>, class: &str, name: &str, params: usize) -> MethodId {
    let s = program.symbols();
    let ty = s.lookup_type(class).unwrap();
    let def = program.class(ty).unwrap();
    def.methods
        .iter()
        .find(|m| {
            let sym = s.method(m.id);
            s.get_string(sym.name) == Some(name)
                && s.get_proto(sym.proto).unwrap().params.len() == params
        })
        .unwrap_or_else(|| panic!("{class}->{name}/{params}"))
        .id
}

/// Form 4 (`object`): `super(0)` alone prints `object Quit : Event(0)`; a constructor that
/// does more than `super(..)` keeps the JVM form.
#[test]
fn object_delegation_folds_super_args_and_refuses_a_busy_constructor() {
    plan_fixture(
        &fixture_dex("kotlin-objects.dex"),
        "objects",
        |program, plan_obj, _| {
            let s = program.symbols();
            let quit_ty = s.lookup_type("Lfx/kotlin/objects/Event$Quit;").unwrap();
            let quit = program.class_id(quit_ty).unwrap();
            let def = program.get_class_by_id(quit).unwrap();
            let ctor = method_named(program, "Lfx/kotlin/objects/Event$Quit;", "<init>", 0);
            let super_ctor = method_named(program, "Lfx/kotlin/objects/Event;", "<init>", 1);
            let to_string = method_named(program, "Lfx/kotlin/objects/Event$Quit;", "toString", 0);
            for busy in [false, true] {
                let mut m = MethodAst::new(
                    ctor,
                    MethodKind::Constructor,
                    AccessFlags::PRIVATE,
                    JType::VOID,
                );
                m.body.stmts.push(Stmt::CtorCall {
                    kind: CtorKind::Super,
                    outer: None,
                    ctor: Some(super_ctor),
                    args: vec![Expr::lit(Literal::Int(0), JType::INT)],
                    implicit: false,
                });
                if busy {
                    // `this.toString()` after `super(0)`: no object form.
                    m.body.stmts.push(Stmt::Expr(Expr::synth(
                        ExprKind::Call {
                            recv: Some(Box::new(Expr::synth(
                                ExprKind::This,
                                JType::class(quit_ty),
                            ))),
                            target: dexrs_ir::InvokeTarget::Method(to_string),
                            kind: dexrs_ir::InvokeKind::Virtual,
                            type_args: Vec::new(),
                            args: Vec::new(),
                        },
                        JType::VOID,
                    )));
                }
                let mut cls = ClassAst::new(quit, quit_ty, def.access);
                cls.superclass = def.superclass.map(JType::class);
                cls.members.push(MemberAst::Method(m));
                let mut unit = UnitAst::new(quit, vec![cls]);
                let lift = |m| plan_util::lift_method(program, m);
                let sigs = UnitSignatures::default();
                let facts = UnitFacts {
                    program,
                    plan: &plan_obj,
                    sigs: &sigs,
                    methods: &[],
                    lift_other: &lift,
                    unit: plan_obj.unit_of(quit).unwrap(),
                };
                run_row("object", &mut unit, &facts);
                let c = unit.class(quit).unwrap();
                let kd = c.kotlin.as_deref();
                if busy {
                    assert!(
                        kd.is_none_or(|k| k.kind != KClassKind::Object),
                        "a constructor doing more than super(..) is refused"
                    );
                    assert!(c.kotlin_log.iter().any(|(p, k)| *p == "object"
                        && matches!(k, KLog::Refused(r) if r.contains("does more than super"))));
                } else {
                    let kd = kd.expect("folded");
                    assert_eq!(kd.kind, KClassKind::Object);
                    let p = kd.primary.as_ref().expect("the delegation");
                    assert!(p.params.is_empty());
                    assert!(matches!(
                        p.delegation.as_deref(),
                        Some([Expr {
                            kind: ExprKind::Lit(Literal::Int(0)),
                            ..
                        }])
                    ));
                }
            }
        },
    );
}

/// Form 5 (`custom accessor`): a getter that reads the backing field of another instance
/// has no `field` form and keeps the JVM getter.
#[test]
fn backing_field_on_another_receiver_is_refused() {
    plan_fixture(
        &fixture_dex("kotlin-basics.dex"),
        "basics",
        |program, plan_obj, _| {
            let s = program.symbols();
            let ty = s.lookup_type("Lfx/kotlin/basics/Account;").unwrap();
            let cid = program.class_id(ty).unwrap();
            let def = program.get_class_by_id(cid).unwrap();
            let label = def
                .fields
                .iter()
                .find(|f| s.get_string(s.field(f.id).name) == Some("label"))
                .unwrap()
                .id;
            let str_ty = JType::class(s.lookup_type("Ljava/lang/String;").unwrap());
            let getter = method_named(program, "Lfx/kotlin/basics/Account;", "getLabel", 0);
            let mut g = MethodAst::new(
                getter,
                MethodKind::Instance,
                AccessFlags::PUBLIC,
                str_ty.clone(),
            );
            // `return ((Account) null).label`: the field of another receiver.
            g.body.stmts.push(Stmt::Return(Some(Expr::synth(
                ExprKind::Field {
                    obj: Some(Box::new(Expr::lit(Literal::Null, JType::class(ty)))),
                    field: label,
                },
                str_ty.clone(),
            ))));
            let mut cls = ClassAst::new(cid, ty, def.access);
            cls.members.push(MemberAst::Field(dexrs_ast::FieldAst::new(
                label,
                AccessFlags::PRIVATE,
                str_ty,
            )));
            cls.members.push(MemberAst::Method(g));
            let mut unit = UnitAst::new(cid, vec![cls]);
            let lift = |m| plan_util::lift_method(program, m);
            let sigs = UnitSignatures::default();
            let facts = UnitFacts {
                program,
                plan: &plan_obj,
                sigs: &sigs,
                methods: &[],
                lift_other: &lift,
                unit: plan_obj.unit_of(cid).unwrap(),
            };
            run_row("custom accessor", &mut unit, &facts);
            let c = unit.class(cid).unwrap();
            assert!(
                c.kotlin
                    .as_deref()
                    .is_none_or(|k| !k.properties.iter().any(|p| &*p.name == "label")),
                "no `field` form for another receiver's field"
            );
            assert!(c.kotlin_log.iter().any(|(p, k)| *p == "custom accessor"
                && matches!(k, KLog::Refused(r) if r.contains("references backing field"))));
        },
    );
}

fn kcx(backing_field: bool) -> KotlinBodyCx<'static> {
    KotlinBodyCx {
        suspend: false,
        composable: false,
        symbols: None,
        backing_field,
    }
}

/// `field` is valid only inside a custom accessor of a property with a backing field.
#[test]
fn verifier_accepts_field_only_in_an_accessor() {
    let mut body = Body::default();
    body.stmts.push(Stmt::Return(Some(Expr::synth(
        ExprKind::BackingField,
        JType::INT,
    ))));
    assert!(verify_kotlin(&body, MethodKind::Instance, &kcx(true)).is_ok());
    let err = verify_kotlin(&body, MethodKind::Instance, &kcx(false)).unwrap_err();
    assert_eq!(err.kind, BodyErrorKind::BackingFieldOutsideAccessor);
}

/// A local delegate is valid only as the initialiser of a declaration (`val x by d`).
#[test]
fn verifier_accepts_a_local_delegate_only_in_a_declaration() {
    let delegate = || {
        Expr::synth(
            ExprKind::LocalDelegate(Box::new(Expr::lit(Literal::Int(1), JType::INT))),
            JType::INT,
        )
    };
    let mut ok = Body::default();
    let x = ok.add_local(LocalDecl::var(JType::INT)).unwrap();
    ok.stmts.push(Stmt::Declare {
        local: x,
        init: Some(delegate()),
    });
    assert!(verify_kotlin(&ok, MethodKind::Static, &kcx(false)).is_ok());
    let mut bad = Body::default();
    bad.stmts.push(Stmt::Return(Some(delegate())));
    let err = verify_kotlin(&bad, MethodKind::Static, &kcx(false)).unwrap_err();
    assert_eq!(err.kind, BodyErrorKind::LocalDelegateOutsideDeclaration);
}

/// An `init` block that stores the backing field of a property whose accessors use
/// `field` is rejected (Kotlin would call the custom setter); the error names the getter so
/// the decompiler drops it and the property stays unfolded.
#[test]
fn verifier_rejects_an_init_block_storing_a_field_property() {
    let field = dexrs_model::FieldId(7);
    let getter = MethodId(11);
    let mut decl = KotlinClassDecl {
        kind: KClassKind::Class,
        modifiers: KModifiers::default(),
        type_params: Vec::new(),
        supertypes: Vec::new(),
        primary: None,
        properties: Vec::new(),
        init_order: Vec::new(),
        companion: None,
        locals: Vec::new(),
    };
    let mut get_body = Body::default();
    get_body.stmts.push(Stmt::Return(Some(Expr::synth(
        ExprKind::BackingField,
        JType::INT,
    ))));
    decl.properties.push(PropertyAst {
        name: "x".into(),
        ty: dexrs_ast::KType::not_null(JType::INT),
        mutable: false,
        field: Some(field),
        getter: Some(getter),
        setter: None,
        setter_access: None,
        lateinit: false,
        constant: false,
        jvm_field: false,
        init: None,
        delegate: None,
        get_body: Some(get_body),
        set_body: None,
        annotations: Vec::new(),
        modifiers: KModifiers::default(),
    });
    let store = Stmt::Expr(Expr::synth(
        ExprKind::Assign {
            target: Box::new(Expr::synth(
                ExprKind::Field {
                    obj: Some(Box::new(Expr::synth(ExprKind::This, JType::INT))),
                    field,
                },
                JType::INT,
            )),
            op: None,
            value: Box::new(Expr::lit(Literal::Int(3), JType::INT)),
        },
        JType::INT,
    ));
    let cid = dexrs_model::ClassId(0);
    let mut cls = ClassAst::new(cid, dexrs_model::TypeId(0), AccessFlags::PUBLIC);
    cls.kotlin = Some(Box::new(decl.clone()));
    assert!(verify_kotlin_class(&cls, false, None).is_ok());
    decl.init_order.push(KInit::Block(vec![store]));
    cls.kotlin = Some(Box::new(decl));
    let err = verify_kotlin_class(&cls, false, None).unwrap_err();
    assert_eq!(err.kind, BodyErrorKind::BackingFieldAssignedInInit);
    assert_eq!(err.prov.map(|p| p.method), Some(getter));
}

/// Form 7 (`local delegated property`): an escaped `$delegate` local (returned directly instead
/// of only accessed via `getValue`/`setValue`) is refused and keeps the JVM form.
#[test]
fn escaped_local_delegate_is_refused() {
    plan_fixture(
        &fixture_dex("kotlin-delegation.dex"),
        "delegation",
        |program, plan_obj, _| {
            let s = program.symbols();
            let ty = s
                .lookup_type("Lfx/kotlin/delegation/DelegationKt;")
                .unwrap();
            let cid = program.class_id(ty).unwrap();
            let mid = method_named(
                program,
                "Lfx/kotlin/delegation/DelegationKt;",
                "localDelegate",
                0,
            );
            let lazy_ty = JType::class(s.lookup_type("Lkotlin/Lazy;").unwrap());
            let mut m = MethodAst::new(
                mid,
                MethodKind::Static,
                AccessFlags::PUBLIC,
                lazy_ty.clone(),
            );
            let del = m
                .body
                .add_local(LocalDecl {
                    name_hint: Some(dexrs_ast::NameHint::Metadata("x$delegate".into())),
                    ..LocalDecl::var(lazy_ty.clone())
                })
                .unwrap();
            m.body.stmts.push(Stmt::Declare {
                local: del,
                init: Some(Expr::lit(Literal::Null, lazy_ty.clone())),
            });
            // Escape: returns the delegate object directly.
            m.body.stmts.push(Stmt::Return(Some(Expr::synth(
                ExprKind::Local(del),
                lazy_ty,
            ))));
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
                unit: plan_obj.unit_of(cid).unwrap(),
            };
            run_row("local delegated property", &mut unit, &facts);
            let after = unit.method(mid).unwrap().1;
            assert!(
                !after.body.stmts.iter().any(|st| matches!(
                    st,
                    Stmt::Declare {
                        init: Some(Expr {
                            kind: ExprKind::LocalDelegate(_),
                            ..
                        }),
                        ..
                    }
                )),
                "escaped delegate must not fold"
            );
            assert!(
                after
                    .kotlin_log
                    .iter()
                    .any(|(p, k)| *p == "local delegated property"
                        && matches!(k, KLog::Refused(r) if r.contains("escapes"))),
                "{:?}",
                after.kotlin_log
            );
        },
    );
}
