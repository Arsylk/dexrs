//! Reference queries: which classes refer to a class or member (the program's index plus the
//! references declarations make), whether every reference lies in the pass's unit, what the
//! printed parts of a unit name, and hiding derived from it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "tests assert on inputs they built themselves"
)]

mod common;

use common::{World, no_lift, with_program};
use dexrs_ast::{
    ClassAst, Expr, ExprKind, HiddenReason, HideKind, JAnnotation, JAnnotationElement,
    JElementValue, JParam, JType, MemberAst, MemberKey, MethodAst, MethodKind, Stmt, UnitAst,
};
use dexrs_idioms::{
    DeclRefs, Plan, PlanParts, RefKey, UnitFacts, UnitParts, hide, printed_classes, printed_refs,
    printed_refs_without, referring_classes,
};
use dexrs_ir::{InvokeKind, InvokeTarget};
use dexrs_model::{AccessFlags, ClassId, FieldId, MethodId, Program, Symbols, TypeId};
use dexrs_types::UnitSignatures;

const G: &str = "Lfx/java/generics/Generics;";
const BOX: &str = "Lfx/java/generics/Generics$Box;";
const REF: &str = "Lfx/java/generics/Generics$Box$Ref;";
const LAMBDA: &str = "Lfx/java/generics/Generics$0;";
const LEAF: &str = "Lfx/java/generics/Generics$Leaf;";

fn class_id(p: &Program<'_>, desc: &str) -> ClassId {
    let ty = p.symbols().lookup_type(desc).unwrap();
    p.class_id(ty).unwrap()
}

#[test]
fn referring_classes_come_from_code_and_declarations() {
    let _ = with_program("java-generics", "referring classes", |p| {
        let w = World::new(p);
        let getter = w.method(&format!(
            "{BOX}->-$$Nest$fgetvalue({BOX})Ljava/lang/Object;"
        ));
        let empty = DeclRefs::new();
        assert_eq!(
            referring_classes(p, &empty, RefKey::Method(getter)),
            [class_id(p, REF)],
            "the accessor is called from Box.Ref only"
        );
        let lambda = w.ty(LAMBDA);
        assert_eq!(
            referring_classes(p, &empty, RefKey::Class(lambda)),
            [class_id(p, G)],
            "the lambda class is created in Generics only"
        );
        let mut refs = referring_classes(p, &empty, RefKey::Class(w.ty(REF)));
        refs.sort_unstable();
        let mut expect = vec![class_id(p, G), class_id(p, REF)];
        expect.sort_unstable();
        assert_eq!(
            refs, expect,
            "created in Generics, its own field read in itself"
        );
        // Declarations add their classes.
        let mut decl = DeclRefs::new();
        decl.add(RefKey::Class(lambda), class_id(p, LEAF));
        decl.finish();
        let mut with_decl = referring_classes(p, &decl, RefKey::Class(lambda));
        with_decl.sort_unstable();
        let mut expect = vec![class_id(p, G), class_id(p, LEAF)];
        expect.sort_unstable();
        assert_eq!(with_decl, expect);
    });
}

#[test]
fn every_reference_in_the_unit() {
    let _ = with_program("java-generics", "refs in unit", |p| {
        let w = World::new(p);
        let getter = w.method(&format!(
            "{BOX}->-$$Nest$fgetvalue({BOX})Ljava/lang/Object;"
        ));
        let all: Vec<ClassId> = p.classes().map(|c| c.id).collect();
        let g = class_id(p, G);
        let r = class_id(p, REF);
        let plan_of = |units: Vec<UnitParts>| {
            Plan::new(
                p,
                PlanParts {
                    units,
                    ..PlanParts::default()
                },
            )
            .unwrap()
        };
        let sigs = UnitSignatures::new();
        // Everything in the unit of Generics.
        let one = plan_of(vec![UnitParts {
            top: g,
            classes: all.clone(),
        }]);
        let facts = |plan: &Plan| {
            let unit = plan.unit_of(g).unwrap();
            let f = UnitFacts {
                program: p,
                plan,
                sigs: &sigs,
                methods: &[],
                lift_other: &no_lift,
                unit,
            };
            (
                f.all_refs_in_unit(RefKey::Method(getter)),
                f.all_refs_in_unit(RefKey::Class(w.ty(LAMBDA))),
                f.in_unit(r),
                f.type_in_unit(w.ty(REF)),
            )
        };
        assert_eq!(facts(&one), (true, true, true, true));
        // Box.Ref alone in a unit of its own: the accessor's caller is elsewhere.
        let rest: Vec<ClassId> = all.iter().copied().filter(|c| *c != r).collect();
        let two = plan_of(vec![
            UnitParts {
                top: g,
                classes: rest,
            },
            UnitParts {
                top: r,
                classes: vec![],
            },
        ]);
        assert_eq!(facts(&two), (false, true, false, false));
    });
}

const M1: MethodId = MethodId(1);
const M2: MethodId = MethodId(2);
const M3: MethodId = MethodId(3);
const M4: MethodId = MethodId(4);
const F1: FieldId = FieldId(1);

fn method(id: MethodId, stmts: Vec<Stmt>) -> MemberAst {
    let mut m = MethodAst::new(id, MethodKind::Static, AccessFlags::STATIC, JType::VOID);
    m.body.stmts = stmts;
    MemberAst::Method(m)
}

fn call(m: MethodId) -> Stmt {
    Stmt::Expr(Expr::synth(
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            type_args: vec![],
            args: vec![],
        },
        JType::VOID,
    ))
}

/// Class 0 (top): m1 calls m2 and creates anonymous class 1; m3 (hidden) calls m4 and
/// declares local class 3; member class 2 is hidden; field f1 is read by m2.
fn unit() -> UnitAst {
    let mut top = ClassAst::new(ClassId(0), TypeId(10), AccessFlags::PUBLIC);
    let anon = ClassAst::new(ClassId(1), TypeId(11), AccessFlags::NONE);
    let mut member = ClassAst::new(ClassId(2), TypeId(12), AccessFlags::STATIC);
    member.hidden = Some(HiddenReason::new(HideKind::Lambda));
    let local = ClassAst::new(ClassId(3), TypeId(13), AccessFlags::NONE);
    let new_anon = Expr::synth(
        ExprKind::New {
            outer: None,
            ty: JType::class(TypeId(20)),
            ctor: None,
            args: vec![],
            body: Some(ClassId(1)),
        },
        JType::class(TypeId(20)),
    );
    let read = Expr::synth(
        ExprKind::Field {
            obj: None,
            field: F1,
        },
        JType::INT,
    );
    top.members = vec![
        method(M1, vec![call(M2), Stmt::Expr(new_anon)]),
        method(M2, vec![Stmt::Expr(read)]),
        method(M3, vec![call(M4), Stmt::LocalClass(ClassId(3))]),
        method(M4, vec![]),
        MemberAst::Class(ClassId(2)),
    ];
    if let Some(MemberAst::Method(m3)) = top.members.get_mut(2) {
        m3.hidden = Some(HiddenReason::absorbed(
            HideKind::Accessor,
            MemberKey::Method(M1),
        ));
    }
    UnitAst {
        top: top.id,
        classes: vec![top, anon, member, local],
    }
}

/// Runs `f` with the symbols of an empty program, which name none of the toy ids.
fn with_no_symbols<R>(f: impl FnOnce(&Symbols) -> R) -> R {
    let mut program = Program::new();
    program.finish().unwrap();
    f(program.symbols())
}

#[test]
fn printed_references_skip_hidden_members() {
    let u = unit();
    assert_eq!(printed_classes(&u), [ClassId(0), ClassId(1)]);
    let refs = with_no_symbols(|s| printed_refs(&u, s));
    assert!(!refs.truncated);
    assert!(refs.methods.contains(&M2));
    assert!(!refs.methods.contains(&M4), "only the hidden m3 calls m4");
    assert!(refs.fields.contains(&F1));
    assert!(refs.placed.contains(&ClassId(1)));
    assert!(
        !refs.placed.contains(&ClassId(3)),
        "declared in a hidden method"
    );
    assert!(refs.types.contains(&TypeId(20)));
    assert!(refs.refers_to(&u, MemberKey::Class(ClassId(1))));
    assert!(!refs.refers_to(&u, MemberKey::Class(ClassId(3))));
    assert!(refs.refers_to(&u, MemberKey::Field(F1)));
}

#[test]
fn hiding_is_derived_from_the_printed_references() {
    with_no_symbols(hiding_is_derived);
}

fn hiding_is_derived(symbols: &Symbols) {
    let mut u = unit();
    assert!(hide::hide_if_unreferenced(
        &mut u,
        symbols,
        MemberKey::Method(M4),
        HiddenReason::new(HideKind::Accessor)
    ));
    assert!(!hide::hide_if_unreferenced(
        &mut u,
        symbols,
        MemberKey::Method(M2),
        HiddenReason::new(HideKind::Accessor)
    ));
    assert!(!hide::hide_if_unreferenced(
        &mut u,
        symbols,
        MemberKey::Field(F1),
        HiddenReason::new(HideKind::Pass("toy"))
    ));
    assert_eq!(
        hide::hidden_reason(&u, MemberKey::Method(M4)).map(|h| h.why.clone()),
        Some(HideKind::Accessor)
    );
    // A second hide keeps the first reason.
    assert!(!hide::hide(
        &mut u,
        MemberKey::Method(M4),
        HiddenReason::new(HideKind::Lambda)
    ));
    assert!(hide::hide(
        &mut u,
        MemberKey::Method(M1),
        HiddenReason::new(HideKind::Lambda)
    ));
    // With m1 hidden, nothing printed calls m2 any more.
    assert!(hide::hide_if_unreferenced(
        &mut u,
        symbols,
        MemberKey::Method(M2),
        HiddenReason::new(HideKind::Accessor)
    ));
    let hidden: Vec<MemberKey> = hide::hidden_members(&u)
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    assert_eq!(
        hidden,
        [
            MemberKey::Class(ClassId(2)),
            MemberKey::Method(M1),
            MemberKey::Method(M2),
            MemberKey::Method(M3),
            MemberKey::Method(M4)
        ]
    );
    assert!(hide::unhide(&mut u, MemberKey::Method(M2)));
    assert!(!hide::unhide(&mut u, MemberKey::Method(M2)));
    assert!(!hide::hide(
        &mut u,
        MemberKey::Method(MethodId(99)),
        HiddenReason::new(HideKind::Lambda)
    ));
}

/// A statement calling static method `m` with `args`.
fn call_with(m: MethodId, args: Vec<Expr>, ty: JType) -> Stmt {
    Stmt::Expr(Expr::synth(
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            type_args: vec![],
            args,
        },
        ty,
    ))
}

/// A statement reading field `f` without a receiver (`Cls.f`).
fn read_static(f: FieldId) -> Stmt {
    Stmt::Expr(Expr::synth(
        ExprKind::Field {
            obj: None,
            field: f,
        },
        JType::INT,
    ))
}

fn null() -> Expr {
    Expr::lit(dexrs_ast::Literal::Null, JType::Null)
}

#[test]
fn static_member_qualifiers_keep_their_class() {
    let _ = with_program("java-generics", "static qualifiers", |p| {
        let w = World::new(p);
        let symbols = p.symbols();
        let size = w.method(&format!("{G}->size(Ljava/util/List;)I"));
        let get = w.method(&format!("{BOX}->get()Ljava/lang/Object;"));
        let weight = w.field(&format!("{LEAF}->weight:I"));
        // Box (the top class) prints `Generics.size(null)` and `Leaf.weight`; Generics and
        // Leaf are member classes of the unit that no type in the code names.
        let mut top = ClassAst::new(ClassId(0), w.ty(BOX), AccessFlags::PUBLIC);
        let g = ClassAst::new(ClassId(1), w.ty(G), AccessFlags::STATIC);
        let leaf = ClassAst::new(ClassId(2), w.ty(LEAF), AccessFlags::STATIC);
        top.members = vec![
            method(
                get,
                vec![
                    call_with(size, vec![null()], JType::INT),
                    read_static(weight),
                ],
            ),
            MemberAst::Class(ClassId(1)),
            MemberAst::Class(ClassId(2)),
        ];
        let mut u = UnitAst {
            top: ClassId(0),
            classes: vec![top, g, leaf],
        };
        let refs = printed_refs(&u, symbols);
        assert!(refs.methods.contains(&size) && refs.fields.contains(&weight));
        assert!(
            refs.types.contains(&w.ty(G)),
            "Generics.size(..) names Generics"
        );
        assert!(refs.types.contains(&w.ty(LEAF)), "Leaf.weight names Leaf");
        assert!(refs.refers_to(&u, MemberKey::Class(ClassId(1))));
        assert!(refs.refers_to(&u, MemberKey::Class(ClassId(2))));
        let toy = || HiddenReason::new(HideKind::Pass("toy"));
        assert!(!hide::hide_if_unreferenced(
            &mut u,
            symbols,
            MemberKey::Class(ClassId(1)),
            toy()
        ));
        assert!(!hide::hide_if_unreferenced(
            &mut u,
            symbols,
            MemberKey::Class(ClassId(2)),
            toy()
        ));
        // With the method hidden nothing printed names them any more.
        assert!(hide::hide(
            &mut u,
            MemberKey::Method(get),
            HiddenReason::new(HideKind::Accessor)
        ));
        assert!(hide::hide_if_unreferenced(
            &mut u,
            symbols,
            MemberKey::Class(ClassId(1)),
            toy()
        ));
    });
}

#[test]
fn a_class_own_code_does_not_keep_it_printed() {
    let _ = with_program("java-generics", "own code", |p| {
        let w = World::new(p);
        let symbols = p.symbols();
        let weight = w.field(&format!("{LEAF}->weight:I"));
        let size = w.method(&format!("{G}->size(Ljava/util/List;)I"));
        let leaf_init = w.method(&format!("{LEAF}-><init>()V"));
        // Generics (top) declares member class Leaf; only Leaf's own code reads Leaf.weight,
        // creates a Leaf and places the anonymous class 3.
        let mut top = ClassAst::new(ClassId(0), w.ty(G), AccessFlags::PUBLIC);
        let mut leaf = ClassAst::new(ClassId(2), w.ty(LEAF), AccessFlags::STATIC);
        let anon = ClassAst::new(ClassId(3), TypeId(4_000_000), AccessFlags::NONE);
        let new_leaf = Expr::synth(
            ExprKind::New {
                outer: None,
                ty: w.class(LEAF),
                ctor: Some(leaf_init),
                args: vec![],
                body: None,
            },
            w.class(LEAF),
        );
        let new_anon = Expr::synth(
            ExprKind::New {
                outer: None,
                ty: w.object(),
                ctor: None,
                args: vec![],
                body: Some(ClassId(3)),
            },
            w.object(),
        );
        leaf.members = vec![method(
            size,
            vec![
                read_static(weight),
                Stmt::Expr(new_leaf),
                Stmt::Expr(new_anon),
            ],
        )];
        top.members = vec![MemberAst::Class(ClassId(2))];
        let mut u = UnitAst {
            top: ClassId(0),
            classes: vec![top, leaf, anon],
        };
        let all = printed_refs(&u, symbols);
        assert!(
            all.refers_to(&u, MemberKey::Class(ClassId(2))),
            "its own code"
        );
        assert!(all.placed.contains(&ClassId(3)));
        let without = printed_refs_without(&u, symbols, MemberKey::Class(ClassId(2)));
        assert!(!without.refers_to(&u, MemberKey::Class(ClassId(2))));
        assert!(
            !without.placed.contains(&ClassId(3)),
            "a class placed in Leaf's code is not printed without Leaf"
        );
        assert!(hide::hide_if_unreferenced(
            &mut u,
            symbols,
            MemberKey::Class(ClassId(2)),
            HiddenReason::new(HideKind::Pass("toy"))
        ));
        assert_eq!(printed_classes(&u), [ClassId(0)]);
    });
}

#[test]
fn annotation_values_are_references() {
    let _ = with_program("java-generics", "annotations", |p| {
        let w = World::new(p);
        let symbols = p.symbols();
        let weight = w.field(&format!("{LEAF}->weight:I"));
        let size = w.method(&format!("{G}->size(Ljava/util/List;)I"));
        let ann = |ty: TypeId, elements| JAnnotation { ty, elements };
        let el = |name: &str, value| JAnnotationElement {
            name: name.into(),
            method: None,
            value,
        };
        // @A(e = Leaf.weight, c = Box.class, n = @B({Ref.class})) on the method, @C on its
        // parameter.
        let (ann_a, ann_b, ann_c) = (TypeId(4_000_001), TypeId(4_000_002), TypeId(4_000_003));
        let mut decl = MethodAst::new(size, MethodKind::Static, AccessFlags::STATIC, JType::INT);
        decl.annotations = vec![ann(
            ann_a,
            vec![
                el("e", JElementValue::Enum(weight)),
                el("c", JElementValue::Class(w.class(BOX))),
                el(
                    "n",
                    JElementValue::Annotation(Box::new(ann(
                        ann_b,
                        vec![el(
                            "value",
                            JElementValue::Array(vec![JElementValue::Class(w.class(REF))]),
                        )],
                    ))),
                ),
            ],
        )];
        decl.body.locals = vec![dexrs_ast::LocalDecl::var(w.class("Ljava/util/List;"))];
        decl.params = vec![JParam {
            local: dexrs_ast::LocalId(0),
            annotations: vec![ann(ann_c, vec![])],
        }];
        let mut top = ClassAst::new(ClassId(0), w.ty(G), AccessFlags::PUBLIC);
        top.members = vec![MemberAst::Method(decl)];
        let u = UnitAst {
            top: ClassId(0),
            classes: vec![top],
        };
        let refs = printed_refs(&u, symbols);
        assert!(refs.fields.contains(&weight), "an enum-constant value");
        for t in [ann_a, ann_b, ann_c, w.ty(LEAF), w.ty(BOX), w.ty(REF)] {
            assert!(refs.types.contains(&t), "{t:?}");
        }
    });
}
