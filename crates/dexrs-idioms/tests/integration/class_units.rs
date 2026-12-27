//! Positive and negative tests of each class pass on units built by hand: a fixture unit
//! as the skeleton lays it out, with the code a condition is about changed by hand, so that
//! each test shows a pass firing on the shape it targets and leaving alone, for the stated
//! reason, the shape that breaks one of its conditions.

#![allow(
    clippy::many_single_char_names,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::indexing_slicing,
    reason = "tests assert on what they built"
)]

use super::class_common;

use class_common::{Built, BuiltUnit};
use dexrs_ast::{
    CtorKind, Expr, ExprKind, HideKind, JAnnotation, JAnnotationElement, JClassKind, JElementValue,
    JType, Literal, LocalId, MemberAst, MemberKey, MethodAst, Stmt, UnitAst,
};
use dexrs_idioms::class::{ClassVerdict, run_class_passes};
use dexrs_idioms::{Pass, Plan, PlanParts, RefKey, UnitFacts, UnitParts};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_model::{AccessFlags, FieldId, MethodId, Program, TypeId};

// ---------------------------------------------------------------------------------------
// Helpers

/// Runs `f` with the units of fixture `name` built.
fn with_units(name: &str, test: &str, f: impl FnOnce(&Program<'_>, &Built)) {
    class_common::with_fixture(name, test, |program| {
        let built = class_common::build(program, None);
        f(program, &built);
    });
}

fn unit_of<'a>(program: &Program<'_>, built: &'a Built, top: &str) -> &'a BuiltUnit {
    built
        .units
        .iter()
        .find(|u| {
            program
                .symbols()
                .type_desc(program.class_by_id(u.unit.top).ty)
                == top
        })
        .unwrap_or_else(|| panic!("no unit {top}"))
}

fn method(program: &Program<'_>, desc: &str) -> MethodId {
    program
        .symbols()
        .lookup_method_desc(desc)
        .unwrap_or_else(|| panic!("method {desc}"))
}

fn field(program: &Program<'_>, desc: &str) -> FieldId {
    program
        .symbols()
        .lookup_field_desc(desc)
        .unwrap_or_else(|| panic!("field {desc}"))
}

fn ty(program: &Program<'_>, desc: &str) -> TypeId {
    program
        .symbols()
        .lookup_type(desc)
        .unwrap_or_else(|| panic!("type {desc}"))
}

fn method_mut(unit: &mut UnitAst, m: MethodId) -> &mut MethodAst {
    unit.method_mut(m).expect("method in the unit")
}

/// The facts of `u`, with lifting outside the unit available.
fn facts<'a>(
    program: &'a Program<'a>,
    built: &'a Built,
    u: &'a BuiltUnit,
    lift: &'a (dyn Fn(MethodId) -> Option<dexrs_ir::MethodIr> + Sync),
) -> UnitFacts<'a> {
    class_common::facts(program, built, u, lift)
}

/// Runs the registered pass named `name` once.
fn run_one(name: &str, unit: &mut UnitAst, facts: &UnitFacts<'_>) -> bool {
    let pass: &dyn Pass = dexrs_idioms::class::passes()
        .into_iter()
        .find(|p| p.name() == name)
        .unwrap_or_else(|| panic!("no pass {name}"));
    pass.run(unit, facts, &mut Fuel::new(100_000_000))
}

/// Every verdict of the class passes over `unit`, to their fixpoint.
fn verdicts(unit: &mut UnitAst, facts: &UnitFacts<'_>) -> Vec<ClassVerdict> {
    run_class_passes(unit, facts, &mut Fuel::new(100_000_000))
}

fn has_verdict(
    v: &[ClassVerdict],
    pass: &str,
    subject: MemberKey,
    fired: bool,
    reason: &str,
) -> bool {
    v.iter()
        .any(|x| x.pass == pass && x.subject == subject && x.fired == fired && x.reason == reason)
}

fn class_key(program: &Program<'_>, desc: &str) -> MemberKey {
    MemberKey::Class(program.class_id(ty(program, desc)).expect("class"))
}

fn local(l: LocalId, t: JType) -> Expr {
    Expr::local(l, t)
}

fn assign(target: Expr, value: Expr) -> Stmt {
    let t = target.ty.clone();
    Stmt::Expr(Expr::synth(
        ExprKind::Assign {
            target: Box::new(target),
            op: None,
            value: Box::new(value),
        },
        t,
    ))
}

fn static_field(f: FieldId, t: JType) -> Expr {
    Expr::synth(
        ExprKind::Field {
            obj: None,
            field: f,
        },
        t,
    )
}

fn this_field(owner: TypeId, f: FieldId, t: JType) -> Expr {
    Expr::synth(
        ExprKind::Field {
            obj: Some(Box::new(Expr::synth(ExprKind::This, JType::class(owner)))),
            field: f,
        },
        t,
    )
}

fn int(v: i32) -> Expr {
    Expr::lit(Literal::Int(v), JType::INT)
}

/// Counts the expressions of `stmts` that `pred` accepts.
fn count(stmts: &[Stmt], pred: impl Fn(&Expr) -> bool) -> usize {
    dexrs_idioms::walk::find_exprs(stmts, pred).items.len()
}

const INNER: &str = "Lfx/java/inner/Inner;";

// ---------------------------------------------------------------------------------------
// Inner and local classes

#[test]
fn inner_classes_drop_the_outer_instance_and_place_local_classes() {
    with_units("java-inner", "inner_classes", |program, built| {
        let u = unit_of(program, built, INNER);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        assert!(run_one("inner and local classes", &mut unit, &f));
        // In: no parameter, no store, `Inner.this` instead of `this.this$0`.
        let ctor = method(
            program,
            "Lfx/java/inner/Inner$In;-><init>(Lfx/java/inner/Inner;)V",
        );
        let m = unit.method(ctor).unwrap().1;
        assert!(m.params.is_empty());
        assert!(matches!(
            m.body.stmts.first(),
            Some(Stmt::CtorCall {
                kind: CtorKind::Super,
                ..
            })
        ));
        let this0 = field(
            program,
            "Lfx/java/inner/Inner$In;->this$0:Lfx/java/inner/Inner;",
        );
        assert_eq!(
            unit.field(this0)
                .unwrap()
                .1
                .hidden
                .as_ref()
                .map(|h| h.why.clone()),
            Some(HideKind::InnerClassField)
        );
        let outer = method(
            program,
            "Lfx/java/inner/Inner$In;->outer()Lfx/java/inner/Inner;",
        );
        let body = &unit.method(outer).unwrap().1.body.stmts;
        assert!(
            matches!(body.as_slice(), [Stmt::Return(Some(e))] if matches!(e.kind, ExprKind::OuterThis(t) if t == ty(program, INNER)))
        );
        // makeInOf: `other.new In()`, the null check absorbed.
        let make = method(
            program,
            "Lfx/java/inner/Inner;->makeInOf(Lfx/java/inner/Inner;)Lfx/java/inner/Inner$In;",
        );
        let body = &unit.method(make).unwrap().1.body.stmts;
        assert_eq!(body.len(), 1, "requireNonNull absorbed");
        assert_eq!(
            count(
                body,
                |e| matches!(&e.kind, ExprKind::New { outer: Some(_), args, .. } if args.is_empty())
            ),
            1
        );
        // The local class is declared in local(int), after its captured variable.
        let local_m = method(
            program,
            "Lfx/java/inner/Inner;->local(I)Lfx/java/inner/Inner$Op;",
        );
        let body = &unit.method(local_m).unwrap().1.body.stmts;
        assert!(
            matches!(
                body.as_slice(),
                [Stmt::Declare { .. }, Stmt::LocalClass(_), Stmt::Return(_)]
            ),
            "{body:?}"
        );
    });
}

/// `tests/data/review_shapes.dex` (d8 debug, with `MethodParameters`) or its release build
/// (without them).
fn review_shapes(release: bool) -> &'static str {
    if release {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/review_shapes.release.dex"
        )
    } else {
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/review_shapes.dex")
    }
}

/// The field reads of `stmts` of field `name` through an `Outer.this`, and through a local.
fn reads_of(program: &Program<'_>, stmts: &[Stmt], name: &str) -> (usize, usize) {
    let named = |f: &FieldId| {
        program
            .symbols()
            .get_field(*f)
            .and_then(|s| program.symbols().get_string(s.name))
            == Some(name)
    };
    let through_outer = count(
        stmts,
        |e| matches!(&e.kind, ExprKind::Field { obj: Some(o), field } if named(field) && matches!(o.kind, ExprKind::OuterThis(_))),
    );
    let through_local = count(
        stmts,
        |e| matches!(&e.kind, ExprKind::Field { obj: Some(o), field } if named(field) && matches!(o.kind, ExprKind::Local(_))),
    );
    (through_outer, through_local)
}

#[test]
fn inner_classes_read_a_capture_of_the_outer_type_as_the_captured_variable() {
    // javac 25 --release 17, d8: `new Runnable() { .. v + " " + other.v .. }` in an instance
    // method with `Node other`, the same as a local class, and both again in static
    // methods. The capture `val$other` has the enclosing class's type but is not the outer
    // instance; the debug build has MethodParameters, the release build does not.
    for release in [false, true] {
        with_units(
            review_shapes(release),
            "outer_typed_captures",
            |program, built| {
                let u = unit_of(program, built, "Ly/Node;");
                let lift = |m| class_common::lift_one(program, m);
                let f = facts(program, built, u, &lift);
                let mut unit = u.unit.clone();
                let v = verdicts(&mut unit, &f);
                let body = |desc: &str| {
                    unit.method(method(program, desc))
                        .unwrap()
                        .1
                        .body
                        .stmts
                        .clone()
                };
                // Instance method: `Node.this.v` and `other.v`.
                let run = body("Ly/Node$1;->run()V");
                assert_eq!(reads_of(program, &run, "v"), (1, 1), "{run:?}");
                let g = body("Ly/Node$1L;->g()I");
                assert_eq!(reads_of(program, &g, "v"), (1, 1), "{g:?}");
                // Static method: no outer instance, `other` captured.
                let run = body("Ly/Node$2;->run()V");
                assert_eq!(reads_of(program, &run, "v"), (0, 1), "{run:?}");
                let g = body("Ly/Node$1S;->g()I");
                assert_eq!(reads_of(program, &g, "v"), (0, 1), "{g:?}");
                for (c, what) in [
                    ("Ly/Node$1;", "anonymous class captures"),
                    ("Ly/Node$2;", "anonymous class captures"),
                    ("Ly/Node$1L;", "local class"),
                    ("Ly/Node$1S;", "local class"),
                ] {
                    assert!(
                        has_verdict(
                            &v,
                            "inner and local classes",
                            class_key(program, c),
                            true,
                            what
                        ),
                        "{c} (release {release}): {v:?}"
                    );
                }
                let java = class_common::java(program, &built.plan, &unit);
                assert!(!java.contains("Node.this.v * 10 + Node.this.v"), "{java}");
                assert!(java.contains(".v * 10 + Node.this.v"), "{java}");
            },
        );
    }
}

#[test]
fn inner_classes_read_captures_of_an_interface_default_method_as_variables() {
    // fx.java.interfaces: `default IntOp andThen(IntOp next) { IntOp self = this; return new
    // IntOp() { .. next.apply(self.apply(a, b), b) .. }; }`: both captures have the type
    // IntOp, the enclosing interface; reading one as `IntOp.this` changes useOps' result.
    with_units("java-interfaces", "interface_captures", |program, built| {
        let u = unit_of(program, built, "Lfx/java/interfaces/Interfaces;");
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        verdicts(&mut unit, &f);
        let apply = method(
            program,
            "Lfx/java/interfaces/Interfaces$IntOp$1;->apply(II)I",
        );
        let m = unit.method(apply).unwrap().1;
        assert_eq!(
            count(&m.body.stmts, |e| matches!(e.kind, ExprKind::OuterThis(_))),
            0,
            "{:?}",
            m.body.stmts
        );
        assert_eq!(
            m.body
                .locals
                .iter()
                .filter(|d| matches!(d.role, dexrs_ast::LocalRole::Captured(_)))
                .count(),
            2
        );
    });
}

#[test]
fn inner_classes_leave_a_class_whose_outer_field_is_read_through_another_object() {
    with_units("java-inner", "inner_classes_negative", |program, built| {
        let u = unit_of(program, built, INNER);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        // useAll reads `in.this$0` through its local `in`.
        let use_all = method(program, "Lfx/java/inner/Inner;->useAll()I");
        let this0 = field(
            program,
            "Lfx/java/inner/Inner$In;->this$0:Lfx/java/inner/Inner;",
        );
        let inner_ty = ty(program, INNER);
        let m = method_mut(&mut unit, use_all);
        let in_local = m
            .body
            .locals
            .iter()
            .position(|d| d.ty.class_id() == Some(ty(program, "Lfx/java/inner/Inner$In;")))
            .and_then(LocalId::from_index)
            .expect("the local in");
        let read = Expr::synth(
            ExprKind::Field {
                obj: Some(Box::new(local(
                    in_local,
                    JType::class(ty(program, "Lfx/java/inner/Inner$In;")),
                ))),
                field: this0,
            },
            JType::class(inner_ty),
        );
        let last = m.body.stmts.len() - 1;
        m.body.stmts.insert(last, Stmt::Expr(read));
        let v = verdicts(&mut unit, &f);
        assert!(has_verdict(
            &v,
            "inner and local classes",
            class_key(program, "Lfx/java/inner/Inner$In;"),
            false,
            "synthetic field read through another object"
        ));
        assert!(unit.field(this0).unwrap().1.hidden.is_none());
    });
}

#[test]
fn inner_classes_count_an_increment_of_a_capture_as_a_write() {
    with_units("java-inner", "inner_classes_increment", |program, built| {
        let u = unit_of(program, built, INNER);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        let local_op = ty(program, "Lfx/java/inner/Inner$1LocalOp;");
        let base = field(program, "Lfx/java/inner/Inner$1LocalOp;->val$base:I");
        let apply = method(program, "Lfx/java/inner/Inner$1LocalOp;->apply(I)I");
        let inc = Expr::synth(
            ExprKind::Unary {
                op: dexrs_ast::JUnOp::PostInc,
                e: Box::new(this_field(local_op, base, JType::INT)),
            },
            JType::INT,
        );
        method_mut(&mut unit, apply)
            .body
            .stmts
            .insert(0, Stmt::Expr(inc));
        let v = verdicts(&mut unit, &f);
        assert!(has_verdict(
            &v,
            "inner and local classes",
            class_key(program, "Lfx/java/inner/Inner$1LocalOp;"),
            false,
            "synthetic field written elsewhere"
        ));
        assert!(unit.field(base).unwrap().1.hidden.is_none());
    });
}

// ---------------------------------------------------------------------------------------
// Anonymous classes

#[test]
fn anonymous_classes_print_at_their_one_creation_site() {
    with_units("java-inner", "anonymous", |program, built| {
        let u = unit_of(program, built, INNER);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        verdicts(&mut unit, &f);
        let anon = method(
            program,
            "Lfx/java/inner/Inner;->anonymous(I)Lfx/java/inner/Inner$Op;",
        );
        let body = &unit.method(anon).unwrap().1.body.stmts;
        let op = ty(program, "Lfx/java/inner/Inner$Op;");
        assert_eq!(
            count(
                body,
                |e| matches!(&e.kind, ExprKind::New { body: Some(_), ty, args, .. } if ty.class_id() == Some(op) && args.is_empty())
            ),
            1
        );
        let c = unit
            .class(
                program
                    .class_id(ty(program, "Lfx/java/inner/Inner$1;"))
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(
            c.hidden.as_ref().map(|h| h.why.clone()),
            Some(HideKind::Anonymous)
        );
        // The captured parameter reads the method's variable.
        let apply = method(program, "Lfx/java/inner/Inner$1;->apply(I)I");
        let m = unit.method(apply).unwrap().1;
        assert!(
            m.body
                .locals
                .iter()
                .any(|d| matches!(d.role, dexrs_ast::LocalRole::Captured(_)))
        );
    });
}

#[test]
fn anonymous_classes_created_twice_are_left_alone() {
    with_units("java-inner", "anonymous_negative", |program, built| {
        let u = unit_of(program, built, INNER);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        // The inner pass first (it needs the one site), then a second creation of Inner$2.
        assert!(run_one("inner and local classes", &mut unit, &f));
        let sub = method(
            program,
            "Lfx/java/inner/Inner;->anonymousSubclass()Lfx/java/inner/Inner$Nested;",
        );
        let site = match unit.method(sub).unwrap().1.body.stmts.as_slice() {
            [Stmt::Return(Some(e))] => e.clone(),
            other => panic!("{other:?}"),
        };
        method_mut(&mut unit, sub)
            .body
            .stmts
            .insert(0, Stmt::Expr(site));
        let v = verdicts(&mut unit, &f);
        assert!(has_verdict(
            &v,
            "anonymous classes",
            class_key(program, "Lfx/java/inner/Inner$2;"),
            false,
            "not created at one site"
        ));
    });
}

// ---------------------------------------------------------------------------------------
// Accessors

#[test]
fn accessors_fold_into_their_callers_and_hide() {
    with_units("java-inner", "accessors", |program, built| {
        let u = unit_of(program, built, INNER);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        assert!(run_one("accessors", &mut unit, &f));
        let read = method(program, "Lfx/java/inner/Inner$In;->read()I");
        let body = &unit.method(read).unwrap().1.body.stmts;
        let secret = field(program, "Lfx/java/inner/Inner;->secret:I");
        assert_eq!(
            count(
                body,
                |e| matches!(&e.kind, ExprKind::Field { field, .. } if *field == secret)
            ),
            1
        );
        let get = method(
            program,
            "Lfx/java/inner/Inner;->-$$Nest$fgetsecret(Lfx/java/inner/Inner;)I",
        );
        assert_eq!(
            unit.method(get)
                .unwrap()
                .1
                .hidden
                .as_ref()
                .map(|h| h.why.clone()),
            Some(HideKind::Accessor)
        );
    });
}

#[test]
fn accessors_reading_a_parameter_twice_are_left_alone() {
    with_units("java-inner", "accessors_negative", |program, built| {
        let u = unit_of(program, built, INNER);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        // `inner.secret = i` becomes `inner.secret = inner.secret`.
        let put = method(
            program,
            "Lfx/java/inner/Inner;->-$$Nest$fputsecret(Lfx/java/inner/Inner;I)V",
        );
        let m = method_mut(&mut unit, put);
        let Some(Stmt::Expr(Expr {
            kind: ExprKind::Assign { target, .. },
            ..
        })) = m.body.stmts.first().cloned()
        else {
            panic!("shape");
        };
        m.body.stmts = vec![assign((*target).clone(), *target)];
        let v = verdicts(&mut unit, &f);
        assert!(has_verdict(
            &v,
            "accessors",
            MemberKey::Method(put),
            false,
            "reads a parameter twice"
        ));
        assert!(unit.method(put).unwrap().1.hidden.is_none());
        // Its call stays a call.
        let write = method(program, "Lfx/java/inner/Inner$In;->write(I)V");
        let body = &unit.method(write).unwrap().1.body.stmts;
        assert_eq!(
            count(body, |e| dexrs_idioms::walk::called_method(e) == Some(put)),
            1
        );
    });
}

// ---------------------------------------------------------------------------------------
// Access constructors

const ENUMS: &str = "Lfx/java/enums/Enums;";

#[test]
fn access_constructors_retarget_their_callers_and_hide_with_the_tag() {
    with_units("java-enums", "access", |program, built| {
        let u = unit_of(program, built, ENUMS);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        assert!(run_one("access constructors", &mut unit, &f));
        let access = method(
            program,
            "Lfx/java/enums/Enums$Op;-><init>(Ljava/lang/String;ILjava/lang/String;Lfx/java/enums/Enums-IA;)V",
        );
        assert_eq!(
            unit.method(access)
                .unwrap()
                .1
                .hidden
                .as_ref()
                .map(|h| h.why.clone()),
            Some(HideKind::AccessConstructor)
        );
        let tag = program
            .class_id(ty(program, "Lfx/java/enums/Enums-IA;"))
            .unwrap();
        assert!(
            unit.class(tag).unwrap().hidden.is_some(),
            "the tag class goes too"
        );
    });
}

#[test]
fn access_constructor_calls_without_a_null_tag_stay() {
    with_units("java-enums", "access_negative", |program, built| {
        let u = unit_of(program, built, ENUMS);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        // Every call passes `0` instead of `null` as the tag.
        let access = method(
            program,
            "Lfx/java/enums/Enums$Op;-><init>(Ljava/lang/String;ILjava/lang/String;Lfx/java/enums/Enums-IA;)V",
        );
        for c in &mut unit.classes {
            for m in &mut c.members {
                if let MemberAst::Method(m) = m {
                    for s in &mut m.body.stmts {
                        if let Stmt::CtorCall {
                            ctor: Some(k),
                            args,
                            ..
                        } = s
                        {
                            if *k == access {
                                if let Some(last) = args.last_mut() {
                                    *last = int(0);
                                }
                            }
                        }
                    }
                }
            }
        }
        run_one("access constructors", &mut unit, &f);
        // The super(.., 0) calls keep the access constructor and their four arguments.
        let sub = method(
            program,
            "Lfx/java/enums/Enums$Op$1;-><init>(Ljava/lang/String;ILjava/lang/String;)V",
        );
        assert!(matches!(
            unit.method(sub).unwrap().1.body.stmts.first(),
            Some(Stmt::CtorCall { ctor: Some(k), args, .. }) if *k == access && args.len() == 4
        ));
    });
}

// ---------------------------------------------------------------------------------------
// Enums

#[test]
fn enums_recover_their_constants_and_hide_their_support() {
    with_units("java-enums", "enums", |program, built| {
        let u = unit_of(program, built, ENUMS);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        verdicts(&mut unit, &f);
        let simple = unit
            .class(
                program
                    .class_id(ty(program, "Lfx/java/enums/Enums$Simple;"))
                    .unwrap(),
            )
            .unwrap();
        let names: Vec<&str> = simple
            .enum_constants
            .iter()
            .map(|k| {
                program
                    .symbols()
                    .get_string(program.symbols().get_field(k.field).unwrap().name)
                    .unwrap()
            })
            .collect();
        assert_eq!(names, ["A", "B", "C"]);
        let op = unit
            .class(
                program
                    .class_id(ty(program, "Lfx/java/enums/Enums$Op;"))
                    .unwrap(),
            )
            .unwrap();
        assert!(
            op.enum_constants
                .iter()
                .all(|k| k.body.is_some() && k.args.len() == 1)
        );
        let values = method(
            program,
            "Lfx/java/enums/Enums$Simple;->values()[Lfx/java/enums/Enums$Simple;",
        );
        assert_eq!(
            unit.method(values)
                .unwrap()
                .1
                .hidden
                .as_ref()
                .map(|h| h.why.clone()),
            Some(HideKind::EnumSupport)
        );
        let planet = method(
            program,
            "Lfx/java/enums/Enums$Planet;-><init>(Ljava/lang/String;IDD)V",
        );
        let m = unit.method(planet).unwrap().1;
        assert_eq!(m.params.len(), 2, "name and ordinal dropped");
        assert!(matches!(
            m.body.stmts.first(),
            Some(Stmt::CtorCall { implicit: true, .. })
        ));
    });
}

#[test]
fn enums_with_ordinals_out_of_order_are_left_alone() {
    with_units("java-enums", "enums_negative", |program, built| {
        let u = unit_of(program, built, ENUMS);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        let clinit = method(program, "Lfx/java/enums/Enums$Simple;-><clinit>()V");
        let m = method_mut(&mut unit, clinit);
        // `A = new Simple("A", 1)`.
        let mut done = false;
        dexrs_idioms::walk::rewrite_exprs(&mut m.body.stmts, |e| {
            if let ExprKind::New { args, .. } = &mut e.kind {
                if !done && args.len() == 2 {
                    args[1] = int(1);
                    done = true;
                    return true;
                }
            }
            false
        });
        assert!(done);
        let v = verdicts(&mut unit, &f);
        assert!(has_verdict(
            &v,
            "enums",
            class_key(program, "Lfx/java/enums/Enums$Simple;"),
            false,
            "ordinal out of order"
        ));
        let simple = unit
            .class(
                program
                    .class_id(ty(program, "Lfx/java/enums/Enums$Simple;"))
                    .unwrap(),
            )
            .unwrap();
        assert!(simple.enum_constants.is_empty());
        // Nor does the field-initialisers pass turn the constants into `E A = new E(..)`.
        assert!(
            simple
                .fields()
                .filter(|x| x.access.is_enum())
                .all(|x| x.init.is_none())
        );
        assert!(has_verdict(
            &v,
            "field initialisers",
            MemberKey::Method(clinit),
            false,
            "store to an enum constant"
        ));
    });
}

#[test]
fn enums_recover_narrowed_ordinal_literal_and_r8_stripped_ordinal_param() {
    with_units(
        "java-enums",
        "enums_narrow_and_stripped",
        |program, built| {
            // 1. Narrowed byte literal ordinal (d8/R8 sharing a `const/4 0` across `int` ordinal
            //    and a `byte` constructor argument).
            let u = unit_of(program, built, ENUMS);
            let lift = |m| class_common::lift_one(program, m);
            let f = facts(program, built, u, &lift);
            let mut unit = u.unit.clone();
            let clinit = method(program, "Lfx/java/enums/Enums$Simple;-><clinit>()V");
            let m = method_mut(&mut unit, clinit);
            let mut patched = 0usize;
            dexrs_idioms::walk::rewrite_exprs(&mut m.body.stmts, |e| {
                if let ExprKind::New { args, .. } = &mut e.kind {
                    if args.len() == 2 {
                        if let ExprKind::Lit(Literal::Int(ord)) = args[1].kind {
                            args[1] =
                                Expr::synth(ExprKind::Lit(Literal::Byte(ord as i8)), JType::BYTE);
                            patched += 1;
                            return true;
                        }
                    }
                }
                false
            });
            assert_eq!(patched, 3);
            verdicts(&mut unit, &f);
            let simple = unit
                .class(
                    program
                        .class_id(ty(program, "Lfx/java/enums/Enums$Simple;"))
                        .unwrap(),
                )
                .unwrap();
            assert_eq!(simple.enum_constants.len(), 3);

            // 2. R8-stripped ordinal parameter on a single-constant enum constructor:
            //    `<init>(String name)` calling `super(name, 0)` with only 1 parameter in `params`.
            let mut unit2 = u.unit.clone();
            let ctor = method(
                program,
                "Lfx/java/enums/Enums$Simple;-><init>(Ljava/lang/String;I)V",
            );
            let cm = method_mut(&mut unit2, ctor);
            assert_eq!(cm.params.len(), 2);
            cm.params.pop();
            for s in &mut cm.body.stmts {
                if let Stmt::CtorCall { args, .. } = s {
                    if args.len() == 2 {
                        args[1] = int(0);
                    }
                }
            }
            let simple_cid = program
                .class_id(ty(program, "Lfx/java/enums/Enums$Simple;"))
                .unwrap();
            let f_a = field(
                program,
                "Lfx/java/enums/Enums$Simple;->A:Lfx/java/enums/Enums$Simple;",
            );
            let f_b = field(
                program,
                "Lfx/java/enums/Enums$Simple;->B:Lfx/java/enums/Enums$Simple;",
            );
            let f_c = field(
                program,
                "Lfx/java/enums/Enums$Simple;->C:Lfx/java/enums/Enums$Simple;",
            );
            if let Some(cls) = unit2.classes.iter_mut().find(|c| c.id == simple_cid) {
                cls.members.retain(
                    |mem| !matches!(mem, MemberAst::Field(fl) if fl.id == f_b || fl.id == f_c),
                );
            }
            let values_m = method(
                program,
                "Lfx/java/enums/Enums$Simple;->$values()[Lfx/java/enums/Enums$Simple;",
            );
            if let Some(vm) = unit2.method_mut(values_m) {
                dexrs_idioms::walk::rewrite_exprs(&mut vm.body.stmts, |e| {
                    if let ExprKind::NewArray {
                        init: Some(items), ..
                    } = &mut e.kind
                    {
                        items.truncate(1);
                        return true;
                    }
                    false
                });
            }
            let cm_clinit = method_mut(&mut unit2, clinit);
            cm_clinit.body.stmts.retain(|s| {
                !matches!(
                    dexrs_idioms::walk::as_assignment(s)
                        .and_then(|(t, _)| dexrs_idioms::walk::as_field(t)),
                    Some((None, fld)) if fld == f_b || fld == f_c
                )
            });
            dexrs_idioms::walk::rewrite_exprs(&mut cm_clinit.body.stmts, |e| {
                if let ExprKind::New { args, .. } = &mut e.kind {
                    if args.len() == 2 {
                        args.pop();
                        return true;
                    }
                }
                false
            });
            verdicts(&mut unit2, &f);
            let simple2 = unit2.class(simple_cid).unwrap();
            assert_eq!(simple2.enum_constants.len(), 1);
            assert_eq!(simple2.enum_constants[0].field, f_a);
            assert!(unit2.method(ctor).unwrap().1.params.is_empty());
        },
    );
}

// ---------------------------------------------------------------------------------------
// Lambdas

const INDY: &str = "Lfx/java/invokedynamic/InvokeDynamic;";

#[test]
fn lambdas_inline_their_implementation_and_build_method_references() {
    with_units("java-invokedynamic", "lambdas", |program, built| {
        let u = unit_of(program, built, INDY);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        assert!(run_one("lambdas", &mut unit, &f));
        let capturing = method(
            program,
            "Lfx/java/invokedynamic/InvokeDynamic;->capturing(I)Ljava/util/function/IntUnaryOperator;",
        );
        let body = &unit.method(capturing).unwrap().1.body.stmts;
        assert!(
            matches!(body.as_slice(), [Stmt::Return(Some(e))] if matches!(e.kind, ExprKind::Lambda { .. }))
        );
        let imp = method(
            program,
            "Lfx/java/invokedynamic/InvokeDynamic;->lambda$capturing$0(II)I",
        );
        assert_eq!(
            unit.method(imp)
                .unwrap()
                .1
                .hidden
                .as_ref()
                .map(|h| h.why.clone()),
            Some(HideKind::Lambda)
        );
        let unbound = method(
            program,
            "Lfx/java/invokedynamic/InvokeDynamic;->unbound()Ljava/util/function/Function;",
        );
        let body = &unit.method(unbound).unwrap().1.body.stmts;
        assert!(
            matches!(body.as_slice(), [Stmt::Return(Some(e))] if matches!(e.kind, ExprKind::MethodRef { .. }))
        );
        // The serializable lambda carries its intersection cast.
        let ser = method(
            program,
            "Lfx/java/invokedynamic/InvokeDynamic;->serializable()Ljava/util/Comparator;",
        );
        let body = &unit.method(ser).unwrap().1.body.stmts;
        assert!(
            matches!(body.as_slice(), [Stmt::Return(Some(e))] if matches!(&e.kind, ExprKind::Cast { ty: JType::Intersection(p), e } if p.len() == 2 && matches!(e.kind, ExprKind::Lambda { .. })))
        );
        let de = method(
            program,
            "Lfx/java/invokedynamic/InvokeDynamic;->$deserializeLambda$(Ljava/lang/invoke/SerializedLambda;)Ljava/lang/Object;",
        );
        assert_eq!(
            unit.method(de)
                .unwrap()
                .1
                .hidden
                .as_ref()
                .map(|h| h.why.clone()),
            Some(HideKind::DeserializeLambda)
        );
    });
}

#[test]
fn a_method_reference_at_an_erased_interface_prints_as_a_lambda_with_its_casts() {
    // `Function unbound() { return String::length; }` with a raw result: `Function.apply` takes
    // an Object there, which `String::length` does not.
    with_units("java-invokedynamic", "lambdas_erased", |program, built| {
        let u = unit_of(program, built, INDY);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        let unbound = method(
            program,
            "Lfx/java/invokedynamic/InvokeDynamic;->unbound()Ljava/util/function/Function;",
        );
        let m = method_mut(&mut unit, unbound);
        m.ret = m.ret.raw();
        assert!(run_one("lambdas", &mut unit, &f));
        let body = &unit.method(unbound).unwrap().1.body;
        let [Stmt::Return(Some(e))] = body.stmts.as_slice() else {
            panic!("{:?}", body.stmts);
        };
        let ExprKind::Lambda {
            params, body: b, ..
        } = &e.kind
        else {
            panic!("{e:?}");
        };
        let object = program.object_type();
        assert_eq!(body.locals[params[0].index()].ty, JType::class(object));
        let dexrs_ast::LambdaBody::Expr(call) = b else {
            panic!("{b:?}");
        };
        assert!(
            matches!(&call.kind, ExprKind::Call { recv: Some(r), .. } if matches!(r.kind, ExprKind::Cast { .. })),
            "{call:?}"
        );
    });
}

#[test]
fn lambdas_capturing_a_reassigned_variable_or_without_target_type_stay() {
    with_units(
        "java-invokedynamic",
        "lambdas_negative",
        |program, built| {
            let u = unit_of(program, built, INDY);
            let lift = |m| class_common::lift_one(program, m);
            let f = facts(program, built, u, &lift);
            let mut unit = u.unit.clone();
            // capturing(int k): `k = k + 1;` before the lambda.
            let capturing = method(
                program,
                "Lfx/java/invokedynamic/InvokeDynamic;->capturing(I)Ljava/util/function/IntUnaryOperator;",
            );
            let m = method_mut(&mut unit, capturing);
            let k = m.params[0].local;
            m.body.stmts.insert(0, assign(local(k, JType::INT), int(1)));
            // unbound(): the call site as a statement, where nothing gives it a target type.
            let unbound = method(
                program,
                "Lfx/java/invokedynamic/InvokeDynamic;->unbound()Ljava/util/function/Function;",
            );
            let m = method_mut(&mut unit, unbound);
            let Some(Stmt::Return(Some(site))) = m.body.stmts.first().cloned() else {
                panic!("shape");
            };
            m.body.stmts.insert(0, Stmt::Expr(site));
            let v = verdicts(&mut unit, &f);
            assert!(has_verdict(
                &v,
                "lambdas",
                MemberKey::Method(capturing),
                false,
                "captured value is not a final variable"
            ));
            assert!(has_verdict(
                &v,
                "lambdas",
                MemberKey::Method(unbound),
                false,
                "no target type for a generic interface"
            ));
            let body = &unit.method(capturing).unwrap().1.body.stmts;
            assert_eq!(
                count(body, |e| matches!(e.kind, ExprKind::CallSite { .. })),
                1,
                "left raw"
            );
            let imp = method(
                program,
                "Lfx/java/invokedynamic/InvokeDynamic;->lambda$capturing$0(II)I",
            );
            assert!(unit.method(imp).unwrap().1.hidden.is_none());
        },
    );
}

const LAMBDA_METHOD: &str = "Lcom/android/tools/r8/annotations/LambdaMethod;";

/// d8's `@LambdaMethod(holder = .., method = .., proto = ..)` as the skeleton translates it.
fn lambda_method(program: &Program<'_>, holder: &str, name: &str, proto: &str) -> JAnnotation {
    let element = |n: &str, v: &str| JAnnotationElement {
        name: n.into(),
        method: None,
        value: JElementValue::Lit(Literal::string(v)),
    };
    JAnnotation {
        ty: ty(program, LAMBDA_METHOD),
        elements: vec![
            element("holder", holder),
            element("method", name),
            element("proto", proto),
        ],
    }
}

#[test]
fn lambdas_fold_d8_lambda_classes_their_lambda_method_annotation_names() {
    with_units("java-inner", "lambda_classes", |program, _| {
        // Inner's unit with d8's LambdaMethod annotation class, which the lambda classes'
        // annotations name (the plan collects annotation references; the tests' do not).
        let decl = class_common::decl_refs(program);
        let (_, groups) = class_common::plan_units(program, None);
        let lm_ty = ty(program, LAMBDA_METHOD);
        let lm = program.class_id(lm_ty).unwrap();
        let top = program.class_id(ty(program, INNER)).unwrap();
        let lambda0 = program
            .class_id(ty(program, "Lfx/java/inner/Inner$0;"))
            .unwrap();
        let lambda3 = program
            .class_id(ty(program, "Lfx/java/inner/Inner$3;"))
            .unwrap();
        // A constructor reference (Inner::new), and targets d8 reaches through a static
        // synthetic forwarder `$r8$lambda$..` (this::priv unbound, a capturing lambda).
        let lambda7 = program
            .class_id(ty(program, "Lfx/java/inner/Inner$7;"))
            .unwrap();
        let lambda8 = program
            .class_id(ty(program, "Lfx/java/inner/Inner$8;"))
            .unwrap();
        let lambda9 = program
            .class_id(ty(program, "Lfx/java/inner/Inner$9;"))
            .unwrap();
        let mut decl = decl;
        for c in [lambda0, lambda3, lambda7, lambda8, lambda9] {
            decl.add(RefKey::Class(lm_ty), c);
        }
        let units: Vec<UnitParts> = groups
            .iter()
            .filter(|(_, t, _)| *t != lm)
            .map(|(_, t, classes)| {
                let mut classes = classes.clone();
                if *t == top {
                    classes.push(lm);
                }
                UnitParts { top: *t, classes }
            })
            .collect();
        let plan = Plan::new(
            program,
            PlanParts {
                units,
                decl_refs: decl,
                ..PlanParts::default()
            },
        )
        .unwrap();
        let id = plan.unit_of_top(top).unwrap();
        let classes = plan.unit(id).unwrap().classes().to_vec();
        let u = class_common::build_unit(program, id, top, &classes);
        let lift = |m| class_common::lift_one(program, m);
        let f = class_common::facts_with(program, &plan, &u, &lift);
        let hidden = |unit: &UnitAst, c| unit.class(c).unwrap().hidden.is_some();
        // Inner$0's annotation names its target; Inner$3's names another method.
        let mut unit = u.unit.clone();
        unit.class_mut(lambda0).unwrap().annotations = vec![lambda_method(
            program,
            INNER,
            "lambda$nonCapturing$0",
            "(I)I",
        )];
        unit.class_mut(lambda3).unwrap().annotations = vec![lambda_method(
            program,
            INNER,
            "lambda$nonCapturing$0",
            "(I)I",
        )];
        let v = verdicts(&mut unit, &f);
        assert!(hidden(&unit, lambda0), "folded");
        assert!(!hidden(&unit, lambda3), "left alone");
        assert!(has_verdict(
            &v,
            "lambdas",
            MemberKey::Class(lambda3),
            false,
            "LambdaMethod names another target"
        ));
        assert!(
            !hidden(&unit, lm),
            "the annotation class still annotates a printed class"
        );
        // With Inner$3's annotation naming its own target, both fold and the annotation
        // class is hidden with them.
        let mut unit = u.unit.clone();
        unit.class_mut(lambda0).unwrap().annotations = vec![lambda_method(
            program,
            INNER,
            "lambda$nonCapturing$0",
            "(I)I",
        )];
        unit.class_mut(lambda3).unwrap().annotations = vec![lambda_method(
            program,
            INNER,
            "lambda$arrayConstructorRef$0",
            "(Ljava/lang/Integer;)[I",
        )];
        unit.class_mut(lambda7).unwrap().annotations =
            vec![lambda_method(program, INNER, "priv", "()I")];
        unit.class_mut(lambda8).unwrap().annotations =
            vec![lambda_method(program, INNER, "lambda$lambda$0", "(II)I")];
        unit.class_mut(lambda9).unwrap().annotations =
            vec![lambda_method(program, INNER, "<init>", "()V")];
        let v = verdicts(&mut unit, &f);
        for c in [lambda0, lambda3, lambda7, lambda8, lambda9] {
            assert!(hidden(&unit, c), "{c:?} folded: {v:?}");
        }
        assert!(has_verdict(
            &v,
            "lambdas",
            MemberKey::Class(lm),
            true,
            "LambdaMethod annotation class hidden"
        ));
        assert_eq!(
            unit.class(lm)
                .unwrap()
                .hidden
                .as_ref()
                .map(|h| h.why.clone()),
            Some(HideKind::Lambda)
        );
    });
}

// ---------------------------------------------------------------------------------------
// Outer access

#[test]
fn outer_access_reads_a_removed_outer_field_as_outer_this() {
    with_units("java-inner", "outer", |program, built| {
        let u = unit_of(program, built, INNER);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        assert!(run_one("inner and local classes", &mut unit, &f));
        // A read the inner pass did not reach (added after it ran), and one through a local.
        let in_ty = ty(program, "Lfx/java/inner/Inner$In;");
        let this0 = field(
            program,
            "Lfx/java/inner/Inner$In;->this$0:Lfx/java/inner/Inner;",
        );
        let read = method(program, "Lfx/java/inner/Inner$In;->read()I");
        let inner_ty = JType::class(ty(program, INNER));
        method_mut(&mut unit, read)
            .body
            .stmts
            .insert(0, Stmt::Expr(this_field(in_ty, this0, inner_ty.clone())));
        let use_all = method(program, "Lfx/java/inner/Inner;->useAll()I");
        let m = method_mut(&mut unit, use_all);
        let in_local = m
            .body
            .locals
            .iter()
            .position(|d| d.ty.class_id() == Some(in_ty))
            .and_then(LocalId::from_index)
            .unwrap();
        let through_local = Expr::synth(
            ExprKind::Field {
                obj: Some(Box::new(local(in_local, JType::class(in_ty)))),
                field: this0,
            },
            inner_ty,
        );
        m.body.stmts.insert(0, Stmt::Expr(through_local));
        assert!(run_one("outer access", &mut unit, &f));
        let body = &unit.method(read).unwrap().1.body.stmts;
        assert!(
            matches!(body.first(), Some(Stmt::Expr(e)) if matches!(e.kind, ExprKind::OuterThis(_)))
        );
        let body = &unit.method(use_all).unwrap().1.body.stmts;
        assert!(
            matches!(body.first(), Some(Stmt::Expr(e)) if matches!(e.kind, ExprKind::Field { .. })),
            "left alone"
        );
    });
}

// ---------------------------------------------------------------------------------------
// Field initialisers

const STATICS: &str = "Lfx/java/statics/Statics;";

#[test]
fn field_initialisers_take_the_leading_stores_in_order() {
    with_units("java-statics", "field_init", |program, built| {
        let u = unit_of(program, built, STATICS);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        assert!(run_one("field initialisers", &mut unit, &f));
        let statics = unit
            .class(program.class_id(ty(program, STATICS)).unwrap())
            .unwrap();
        let first: Vec<&str> = statics
            .fields()
            .filter(|x| x.init.is_some() && x.access.is_static())
            .map(|x| {
                program
                    .symbols()
                    .get_string(program.symbols().get_field(x.id).unwrap().name)
                    .unwrap()
            })
            .collect();
        assert_eq!(
            first,
            [
                "AFTER_NULL",
                "AFTER_NULL_WIDE",
                "AFTER_NULL_STR",
                "TYPE",
                "ARRAY",
                "STRINGS",
                "OBJ",
                "NOW",
                "STATE",
                "counter",
                "copy"
            ]
        );
        // The instance prefix of both super-calling constructors.
        let name = field(
            program,
            "Lfx/java/statics/Statics;->name:Ljava/lang/String;",
        );
        let block = field(program, "Lfx/java/statics/Statics;->block:I");
        assert!(statics.field(name).unwrap().init.is_some());
        assert!(statics.field(block).unwrap().init.is_some());
        let ctor = method(program, "Lfx/java/statics/Statics;-><init>()V");
        assert!(matches!(
            unit.method(ctor).unwrap().1.body.stmts.get(1),
            Some(Stmt::Declare { .. })
        ));
    });
}

#[test]
fn field_initialisers_stop_at_a_second_store_and_a_constant_variable() {
    with_units("java-statics", "field_init_negative", |program, built| {
        let u = unit_of(program, built, STATICS);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        let clinit = method(program, "Lfx/java/statics/Statics;-><clinit>()V");
        let i = field(program, "Lfx/java/statics/Statics;->i:I");
        let zero = field(program, "Lfx/java/statics/Statics;->I_ZERO:I");
        // i = 1; i = 2; I_ZERO = 0;
        method_mut(&mut unit, clinit).body.stmts = vec![
            assign(static_field(i, JType::INT), int(1)),
            assign(static_field(i, JType::INT), int(2)),
            assign(static_field(zero, JType::INT), int(0)),
        ];
        assert!(run_one("field initialisers", &mut unit, &f));
        let c = unit
            .class(program.class_id(ty(program, STATICS)).unwrap())
            .unwrap();
        assert!(matches!(
            c.field(i).unwrap().init.as_ref().map(|e| &e.kind),
            Some(ExprKind::Lit(Literal::Int(1)))
        ));
        assert_eq!(
            unit.method(clinit).unwrap().1.body.stmts.len(),
            2,
            "the second store and the rest stay"
        );
        // A constant into a final int stops the run.
        let mut unit = u.unit.clone();
        method_mut(&mut unit, clinit).body.stmts =
            vec![assign(static_field(zero, JType::INT), int(0))];
        let v = verdicts(&mut unit, &f);
        assert!(has_verdict(
            &v,
            "field initialisers",
            MemberKey::Method(clinit),
            false,
            "would make a constant variable"
        ));
    });
}

#[test]
fn the_guard_charges_its_checks_to_the_pass_and_undoes_a_run_it_cannot_check() {
    with_units("java-inner", "guard_fuel", |program, built| {
        let u = unit_of(program, built, INNER);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let pass: &dyn Pass = dexrs_idioms::class::passes()
            .into_iter()
            .find(|p| p.name() == "inner and local classes")
            .unwrap();
        let nodes: u64 = u
            .unit
            .classes
            .iter()
            .flat_map(dexrs_ast::ClassAst::methods)
            .map(|m| dexrs_idioms::walk::node_count(&m.body.stmts) as u64)
            .sum();
        let full = 1u64 << 40;
        let mut unit = u.unit.clone();
        let mut fuel = Fuel::new(full);
        assert!(pass.run(&mut unit, &f, &mut fuel));
        let spent = full - fuel.remaining();
        // The pass's own walk, the guard's copy, the hashing of before and after, and the
        // checks of every changed member: more than four walks of the code (before, only the
        // pass's walk was charged).
        assert!(spent > 4 * nodes, "{spent} for {nodes} nodes");
        // One unit short, the checks cannot finish: the run is undone, never kept unchecked.
        let mut unit = u.unit.clone();
        let mut fuel = Fuel::new(spent - 1);
        pass.run(&mut unit, &f, &mut fuel);
        assert!(fuel.is_exhausted());
        assert_eq!(unit, u.unit);
    });
}

#[test]
fn enums_charge_their_walk_of_the_unit_and_each_enum_by_its_size() {
    with_units("java-enums", "enums_fuel", |program, built| {
        let u = unit_of(program, built, "Lfx/java/enums/Enums;");
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let pass: &dyn Pass = dexrs_idioms::class::passes()
            .into_iter()
            .find(|p| p.name() == "enums")
            .unwrap();
        let nodes: u64 = u
            .unit
            .classes
            .iter()
            .flat_map(dexrs_ast::ClassAst::methods)
            .map(|m| dexrs_idioms::walk::node_count(&m.body.stmts) as u64)
            .sum();
        let full = 1u64 << 40;
        let mut unit = u.unit.clone();
        let mut fuel = Fuel::new(full);
        assert!(pass.run(&mut unit, &f, &mut fuel));
        let spent = full - fuel.remaining();
        // One walk of the unit for every enum's support uses, then each enum's own
        // initialiser (before: a flat 64 per enum, however large the unit it walked).
        let enums = u
            .unit
            .classes
            .iter()
            .filter(|c| c.kind == JClassKind::Enum)
            .count() as u64;
        assert!(
            spent > nodes && spent > 64 * enums,
            "{spent}: {nodes} nodes, {enums} enums"
        );
    });
}

#[test]
fn the_guard_undoes_a_rewrite_that_makes_checked_code_fail() {
    with_units("java-statics", "guard", |program, built| {
        let u = unit_of(program, built, STATICS);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let clinit = method(program, "Lfx/java/statics/Statics;-><clinit>()V");
        let i = field(program, "Lfx/java/statics/Statics;->i:I");
        let string = JType::class(ty(program, "Ljava/lang/String;"));
        // `i = "text";`: the pattern folds it, but `int i = "text";` fails check_expr, where
        // the field had no initialiser to fail before.
        let mut unit = u.unit.clone();
        let text = Expr::lit(Literal::string("text"), string);
        method_mut(&mut unit, clinit).body.stmts = vec![assign(static_field(i, JType::INT), text)];
        let before = unit.clone();
        let v = verdicts(&mut unit, &f);
        assert!(has_verdict(
            &v,
            "field initialisers",
            MemberKey::Field(i),
            false,
            "initialiser fails the type check"
        ));
        assert!(
            !v.iter().any(|x| x.pass == "field initialisers"
                && x.fired
                && x.subject == MemberKey::Method(clinit)),
            "nothing of <clinit> folded: {v:?}"
        );
        let c = unit
            .class(program.class_id(ty(program, STATICS)).unwrap())
            .unwrap();
        assert!(c.field(i).unwrap().init.is_none());
        assert_eq!(
            unit.method(clinit).unwrap().1.body,
            before.method(clinit).unwrap().1.body,
            "<clinit> as it was"
        );
        // The same store of an int folds.
        let mut unit = u.unit.clone();
        method_mut(&mut unit, clinit).body.stmts =
            vec![assign(static_field(i, JType::INT), int(3))];
        assert!(run_one("field initialisers", &mut unit, &f));
        let c = unit
            .class(program.class_id(ty(program, STATICS)).unwrap())
            .unwrap();
        assert!(c.field(i).unwrap().init.is_some());
    });
}

#[test]
fn interface_initialisers_are_all_or_nothing() {
    with_units("java-statics", "field_init_interface", |program, built| {
        let u = unit_of(program, built, STATICS);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        let clinit = method(program, "Lfx/java/statics/Statics$Consts;-><clinit>()V");
        // A second statement that is no store keeps the whole static initialiser.
        let m = method_mut(&mut unit, clinit);
        m.body.stmts.push(Stmt::Return(None));
        let v = verdicts(&mut unit, &f);
        assert!(has_verdict(
            &v,
            "field initialisers",
            MemberKey::Method(clinit),
            false,
            "interface static initialiser not all initialisers"
        ));
        let shared = field(
            program,
            "Lfx/java/statics/Statics$Consts;->SHARED:Ljava/lang/Object;",
        );
        assert!(unit.field(shared).unwrap().1.init.is_none());
        // Without it, the store becomes the initialiser and <clinit> is hidden.
        let mut unit = u.unit.clone();
        verdicts(&mut unit, &f);
        assert!(unit.field(shared).unwrap().1.init.is_some());
        assert!(unit.method(clinit).unwrap().1.hidden.is_some());
    });
}

// ---------------------------------------------------------------------------------------
// Constructors

#[test]
fn constructors_mark_super_implicit_and_hide_default_constructors() {
    with_units("java-inner", "ctors", |program, built| {
        let u = unit_of(program, built, INNER);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        let nested = method(program, "Lfx/java/inner/Inner$Nested;-><init>()V");
        let deep = method(program, "Lfx/java/inner/Inner$Nested$Deep;-><init>()V");
        // Nested's constructor narrowed to package access: not the default one any more.
        method_mut(&mut unit, nested).access = AccessFlags::NONE.with(AccessFlags::CONSTRUCTOR);
        assert!(run_one("constructors", &mut unit, &f));
        let m = unit.method(nested).unwrap().1;
        assert!(matches!(
            m.body.stmts.first(),
            Some(Stmt::CtorCall { implicit: true, .. })
        ));
        assert!(m.hidden.is_none(), "access differs");
        // Deep's constructor initialises a field: not a default constructor either, until
        // the field initialisers pass moves the store.
        assert!(unit.method(deep).unwrap().1.hidden.is_none());
        let v = verdicts(&mut unit, &f);
        assert!(has_verdict(
            &v,
            "constructors",
            MemberKey::Method(nested),
            false,
            "access differs from the default constructor's"
        ));
        assert_eq!(
            unit.method(deep)
                .unwrap()
                .1
                .hidden
                .as_ref()
                .map(|h| h.why.clone()),
            Some(HideKind::DefaultConstructor)
        );
    });
}

// ---------------------------------------------------------------------------------------
// Records

const RECORDS35: &str = "Lfx/java/records35/Records35;";

#[test]
fn records_become_records_with_their_components() {
    with_units("java-records35", "records", |program, built| {
        let u = unit_of(program, built, RECORDS35);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        verdicts(&mut unit, &f);
        let range = unit
            .class(
                program
                    .class_id(ty(program, "Lfx/java/records35/Records35$Range;"))
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(range.kind, JClassKind::Record);
        let names: Vec<&str> = range
            .record_components
            .iter()
            .map(|k| {
                program
                    .symbols()
                    .get_string(program.symbols().get_field(k.field).unwrap().name)
                    .unwrap()
            })
            .collect();
        assert_eq!(names, ["start", "end"], "toString's order, not the fields'");
        for m in [
            "equals(Ljava/lang/Object;)Z",
            "hashCode()I",
            "toString()Ljava/lang/String;",
            "start()I",
        ] {
            let id = method(
                program,
                &format!("Lfx/java/records35/Records35$Range;->{m}"),
            );
            assert_eq!(
                unit.method(id)
                    .unwrap()
                    .1
                    .hidden
                    .as_ref()
                    .map(|h| h.why.clone()),
                Some(HideKind::RecordSupport),
                "{m}"
            );
        }
        // The compact constructor validates: it stays, with its call implicit.
        let ctor = method(program, "Lfx/java/records35/Records35$Range;-><init>(II)V");
        let m = unit.method(ctor).unwrap().1;
        assert!(m.hidden.is_none());
        assert!(matches!(
            m.body.stmts.first(),
            Some(Stmt::CtorCall { implicit: true, .. })
        ));
    });
}

#[test]
fn records_with_a_non_private_field_are_left_alone() {
    with_units("java-records35", "records_negative", |program, built| {
        let u = unit_of(program, built, RECORDS35);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut unit = u.unit.clone();
        let start = field(program, "Lfx/java/records35/Records35$Range;->start:I");
        let fa = unit.field_mut(start).unwrap();
        fa.access = AccessFlags::FINAL;
        let v = verdicts(&mut unit, &f);
        assert!(has_verdict(
            &v,
            "records",
            class_key(program, "Lfx/java/records35/Records35$Range;"),
            false,
            "an instance field is not private and final"
        ));
        let range = unit
            .class(
                program
                    .class_id(ty(program, "Lfx/java/records35/Records35$Range;"))
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(range.kind, JClassKind::Class);
    });
}

// ---------------------------------------------------------------------------------------
// Determinism and budget

#[test]
fn the_passes_are_deterministic_and_stop_on_an_empty_budget() {
    with_units("java-inner", "determinism", |program, built| {
        let u = unit_of(program, built, INNER);
        let lift = |m| class_common::lift_one(program, m);
        let f = facts(program, built, u, &lift);
        let mut a = u.unit.clone();
        let mut b = u.unit.clone();
        let va = verdicts(&mut a, &f);
        let vb = verdicts(&mut b, &f);
        assert_eq!(a, b);
        assert_eq!(va, vb);
        // No fuel: the passes that charge stop before changing anything they charge for.
        let mut c = u.unit.clone();
        let mut fuel = Fuel::new(0);
        let _ = run_class_passes(&mut c, &f, &mut fuel);
        let inner_class = program
            .class_id(ty(program, "Lfx/java/inner/Inner$In;"))
            .unwrap();
        let this0 = field(
            program,
            "Lfx/java/inner/Inner$In;->this$0:Lfx/java/inner/Inner;",
        );
        assert!(
            c.field(this0).unwrap().1.hidden.is_none(),
            "{inner_class:?} untouched"
        );
        let _ = InvokeKind::Static;
        let _ = InvokeTarget::Method(MethodId(0));
    });
}
