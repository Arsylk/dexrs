//! AST-level tests for `check_kotlin`, `kotlin_type`, `kotlin_member_name`,
//! `cast_prints_non_null` and Kotlin `legalise` (`docs/KOTLIN.md` §3.3, §4.13, §5.3, §5.6),
//! over `tests/data/check/j.dex` (compiled from `J.java`).
//!
//! Covers every typing rule with positive and negative cases, smart-cast stability, Kotlin
//! expression nodes (`?.`, `?:`, `!!`, `if`/`when`/`try` expressions, `run`, `as?`, `in`,
//! `..`, `KCall`, `KLambda`, `PropertyRead`, `ObjectRef`, `StringTemplate`), §5.6 binding
//! rules (`verify-exact.md` B1), fuel exhaustion, and every legalise transformation verified
//! by re-running `check_kotlin` afterwards.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::too_many_lines,
    reason = "integration tests assert directly on constructed ASTs"
)]

use std::path::PathBuf;

use dexrs_ast::{
    Body, ClassAst, ElvisDefault, Expr, ExprKind, JBinOp, JType, JUnOp, KBlock, KLocal, KNull,
    KType, LambdaBody, LambdaOrigin, Literal, LocalDecl, LocalId, MemberAst, MethodAst, MethodKind,
    PropRef, RangeKind, Stmt, TemplatePart, UnitAst, WhenArm, WhenCond, WhenExpr, WhenOrigin,
    WhenSubject,
};
use dexrs_container::Artifact;
use dexrs_idioms::{Plan, PlanParts, Scope, UnitFacts, UnitId, run_legalise_with};
use dexrs_ir::{Fuel, InvokeTarget, MethodIr};
use dexrs_kotlin::{
    KotlinTypeErrorKind, cast_prints_non_null, check_kotlin, check_kotlin_expr,
    check_kotlin_with_fuel, kotlin_member_name, kotlin_type, kotlin_type_with_fuel, legalise,
};
use dexrs_model::{
    AccessFlags, ClassId, FieldId, InvokeKind, MethodId, Prim, Program, Role, TypeId,
};
use dexrs_types::{KotlinDecl, KotlinSlot, Nullability, UnitSignatures};

const J_CLS: &str = "Ltest/J;";

fn no_lift(_: MethodId) -> Option<MethodIr> {
    None
}

fn j_dex_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/check/j.dex")
}

fn with_j_program<R>(f: impl FnOnce(&Program<'_>) -> R) -> R {
    let artifact = Artifact::open(j_dex_path()).expect("open j.dex");
    let entries = artifact.dex_entries().expect("dex entries");
    let mut program = Program::new();
    for e in &entries {
        let dex = e.open().expect("open entry");
        program
            .add_dex(&e.to_string(), dex, Role::Primary)
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    f(&program)
}

struct World<'p> {
    program: &'p Program<'p>,
    plan: Plan,
    sigs: UnitSignatures,
}

impl<'p> World<'p> {
    fn new(program: &'p Program<'p>) -> Self {
        Self::with_kotlin_sigs(program, &|_| None, &|_| None)
    }

    fn with_kotlin_sigs(
        program: &'p Program<'p>,
        km: &dyn Fn(MethodId) -> Option<KotlinDecl>,
        kf: &dyn Fn(FieldId) -> Option<KotlinSlot>,
    ) -> Self {
        let mut b = UnitSignatures::builder(program);
        for c in program.classes() {
            b.add_class(c.ty);
        }
        let s = program.symbols();
        for m in s.method_ids() {
            b.add_method(m);
        }
        for f in s.field_ids() {
            b.add_field(f);
        }
        b.kotlin_methods(km);
        b.kotlin_fields(kf);
        let sigs = b.finish();
        let plan = Plan::new(program, PlanParts::default()).expect("plan");
        Self {
            program,
            plan,
            sigs,
        }
    }

    fn facts(&self) -> UnitFacts<'_> {
        UnitFacts {
            program: self.program,
            plan: &self.plan,
            sigs: &self.sigs,
            methods: &[],
            lift_other: &no_lift,
            unit: UnitId(0),
        }
    }

    fn ty(&self, desc: &str) -> TypeId {
        self.program
            .symbols()
            .lookup_type(desc)
            .unwrap_or_else(|| panic!("missing type {desc}"))
    }

    fn class(&self, desc: &str) -> JType {
        JType::class(self.ty(desc))
    }

    fn method(&self, desc: &str) -> MethodId {
        self.program
            .symbols()
            .lookup_method_desc(desc)
            .unwrap_or_else(|| panic!("missing method {desc}"))
    }

    fn field(&self, class_desc: &str, name: &str) -> FieldId {
        let s = self.program.symbols();
        let c = self.ty(class_desc);
        let n = s
            .lookup_string(name)
            .unwrap_or_else(|| panic!("missing string {name}"));
        let def = self.program.class(c).expect("class def");
        def.fields
            .iter()
            .find(|f| s.get_field(f.id).is_some_and(|fs| fs.name == n))
            .unwrap_or_else(|| panic!("missing field {class_desc}->{name}"))
            .id
    }
}

fn lit_int(v: i32) -> Expr {
    Expr::synth(ExprKind::Lit(Literal::Int(v)), JType::INT)
}

fn lit_long(v: i64) -> Expr {
    Expr::synth(ExprKind::Lit(Literal::Long(v)), JType::LONG)
}

fn lit_double(v: f64) -> Expr {
    Expr::synth(ExprKind::Lit(Literal::Double(v.to_bits())), JType::DOUBLE)
}

fn lit_bool(v: bool) -> Expr {
    Expr::synth(ExprKind::Lit(Literal::Bool(v)), JType::BOOLEAN)
}

fn lit_char(c: u16) -> Expr {
    Expr::synth(ExprKind::Lit(Literal::Char(c)), JType::CHAR)
}

fn lit_null() -> Expr {
    Expr::synth(ExprKind::Lit(Literal::Null), JType::Null)
}

fn lit_str(w: &World<'_>, s: &str) -> Expr {
    Expr::synth(
        ExprKind::Lit(Literal::Str(s.into())),
        w.class("Ljava/lang/String;"),
    )
}

fn local_e(id: u32, ty: JType) -> Expr {
    Expr::local(LocalId(id), ty)
}

fn bin(op: JBinOp, l: Expr, r: Expr, ty: JType) -> Expr {
    Expr::synth(
        ExprKind::Binary {
            op,
            l: Box::new(l),
            r: Box::new(r),
        },
        ty,
    )
}

fn un(op: JUnOp, e: Expr, ty: JType) -> Expr {
    Expr::synth(ExprKind::Unary { op, e: Box::new(e) }, ty)
}

fn cast_e(e: Expr, ty: JType) -> Expr {
    Expr::synth(
        ExprKind::Cast {
            ty: ty.clone(),
            e: Box::new(e),
        },
        ty,
    )
}

fn assign_e(target: Expr, op: Option<JBinOp>, value: Expr) -> Expr {
    let ty = target.ty.clone();
    Expr::synth(
        ExprKind::Assign {
            target: Box::new(target),
            op,
            value: Box::new(value),
        },
        ty,
    )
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

fn virt_call(recv: Expr, m: MethodId, args: Vec<Expr>, ty: JType) -> Expr {
    Expr::synth(
        ExprKind::Call {
            recv: Some(Box::new(recv)),
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Virtual,
            type_args: Vec::new(),
            args,
        },
        ty,
    )
}

fn klocal(ty: JType, null: KNull, explicit_type: bool) -> LocalDecl {
    let kty = match null {
        KNull::NotNull => KType::not_null(ty.clone()),
        KNull::Nullable => KType::nullable(ty.clone()),
        KNull::Platform => {
            if explicit_type {
                KType::nullable(ty.clone())
            } else {
                KType::platform(ty.clone())
            }
        }
    };
    let mut d = LocalDecl::var(ty);
    d.kotlin = Some(KLocal {
        ty: kty,
        null,
        explicit_type,
    });
    d
}

fn make_unit_with_body(w: &World<'_>, ret: JType, body: Body) -> UnitAst {
    let cls_ty = w.ty(J_CLS);
    let cls_id = w.program.class_id(cls_ty).unwrap_or(ClassId(0));
    let m_id = w.method("Ltest/J;->getX()I");
    let mut m = MethodAst::new(m_id, MethodKind::Static, AccessFlags::PUBLIC, ret);
    m.body = body;
    let mut cls = ClassAst::new(cls_id, cls_ty, AccessFlags::PUBLIC);
    cls.members.push(MemberAst::Method(m));
    UnitAst {
        top: cls_id,
        classes: vec![cls],
        kotlin: None,
    }
}

fn legalise_body_in_unit(w: &World<'_>, ret: JType, body: Body) -> Body {
    let facts = w.facts();
    let mut unit = make_unit_with_body(w, ret, body);
    let mut fuel = Fuel::unlimited();
    let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);
    match unit
        .classes
        .into_iter()
        .next()
        .unwrap()
        .members
        .into_iter()
        .next()
        .unwrap()
    {
        MemberAst::Method(m) => m.body,
        _ => panic!("expected method"),
    }
}

// ============================================================================================
// 1. Primitive widening & literal adaptation
// ============================================================================================

#[test]
fn primitive_widening_rejected_and_legalised() {
    with_j_program(|p| {
        let w = World::new(p);
        let facts = w.facts();
        let j_ty = w.ty(J_CLS);
        let scope_long = Scope::new(&facts, j_ty).with_return(&JType::LONG);

        // Positive: integer literal adapts to Long.
        let ok_lit = Body {
            locals: vec![],
            stmts: vec![Stmt::Return(Some(lit_int(5)))],
        };
        assert_eq!(check_kotlin(&ok_lit, &scope_long), Ok(()));

        // Negative: Int variable does not widen implicitly to Long.
        let bad_widen = Body {
            locals: vec![klocal(JType::INT, KNull::NotNull, false)],
            stmts: vec![Stmt::Return(Some(local_e(0, JType::INT)))],
        };
        let err = check_kotlin(&bad_widen, &scope_long).unwrap_err();
        assert_eq!(err.kind, KotlinTypeErrorKind::Return);
        assert_eq!(err.fallback_reason(), "types");

        // Legalise inserts `.toLong()` (`Cast { ty: Long }`), then check_kotlin accepts!
        let fixed = legalise_body_in_unit(&w, JType::LONG, bad_widen);
        assert_eq!(check_kotlin(&fixed, &scope_long), Ok(()));

        // Negative: Int literal 200 does not fit Byte.
        let scope_byte = Scope::new(&facts, j_ty).with_return(&JType::BYTE);
        let bad_byte = Body {
            locals: vec![],
            stmts: vec![Stmt::Return(Some(lit_int(200)))],
        };
        assert_eq!(
            check_kotlin(&bad_byte, &scope_byte).unwrap_err().kind,
            KotlinTypeErrorKind::Return
        );
        // Positive: Int literal 42 fits Byte.
        let ok_byte = Body {
            locals: vec![],
            stmts: vec![Stmt::Return(Some(lit_int(42)))],
        };
        assert_eq!(check_kotlin(&ok_byte, &scope_byte), Ok(()));

        // Negative: Int argument to takeLong(long) fails; legalise fixes it.
        let take_long = w.method("Ltest/J;->takeLong(J)V");
        let scope_void = Scope::new(&facts, j_ty).with_return(&JType::VOID);
        let bad_arg = Body {
            locals: vec![klocal(JType::INT, KNull::NotNull, false)],
            stmts: vec![Stmt::Expr(static_call(
                take_long,
                vec![local_e(0, JType::INT)],
                JType::VOID,
            ))],
        };
        assert_eq!(
            check_kotlin(&bad_arg, &scope_void).unwrap_err().kind,
            KotlinTypeErrorKind::Argument { index: 0 }
        );
        let fixed_arg = legalise_body_in_unit(&w, JType::VOID, bad_arg);
        assert_eq!(check_kotlin(&fixed_arg, &scope_void), Ok(()));
    });
}

// ============================================================================================
// 2. Char is not a number
// ============================================================================================

#[test]
fn char_rules_positive_negative_and_legalised() {
    with_j_program(|p| {
        let w = World::new(p);
        let facts = w.facts();
        let j_ty = w.ty(J_CLS);
        let scope_char = Scope::new(&facts, j_ty).with_return(&JType::CHAR);
        let scope_int = Scope::new(&facts, j_ty).with_return(&JType::INT);
        let scope_bool = Scope::new(&facts, j_ty).with_return(&JType::BOOLEAN);

        let locals = vec![
            klocal(JType::CHAR, KNull::NotNull, false),
            klocal(JType::INT, KNull::NotNull, false),
        ];

        // Positive: Char + Int -> Char.
        let ok_add = Body {
            locals: locals.clone(),
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Add,
                local_e(0, JType::CHAR),
                lit_int(1),
                JType::CHAR,
            )))],
        };
        assert_eq!(check_kotlin(&ok_add, &scope_char), Ok(()));

        // Positive: Char - Char -> Int.
        let ok_sub = Body {
            locals: locals.clone(),
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Sub,
                local_e(0, JType::CHAR),
                lit_char(b'a' as u16),
                JType::INT,
            )))],
        };
        assert_eq!(check_kotlin(&ok_sub, &scope_int), Ok(()));

        // Negative: Char + Char fails (`Operand`).
        let bad_cc = Body {
            locals: locals.clone(),
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Add,
                local_e(0, JType::CHAR),
                local_e(0, JType::CHAR),
                JType::INT,
            )))],
        };
        assert_eq!(
            check_kotlin(&bad_cc, &scope_int).unwrap_err().kind,
            KotlinTypeErrorKind::Operand
        );
        let fixed_cc = legalise_body_in_unit(&w, JType::INT, bad_cc);
        assert_eq!(check_kotlin(&fixed_cc, &scope_int), Ok(()));

        // Negative: -c (unary minus on Char) fails; legalise inserts `.code`.
        let bad_neg = Body {
            locals: locals.clone(),
            stmts: vec![Stmt::Return(Some(un(
                JUnOp::Neg,
                local_e(0, JType::CHAR),
                JType::INT,
            )))],
        };
        assert_eq!(
            check_kotlin(&bad_neg, &scope_int).unwrap_err().kind,
            KotlinTypeErrorKind::Operand
        );
        let fixed_neg = legalise_body_in_unit(&w, JType::INT, bad_neg);
        assert_eq!(check_kotlin(&fixed_neg, &scope_int), Ok(()));

        // Negative: c < i fails; positive: c < 'z' passes.
        let bad_cmp = Body {
            locals: locals.clone(),
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Lt,
                local_e(0, JType::CHAR),
                local_e(1, JType::INT),
                JType::BOOLEAN,
            )))],
        };
        assert_eq!(
            check_kotlin(&bad_cmp, &scope_bool).unwrap_err().kind,
            KotlinTypeErrorKind::Operand
        );
        let fixed_cmp = legalise_body_in_unit(&w, JType::BOOLEAN, bad_cmp);
        assert_eq!(check_kotlin(&fixed_cmp, &scope_bool), Ok(()));
    });
}

// ============================================================================================
// 3. Bitwise, shifts and compound assignments
// ============================================================================================

#[test]
fn bitwise_shifts_and_compound_assigns() {
    with_j_program(|p| {
        let w = World::new(p);
        let facts = w.facts();
        let j_ty = w.ty(J_CLS);
        let scope_int = Scope::new(&facts, j_ty).with_return(&JType::INT);
        let scope_void = Scope::new(&facts, j_ty).with_return(&JType::VOID);

        let locals = vec![
            klocal(JType::BYTE, KNull::NotNull, false),
            klocal(JType::INT, KNull::NotNull, false),
            klocal(JType::LONG, KNull::NotNull, false),
        ];

        // Negative: Byte and Byte fails; legalise wraps in Int casts.
        let bad_and = Body {
            locals: locals.clone(),
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::And,
                local_e(0, JType::BYTE),
                local_e(0, JType::BYTE),
                JType::INT,
            )))],
        };
        assert_eq!(
            check_kotlin(&bad_and, &scope_int).unwrap_err().kind,
            KotlinTypeErrorKind::Operand
        );
        let fixed_and = legalise_body_in_unit(&w, JType::INT, bad_and);
        assert_eq!(check_kotlin(&fixed_and, &scope_int), Ok(()));

        // Negative: Long shift distance fails; legalise wraps in `.toInt()`.
        let bad_shl = Body {
            locals: locals.clone(),
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Shl,
                local_e(1, JType::INT),
                local_e(2, JType::LONG),
                JType::INT,
            )))],
        };
        assert_eq!(
            check_kotlin(&bad_shl, &scope_int).unwrap_err().kind,
            KotlinTypeErrorKind::Operand
        );
        let fixed_shl = legalise_body_in_unit(&w, JType::INT, bad_shl);
        assert_eq!(check_kotlin(&fixed_shl, &scope_int), Ok(()));

        // Negative: Byte += 1 fails (`Assignment`), Int &= 1 fails (`Operand`); legalise expands both.
        let bad_comp = Body {
            locals: locals.clone(),
            stmts: vec![Stmt::Expr(assign_e(
                local_e(0, JType::BYTE),
                Some(JBinOp::Add),
                lit_int(1),
            ))],
        };
        assert_eq!(
            check_kotlin(&bad_comp, &scope_void).unwrap_err().kind,
            KotlinTypeErrorKind::Assignment
        );
        let fixed_comp = legalise_body_in_unit(&w, JType::VOID, bad_comp);
        assert_eq!(check_kotlin(&fixed_comp, &scope_void), Ok(()));

        let bad_bit_comp = Body {
            locals: locals.clone(),
            stmts: vec![Stmt::Expr(assign_e(
                local_e(1, JType::INT),
                Some(JBinOp::And),
                lit_int(0xff),
            ))],
        };
        assert_eq!(
            check_kotlin(&bad_bit_comp, &scope_void).unwrap_err().kind,
            KotlinTypeErrorKind::Operand
        );
        let fixed_bit_comp = legalise_body_in_unit(&w, JType::VOID, bad_bit_comp);
        assert_eq!(check_kotlin(&fixed_bit_comp, &scope_void), Ok(()));

        // Negative: `i += 1L` fails (`Assignment`); legalise expands to `i = (i + 1L).toInt()`.
        let bad_int_long = Body {
            locals,
            stmts: vec![Stmt::Expr(assign_e(
                local_e(1, JType::INT),
                Some(JBinOp::Add),
                lit_long(1),
            ))],
        };
        assert_eq!(
            check_kotlin(&bad_int_long, &scope_void).unwrap_err().kind,
            KotlinTypeErrorKind::Assignment
        );
        let fixed_int_long = legalise_body_in_unit(&w, JType::VOID, bad_int_long);
        assert_eq!(check_kotlin(&fixed_int_long, &scope_void), Ok(()));
    });
}

// ============================================================================================
// 4. Equality (==, ===, Double?)
// ============================================================================================

#[test]
fn equality_and_identity_rules() {
    with_j_program(|p| {
        let w = World::new(p);
        let facts = w.facts();
        let j_ty = w.ty(J_CLS);
        let scope_bool = Scope::new(&facts, j_ty).with_return(&JType::BOOLEAN);
        let str_ty = w.class("Ljava/lang/String;");
        let open_a = w.class("Ltest/J$OpenA;");
        let open_b = w.class("Ltest/J$OpenB;");
        let dbl_box = w.class("Ljava/lang/Double;");

        let locals = vec![
            klocal(JType::LONG, KNull::NotNull, false),
            klocal(JType::INT, KNull::NotNull, false),
            klocal(str_ty.clone(), KNull::NotNull, false),
            klocal(open_a.clone(), KNull::NotNull, false),
            klocal(open_b.clone(), KNull::NotNull, false),
            klocal(dbl_box.clone(), KNull::Nullable, true),
        ];

        // Negative: Long == Int fails (`Equality`); legalise promotes Int to Long.
        let bad_eq = Body {
            locals: locals.clone(),
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Eq,
                local_e(0, JType::LONG),
                local_e(1, JType::INT),
                JType::BOOLEAN,
            )))],
        };
        assert_eq!(
            check_kotlin(&bad_eq, &scope_bool).unwrap_err().kind,
            KotlinTypeErrorKind::Equality
        );
        let fixed_eq = legalise_body_in_unit(&w, JType::BOOLEAN, bad_eq);
        assert_eq!(check_kotlin(&fixed_eq, &scope_bool), Ok(()));

        // Negative: String === Int fails (`Equality`).
        let bad_id = Body {
            locals: locals.clone(),
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Eq,
                local_e(2, str_ty),
                local_e(1, JType::INT),
                JType::BOOLEAN,
            )))],
        };
        assert_eq!(
            check_kotlin(&bad_id, &scope_bool).unwrap_err().kind,
            KotlinTypeErrorKind::Equality
        );

        // Positive: OpenA === OpenB passes (kotlinc allows === on unrelated open classes).
        let ok_open = Body {
            locals: locals.clone(),
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Eq,
                local_e(3, open_a),
                local_e(4, open_b),
                JType::BOOLEAN,
            )))],
        };
        assert_eq!(check_kotlin(&ok_open, &scope_bool), Ok(()));

        // Positive: Double? == Double? passes (kotlinc compiles via IEEE areEqual(Double, Double)).
        let ok_dblq = Body {
            locals: locals.clone(),
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Eq,
                local_e(5, dbl_box.clone()),
                local_e(5, dbl_box.clone()),
                JType::BOOLEAN,
            )))],
        };
        assert_eq!(check_kotlin(&ok_dblq, &scope_bool), Ok(()));

        // Legalise puts `!!` on nullable Double? compared with plain Double.
        let mix_dbl = Body {
            locals,
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Eq,
                local_e(5, dbl_box),
                lit_double(1.0),
                JType::BOOLEAN,
            )))],
        };
        let fixed_mix = legalise_body_in_unit(&w, JType::BOOLEAN, mix_dbl);
        assert!(matches!(
            &fixed_mix.stmts[0],
            Stmt::Return(Some(Expr {
                kind: ExprKind::Binary { l, .. },
                ..
            })) if matches!(l.kind, ExprKind::NotNull(_))
        ));
    });
}

// ============================================================================================
// 5. Nullability, platform types (§2.3, §5.3), smart casts (§4.13)
// ============================================================================================

#[test]
fn nullability_platform_and_smart_casts() {
    with_j_program(|p| {
        let w = World::new(p);
        let facts = w.facts();
        let j_ty = w.ty(J_CLS);
        let str_ty = w.class("Ljava/lang/String;");
        let str_len = w.method("Ljava/lang/String;->length()I");
        let j_str = w.method("Ltest/J;->str()Ljava/lang/String;");
        let scope_int = Scope::new(&facts, j_ty).with_return(&JType::INT);
        let scope_str = Scope::new(&facts, j_ty).with_return(&str_ty);
        // Mark the method's return as non-null Kotlin String via a custom World.
        let get_x = w.method("Ltest/J;->getX()I");
        let w_nn = World::with_kotlin_sigs(
            p,
            &|m| {
                if m == get_x {
                    Some(KotlinDecl {
                        params: vec![],
                        ret: KotlinSlot::new(Nullability::NotNull),
                        receiver: None,
                        fields: vec![],
                    })
                } else {
                    None
                }
            },
            &|_| None,
        );
        let facts_nn = w_nn.facts();
        let scope_str_nn = Scope::new(&facts_nn, j_ty)
            .with_method(get_x, true)
            .with_return(&str_ty);

        // Negative: dereference of `String?` fails with `Nullability`.
        let bad_deref = Body {
            locals: vec![klocal(str_ty.clone(), KNull::Nullable, true)],
            stmts: vec![Stmt::Return(Some(virt_call(
                local_e(0, str_ty.clone()),
                str_len,
                vec![],
                JType::INT,
            )))],
        };
        assert_eq!(
            check_kotlin(&bad_deref, &scope_int).unwrap_err().kind,
            KotlinTypeErrorKind::Nullability
        );

        // Positive: platform call `J.str().length` dereferences without `!!` and returns into
        // non-null `String`.
        let ok_plat = Body {
            locals: vec![],
            stmts: vec![Stmt::Return(Some(static_call(
                j_str,
                vec![],
                str_ty.clone(),
            )))],
        };
        assert_eq!(check_kotlin(&ok_plat, &scope_str_nn), Ok(()));

        // Platform-valued local printed `T?` (`explicit_type: true, null: Platform`):
        // - Dereference gets `!!` from legalise and passes!
        let plat_deref = Body {
            locals: vec![klocal(str_ty.clone(), KNull::Platform, true)],
            stmts: vec![Stmt::Return(Some(virt_call(
                local_e(0, str_ty.clone()),
                str_len,
                vec![],
                JType::INT,
            )))],
        };
        assert_eq!(
            check_kotlin(&plat_deref, &scope_int).unwrap_err().kind,
            KotlinTypeErrorKind::Nullability
        );
        let fixed_plat = legalise_body_in_unit(&w, JType::INT, plat_deref);
        assert_eq!(check_kotlin(&fixed_plat, &scope_int), Ok(()));

        // - Returning a platform-valued local printed `T?` into a non-null `String` fails with
        //   `PlatformNeedsType` (`kotlin: platform value needs a type`, §5.3)!
        let bad_plat_ret = Body {
            locals: vec![klocal(str_ty.clone(), KNull::Platform, true)],
            stmts: vec![Stmt::Return(Some(local_e(0, str_ty.clone())))],
        };
        let err = check_kotlin(&bad_plat_ret, &scope_str_nn).unwrap_err();
        assert_eq!(err.kind, KotlinTypeErrorKind::PlatformNeedsType);
        assert_eq!(err.fallback_reason(), "kotlin: platform value needs a type");

        // Positive: smart cast after `if (s != null)` allows `s.length`.
        let ok_smart = Body {
            locals: vec![klocal(str_ty.clone(), KNull::Nullable, true)],
            stmts: vec![
                Stmt::If {
                    cond: bin(
                        JBinOp::Ne,
                        local_e(0, str_ty.clone()),
                        lit_null(),
                        JType::BOOLEAN,
                    ),
                    then: vec![Stmt::Return(Some(virt_call(
                        local_e(0, str_ty.clone()),
                        str_len,
                        vec![],
                        JType::INT,
                    )))],
                    else_: vec![],
                },
                Stmt::Return(Some(lit_int(0))),
            ],
        };
        assert_eq!(check_kotlin(&ok_smart, &scope_int), Ok(()));

        // Positive: smart cast after early return `if (s == null) return 0; return s.length`.
        let ok_early = Body {
            locals: vec![klocal(str_ty.clone(), KNull::Nullable, true)],
            stmts: vec![
                Stmt::If {
                    cond: bin(
                        JBinOp::Eq,
                        local_e(0, str_ty.clone()),
                        lit_null(),
                        JType::BOOLEAN,
                    ),
                    then: vec![Stmt::Return(Some(lit_int(0)))],
                    else_: vec![],
                },
                Stmt::Return(Some(virt_call(
                    local_e(0, str_ty.clone()),
                    str_len,
                    vec![],
                    JType::INT,
                ))),
            ],
        };
        assert_eq!(check_kotlin(&ok_early, &scope_int), Ok(()));

        // Negative (§4.13 stability): local reassigned between test and use loses smart cast!
        let bad_mutated = Body {
            locals: vec![klocal(str_ty.clone(), KNull::Nullable, true)],
            stmts: vec![Stmt::If {
                cond: bin(
                    JBinOp::Ne,
                    local_e(0, str_ty.clone()),
                    lit_null(),
                    JType::BOOLEAN,
                ),
                then: vec![
                    Stmt::Expr(assign_e(local_e(0, str_ty.clone()), None, lit_null())),
                    Stmt::Return(Some(virt_call(
                        local_e(0, str_ty.clone()),
                        str_len,
                        vec![],
                        JType::INT,
                    ))),
                ],
                else_: vec![],
            }],
        };
        assert_eq!(
            check_kotlin(&bad_mutated, &scope_int).unwrap_err().kind,
            KotlinTypeErrorKind::Nullability
        );

        // Negative (§4.13 stability): local assigned inside a lambda is never smart-cast!
        let bad_lambda_mut = Body {
            locals: vec![klocal(str_ty.clone(), KNull::Nullable, true)],
            stmts: vec![
                Stmt::Expr(Expr::synth(
                    ExprKind::Lambda {
                        params: vec![],
                        typed_params: false,
                        body: LambdaBody::Block(vec![Stmt::Expr(assign_e(
                            local_e(0, str_ty.clone()),
                            None,
                            lit_null(),
                        ))]),
                        origin: LambdaOrigin::Impl(get_x),
                    },
                    w.class("Ltest/J$SamRun;"),
                )),
                Stmt::If {
                    cond: bin(
                        JBinOp::Ne,
                        local_e(0, str_ty.clone()),
                        lit_null(),
                        JType::BOOLEAN,
                    ),
                    then: vec![Stmt::Return(Some(virt_call(
                        local_e(0, str_ty.clone()),
                        str_len,
                        vec![],
                        JType::INT,
                    )))],
                    else_: vec![],
                },
            ],
        };
        assert_eq!(
            check_kotlin(&bad_lambda_mut, &scope_int).unwrap_err().kind,
            KotlinTypeErrorKind::Nullability
        );
        let _ = scope_str;
    });
}

// ============================================================================================
// 6. Kotlin expression nodes: if/when/try/safe-call/elvis/not-null/as?/range/template
// ============================================================================================

#[test]
fn kotlin_expression_typing_and_checking() {
    with_j_program(|p| {
        let w = World::new(p);
        let facts = w.facts();
        let j_ty = w.ty(J_CLS);
        let str_ty = w.class("Ljava/lang/String;");
        let str_len = w.method("Ljava/lang/String;->length()I");

        let locals = vec![
            klocal(JType::BOOLEAN, KNull::NotNull, false),
            klocal(JType::INT, KNull::NotNull, false),
            klocal(JType::LONG, KNull::NotNull, false),
            klocal(str_ty.clone(), KNull::Nullable, true),
        ];
        let scope = Scope::new(&facts, j_ty).with_locals(&locals);

        // `if (c) i else l` has type Number (NOT Long)!
        let if_mixed = Expr::synth(
            ExprKind::IfExpr {
                cond: Box::new(local_e(0, JType::BOOLEAN)),
                then: Box::new(KBlock::value(local_e(1, JType::INT))),
                else_: Box::new(KBlock::value(local_e(2, JType::LONG))),
            },
            JType::LONG,
        );
        let kt = kotlin_type(&if_mixed, &scope);
        assert_ne!(kt.ty, JType::LONG);
        assert!(check_kotlin_expr(&if_mixed, Some(&KType::not_null(JType::LONG)), &scope).is_err());

        // `if (c) 1 else 2` adapts literals to Long.
        let if_lits = Expr::synth(
            ExprKind::IfExpr {
                cond: Box::new(local_e(0, JType::BOOLEAN)),
                then: Box::new(KBlock::value(lit_int(1))),
                else_: Box::new(KBlock::value(lit_int(2))),
            },
            JType::LONG,
        );
        assert_eq!(
            check_kotlin_expr(&if_lits, Some(&KType::not_null(JType::LONG)), &scope),
            Ok(())
        );

        // `s?.length` is `Int?`, `s?.length ?: 0` is non-null `Int`!
        let safe_len = Expr::synth(
            ExprKind::SafeCall {
                recv: Box::new(local_e(3, str_ty.clone())),
                call: Box::new(Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(str_len),
                        kind: InvokeKind::Virtual,
                        type_args: vec![],
                        args: vec![],
                    },
                    JType::INT,
                )),
            },
            JType::INT,
        );
        let safe_kt = kotlin_type(&safe_len, &scope);
        assert!(safe_kt.nullable);
        assert_eq!(safe_kt.ty, JType::INT);

        let elvis_len = Expr::synth(
            ExprKind::Elvis {
                value: Box::new(safe_len),
                default: Box::new(ElvisDefault::Expr(lit_int(0))),
            },
            JType::INT,
        );
        let elvis_kt = kotlin_type(&elvis_len, &scope);
        assert!(!elvis_kt.nullable);
        assert_eq!(
            check_kotlin_expr(&elvis_len, Some(&KType::not_null(JType::INT)), &scope),
            Ok(())
        );

        // `when (i) { 1 -> "a"; else -> "b" }` is non-null String.
        let when_e = Expr::synth(
            ExprKind::When(Box::new(WhenExpr {
                subject: Some(WhenSubject {
                    e: local_e(1, JType::INT),
                    binding: None,
                }),
                arms: vec![WhenArm {
                    conds: vec![WhenCond::Value(lit_int(1))],
                    body: KBlock::value(lit_str(&w, "a")),
                }],
                else_: Some(KBlock::value(lit_str(&w, "b"))),
                origin: WhenOrigin::IntSwitch,
                exhaustive: None,
            })),
            str_ty.clone(),
        );
        assert_eq!(
            check_kotlin_expr(&when_e, Some(&KType::not_null(str_ty.clone())), &scope),
            Ok(())
        );

        // `s as? String` is nullable `String?`; `"hello $i"` is non-null `String`; `1..10` is
        // non-null; `int.class` is platform `Class`, `Integer.class` is non-null `Class`.
        let safe_cast = Expr::synth(
            ExprKind::SafeCast {
                e: Box::new(local_e(3, str_ty.clone())),
                ty: Box::new(KType::not_null(str_ty.clone())),
            },
            str_ty.clone(),
        );
        assert!(kotlin_type(&safe_cast, &scope).nullable);

        let tmpl = Expr::synth(
            ExprKind::StringTemplate(vec![
                TemplatePart::Text("x=".into()),
                TemplatePart::Expr(local_e(1, JType::INT)),
            ]),
            str_ty.clone(),
        );
        assert!(!kotlin_type(&tmpl, &scope).nullable);

        let range = Expr::synth(
            ExprKind::Range {
                from: Box::new(lit_int(1)),
                to: Box::new(lit_int(10)),
                kind: RangeKind::Closed,
                step: None,
            },
            w.class("Ljava/lang/Object;"),
        );
        assert_eq!(check_kotlin_expr(&range, None, &scope), Ok(()));

        // Class literals (§5.6 / B1 #4): `int.class` is platform, `Integer.class` is non-null.
        let cls_ty = w.class("Ljava/lang/Class;");
        let prim_cls = Expr::synth(ExprKind::ClassLit(JType::INT), cls_ty.clone());
        let box_cls = Expr::synth(ExprKind::ClassLit(w.class("Ljava/lang/Integer;")), cls_ty);
        assert!(kotlin_type(&prim_cls, &scope).flexible);
        assert!(!kotlin_type(&box_cls, &scope).flexible);
        assert!(!kotlin_type(&box_cls, &scope).nullable);

        // `cast_prints_non_null` rule.
        assert!(cast_prints_non_null(&lit_str(&w, "hi")));
        assert!(cast_prints_non_null(&Expr::synth(
            ExprKind::NotNull(Box::new(local_e(3, str_ty.clone()))),
            str_ty.clone()
        )));
        assert!(!cast_prints_non_null(&local_e(3, str_ty)));
    });
}

// ============================================================================================
// 7. Assignments as values: unconditional, loop condition, short-circuit (M5)
// ============================================================================================

#[test]
fn assignments_as_values_rejected_and_hoisted() {
    with_j_program(|p| {
        let w = World::new(p);
        let facts = w.facts();
        let j_ty = w.ty(J_CLS);
        let scope_int = Scope::new(&facts, j_ty).with_return(&JType::INT);
        let scope_void = Scope::new(&facts, j_ty).with_return(&JType::VOID);
        let node_ty = w.class("Ltest/J$Node;");
        let next_node = w.method("Ltest/J$Node;->nextNode()Ltest/J$Node;");

        // 1. Unconditional `return (x = 3)`: rejected with ConditionalAssignment; legalise hoists.
        let bad_val = Body {
            locals: vec![klocal(JType::INT, KNull::NotNull, false)],
            stmts: vec![Stmt::Return(Some(assign_e(
                local_e(0, JType::INT),
                None,
                lit_int(3),
            )))],
        };
        let err = check_kotlin(&bad_val, &scope_int).unwrap_err();
        assert_eq!(err.kind, KotlinTypeErrorKind::ConditionalAssignment);
        assert_eq!(err.fallback_reason(), "kotlin: conditional assignment");

        let fixed_val = legalise_body_in_unit(&w, JType::INT, bad_val);
        assert_eq!(check_kotlin(&fixed_val, &scope_int), Ok(()));
        assert_eq!(fixed_val.stmts.len(), 2);

        // 2. Loop condition `while ((n = n.nextNode()) != null) {}`: becomes `while (true) { n = ...; if (n == null) break; }`.
        let bad_while = Body {
            locals: vec![klocal(node_ty.clone(), KNull::Platform, false)],
            stmts: vec![Stmt::While {
                cond: bin(
                    JBinOp::Ne,
                    assign_e(
                        local_e(0, node_ty.clone()),
                        None,
                        virt_call(
                            local_e(0, node_ty.clone()),
                            next_node,
                            vec![],
                            node_ty.clone(),
                        ),
                    ),
                    lit_null(),
                    JType::BOOLEAN,
                ),
                body: vec![],
                label: None,
            }],
        };
        assert_eq!(
            check_kotlin(&bad_while, &scope_void).unwrap_err().kind,
            KotlinTypeErrorKind::ConditionalAssignment
        );
        let fixed_while = legalise_body_in_unit(&w, JType::VOID, bad_while);
        assert_eq!(check_kotlin(&fixed_while, &scope_void), Ok(()));
        assert!(matches!(
            &fixed_while.stmts[0],
            Stmt::While {
                cond: Expr { kind: ExprKind::Lit(Literal::Bool(true)), .. },
                body,
                ..
            } if body.len() >= 2
        ));

        // 3. Short-circuit `if (p != null && (q = p.nextNode()) != null) {}` (M5):
        //    MUST NOT hoist `q = p.nextNode()` before `if`! Wraps RHS in `Run { ... }`.
        let bad_cond = Body {
            locals: vec![
                klocal(node_ty.clone(), KNull::Nullable, true),
                klocal(node_ty.clone(), KNull::Nullable, true),
            ],
            stmts: vec![Stmt::If {
                cond: bin(
                    JBinOp::CondAnd,
                    bin(
                        JBinOp::Ne,
                        local_e(0, node_ty.clone()),
                        lit_null(),
                        JType::BOOLEAN,
                    ),
                    bin(
                        JBinOp::Ne,
                        assign_e(
                            local_e(1, node_ty.clone()),
                            None,
                            virt_call(
                                local_e(0, node_ty.clone()),
                                next_node,
                                vec![],
                                node_ty.clone(),
                            ),
                        ),
                        lit_null(),
                        JType::BOOLEAN,
                    ),
                    JType::BOOLEAN,
                ),
                then: vec![],
                else_: vec![],
            }],
        };
        let fixed_cond = legalise_body_in_unit(&w, JType::VOID, bad_cond);
        // Nothing hoisted before the `If`!
        assert_eq!(fixed_cond.stmts.len(), 1);
        assert_eq!(check_kotlin(&fixed_cond, &scope_void), Ok(()));
    });
}

// ============================================================================================
// 8. §5.6 binding conditions (verify-exact.md B1) & overload resolution
// ============================================================================================

#[test]
fn binding_conditions_b1_and_overload_resolution() {
    with_j_program(|p| {
        let w = World::new(p);
        let facts = w.facts();
        let j_ty = w.ty(J_CLS);
        let scope_void = Scope::new(&facts, j_ty).with_return(&JType::VOID);
        let scope_int = Scope::new(&facts, j_ty).with_return(&JType::INT);
        let obj_jty = w.class("Ljava/lang/Object;");
        let scope_obj = Scope::new(&facts, j_ty).with_return(&obj_jty);

        // --- B1 #1: SAM overloads (`J.submit(SamRun)` vs `J.submit(SamCall)`) ---
        let submit_call = w.method("Ltest/J;->submit(Ltest/J$SamCall;)Ljava/lang/Object;");
        let submit_run_only = w.method("Ltest/J;->submitRunOnly(Ltest/J$SamRun;)V");
        let sam_call_ty = w.ty("Ltest/J$SamCall;");
        let sam_run_ty = w.ty("Ltest/J$SamRun;");
        let bare_lam = |iface: TypeId| {
            Expr::synth(
                ExprKind::KLambda(Box::new(dexrs_ast::KLambda {
                    params: vec![],
                    body: KBlock::value(lit_int(42)),
                    suspend: false,
                    composable: false,
                    receiver: None,
                    sam_ctor: None,
                    origin: LambdaOrigin::Impl(submit_call),
                })),
                JType::class(iface),
            )
        };

        // Positive: single-overload `submitRunOnly { .. }` accepts bare lambda.
        let ok_sam = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(static_call(
                submit_run_only,
                vec![bare_lam(sam_run_ty)],
                JType::VOID,
            ))],
        };
        assert_eq!(check_kotlin(&ok_sam, &scope_void), Ok(()));

        // Negative: overloaded `J.submit { 42 }` for `SamCall` rejected with `Overload`!
        let bad_sam = Body {
            locals: vec![],
            stmts: vec![Stmt::Return(Some(static_call(
                submit_call,
                vec![bare_lam(sam_call_ty)],
                w.class("Ljava/lang/Object;"),
            )))],
        };
        let err = check_kotlin(&bad_sam, &scope_obj).unwrap_err();
        assert_eq!(err.kind, KotlinTypeErrorKind::Overload);
        assert_eq!(err.fallback_reason(), "kotlin: overload");

        // Legalise sets `sam_ctor = Some(SamCall)`, then `check_kotlin` accepts!
        let fixed_sam = legalise_body_in_unit(&w, w.class("Ljava/lang/Object;"), bad_sam);
        assert_eq!(check_kotlin(&fixed_sam, &scope_obj), Ok(()));
        if let Stmt::Return(Some(Expr {
            kind: ExprKind::Call { args, .. },
            ..
        })) = &fixed_sam.stmts[0]
        {
            assert!(matches!(
                &args[0].kind,
                ExprKind::KLambda(kl) if kl.sam_ctor == Some(sam_call_ty)
            ));
        } else {
            panic!("expected Call with KLambda");
        }

        // --- B1 #2: Java field vs getter (`J.x` shadows `J.getX()`, `J.getURL()` has no field) ---
        let get_x = w.method("Ltest/J;->getX()I");
        let get_url = w.method("Ltest/J;->getURL()I");
        let j_jty = w.class(J_CLS);

        // Negative: `PropertyRead { prop: JavaGetter { get: getX } }` fails (`Overload`).
        let bad_prop = Body {
            locals: vec![klocal(j_jty.clone(), KNull::NotNull, false)],
            stmts: vec![Stmt::Return(Some(Expr::synth(
                ExprKind::PropertyRead {
                    recv: Some(Box::new(local_e(0, j_jty.clone()))),
                    prop: PropRef::JavaGetter {
                        get: get_x,
                        set: None,
                    },
                },
                JType::INT,
            )))],
        };
        assert_eq!(
            check_kotlin(&bad_prop, &scope_int).unwrap_err().kind,
            KotlinTypeErrorKind::Overload
        );
        // Legalise rewrites it back to `j.getX()` (`ExprKind::Call`), then passes!
        let fixed_prop = legalise_body_in_unit(&w, JType::INT, bad_prop);
        assert_eq!(check_kotlin(&fixed_prop, &scope_int), Ok(()));
        assert!(matches!(
            &fixed_prop.stmts[0],
            Stmt::Return(Some(Expr {
                kind: ExprKind::Call { target: InvokeTarget::Method(m), .. },
                ..
            })) if *m == get_x
        ));

        // Positive: `j.url` (`getURL()`, no field `url`) passes!
        let ok_prop = Body {
            locals: vec![klocal(j_jty.clone(), KNull::NotNull, false)],
            stmts: vec![Stmt::Return(Some(Expr::synth(
                ExprKind::PropertyRead {
                    recv: Some(Box::new(local_e(0, j_jty))),
                    prop: PropRef::JavaGetter {
                        get: get_url,
                        set: None,
                    },
                },
                JType::INT,
            )))],
        };
        assert_eq!(check_kotlin(&ok_prop, &scope_int), Ok(()));

        // --- B1 #3: Mapped builtins (`removeAt`, `length`, `size`, `get`, `toInt`, ...) ---
        assert_eq!(
            kotlin_member_name(p, w.method("Ljava/util/List;->remove(I)Ljava/lang/Object;")),
            Some("removeAt")
        );
        assert_eq!(
            kotlin_member_name(p, w.method("Ljava/util/List;->remove(Ljava/lang/Object;)Z")),
            None
        );
        assert_eq!(
            kotlin_member_name(p, w.method("Ljava/lang/String;->length()I")),
            Some("length")
        );
        assert_eq!(
            kotlin_member_name(p, w.method("Ljava/lang/String;->charAt(I)C")),
            Some("get")
        );
        assert_eq!(
            kotlin_member_name(p, w.method("Ljava/lang/Number;->intValue()I")),
            Some("toInt")
        );
        assert_eq!(
            kotlin_member_name(p, w.method("Ljava/lang/Enum;->ordinal()I")),
            Some("ordinal")
        );
        assert_eq!(
            kotlin_member_name(p, w.method("Ljava/lang/Enum;->name()Ljava/lang/String;")),
            Some("name")
        );
        assert_eq!(
            kotlin_member_name(
                p,
                w.method("Ljava/lang/Throwable;->getMessage()Ljava/lang/String;")
            ),
            Some("message")
        );
        assert_eq!(
            kotlin_member_name(
                p,
                w.method("Ljava/lang/Object;->getClass()Ljava/lang/Class;")
            ),
            Some("javaClass")
        );
        assert_eq!(
            kotlin_member_name(
                p,
                w.method("Ljava/util/Map$Entry;->getKey()Ljava/lang/Object;")
            ),
            Some("key")
        );

        // --- Overload disambiguation: `h(int)` vs `h(Integer)`, `pick(String)` vs `pick(Integer)` ---
        let h_int = w.method("Ltest/J;->h(I)V");
        let h_box = w.method("Ltest/J;->h(Ljava/lang/Integer;)V");
        let pick_str = w.method("Ltest/J;->pick(Ljava/lang/String;)V");

        // `J.h(i)` for `h(int)` is unambiguous (int beats Integer).
        let ok_h_int = Body {
            locals: vec![klocal(JType::INT, KNull::NotNull, false)],
            stmts: vec![Stmt::Expr(static_call(
                h_int,
                vec![local_e(0, JType::INT)],
                JType::VOID,
            ))],
        };
        assert_eq!(check_kotlin(&ok_h_int, &scope_void), Ok(()));

        // `J.h(i)` targeting `h(Integer)` fails (`Overload`, because `h(int)` wins!).
        // Legalise inserts `Cast(Integer)` (prints `i as Int?`), then passes!
        let bad_h_box = Body {
            locals: vec![klocal(JType::INT, KNull::NotNull, false)],
            stmts: vec![Stmt::Expr(static_call(
                h_box,
                vec![local_e(0, JType::INT)],
                JType::VOID,
            ))],
        };
        assert_eq!(
            check_kotlin(&bad_h_box, &scope_void).unwrap_err().kind,
            KotlinTypeErrorKind::Overload
        );
        let fixed_h_box = legalise_body_in_unit(&w, JType::VOID, bad_h_box);
        assert_eq!(check_kotlin(&fixed_h_box, &scope_void), Ok(()));

        // `J.pick(null)` is ambiguous between `pick(String)` and `pick(Integer)`; legalise casts
        // `null` to `String?`.
        let bad_null_ov = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(static_call(
                pick_str,
                vec![lit_null()],
                JType::VOID,
            ))],
        };
        assert_eq!(
            check_kotlin(&bad_null_ov, &scope_void).unwrap_err().kind,
            KotlinTypeErrorKind::Overload
        );
        let fixed_null_ov = legalise_body_in_unit(&w, JType::VOID, bad_null_ov);
        assert_eq!(check_kotlin(&fixed_null_ov, &scope_void), Ok(()));

        // Boxing cleanup: `Integer.valueOf(i)` in `takeInt` or `h(int)` unwraps, and
        // `box.intValue()` unwraps (with `!!` when nullable).
        let int_val_of = w.method("Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;");
        let int_value = w.method("Ljava/lang/Integer;->intValue()I");
        let int_box = w.class("Ljava/lang/Integer;");
        let unbox_body = Body {
            locals: vec![klocal(int_box.clone(), KNull::Nullable, true)],
            stmts: vec![Stmt::Return(Some(virt_call(
                local_e(0, int_box.clone()),
                int_value,
                vec![],
                JType::INT,
            )))],
        };
        let fixed_unbox = legalise_body_in_unit(&w, JType::INT, unbox_body);
        assert_eq!(check_kotlin(&fixed_unbox, &scope_int), Ok(()));
        assert!(matches!(
            &fixed_unbox.stmts[0],
            Stmt::Return(Some(Expr {
                kind: ExprKind::NotNull(_),
                ..
            }))
        ));

        let box_body = Body {
            locals: vec![klocal(JType::INT, KNull::NotNull, false)],
            stmts: vec![Stmt::Return(Some(static_call(
                int_val_of,
                vec![local_e(0, JType::INT)],
                int_box,
            )))],
        };
        let fixed_box = legalise_body_in_unit(&w, w.class("Ljava/lang/Object;"), box_body);
        assert!(matches!(
            &fixed_box.stmts[0],
            Stmt::Return(Some(Expr {
                kind: ExprKind::Local(LocalId(0)),
                ..
            }))
        ));
    });
}

// ============================================================================================
// 9. Arrays, throw, condition, cast, raw nodes, fuel budget
// ============================================================================================

#[test]
fn arrays_throw_condition_cast_raw_and_budget() {
    with_j_program(|p| {
        let w = World::new(p);
        let facts = w.facts();
        let j_ty = w.ty(J_CLS);
        let str_ty = w.class("Ljava/lang/String;");
        let obj_ty = w.class("Ljava/lang/Object;");
        let thr_ty = w.class("Ljava/lang/Throwable;");
        let scope_void = Scope::new(&facts, j_ty).with_return(&JType::VOID);
        let obj_arr = JType::array_of(obj_ty.clone());
        let scope_obj_arr = Scope::new(&facts, j_ty).with_return(&obj_arr);

        // Negative: Array<String> does not fit Array<Any> (Kotlin arrays are invariant!).
        let bad_arr_var = Body {
            locals: vec![klocal(
                JType::array_of(str_ty.clone()),
                KNull::NotNull,
                false,
            )],
            stmts: vec![Stmt::Return(Some(local_e(
                0,
                JType::array_of(str_ty.clone()),
            )))],
        };
        assert_eq!(
            check_kotlin(&bad_arr_var, &scope_obj_arr).unwrap_err().kind,
            KotlinTypeErrorKind::Return
        );

        // Negative: Long array index fails with `Index`.
        let bad_idx = Body {
            locals: vec![
                klocal(JType::array_of(JType::INT), KNull::NotNull, false),
                klocal(JType::LONG, KNull::NotNull, false),
            ],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::ArrayIndex {
                    arr: Box::new(local_e(0, JType::array_of(JType::INT))),
                    idx: Box::new(local_e(1, JType::LONG)),
                },
                JType::INT,
            ))],
        };
        assert_eq!(
            check_kotlin(&bad_idx, &scope_void).unwrap_err().kind,
            KotlinTypeErrorKind::Index
        );

        // Negative: `Boolean?` condition fails with `Condition`.
        let bool_box = w.class("Ljava/lang/Boolean;");
        let bad_cond = Body {
            locals: vec![klocal(bool_box.clone(), KNull::Nullable, true)],
            stmts: vec![Stmt::If {
                cond: local_e(0, bool_box),
                then: vec![],
                else_: vec![],
            }],
        };
        assert_eq!(
            check_kotlin(&bad_cond, &scope_void).unwrap_err().kind,
            KotlinTypeErrorKind::Condition
        );

        // Negative: `throw Throwable?` fails with `Throw`.
        let bad_throw = Body {
            locals: vec![klocal(thr_ty.clone(), KNull::Nullable, true)],
            stmts: vec![Stmt::Throw(local_e(0, thr_ty))],
        };
        assert_eq!(
            check_kotlin(&bad_throw, &scope_void).unwrap_err().kind,
            KotlinTypeErrorKind::Throw
        );

        // Negative: `(int) true` fails with `Cast`.
        let bad_cast = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(cast_e(lit_bool(true), JType::INT))],
        };
        assert_eq!(
            check_kotlin(&bad_cast, &scope_void).unwrap_err().kind,
            KotlinTypeErrorKind::Cast
        );

        // Negative: raw `Stmt::Monitor` fails with `NoKotlinForm`.
        let bad_mon = Body {
            locals: vec![klocal(obj_ty.clone(), KNull::NotNull, false)],
            stmts: vec![Stmt::Monitor {
                enter: true,
                obj: local_e(0, obj_ty.clone()),
            }],
        };
        let err = check_kotlin(&bad_mon, &scope_void).unwrap_err();
        assert_eq!(
            err.kind,
            KotlinTypeErrorKind::NoKotlinForm("no Kotlin form: monitor")
        );
        assert_eq!(err.fallback_reason(), "no Kotlin form: monitor");

        // Fuel budget exhaustion.
        let mut tiny = Fuel::new(1);
        let ok_body = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(bin(
                JBinOp::Add,
                lit_int(1),
                lit_int(2),
                JType::INT,
            ))],
        };
        let berr = check_kotlin_with_fuel(&ok_body, &scope_void, &mut tiny).unwrap_err();
        assert_eq!(berr.kind, KotlinTypeErrorKind::Budget);
        assert_eq!(berr.fallback_reason(), "budget");
        assert_eq!(tiny.remaining(), 0);

        let mut zero = Fuel::new(0);
        assert!(kotlin_type_with_fuel(&lit_int(1), &scope_void, &mut zero).is_err());

        // Also check field lookup helper works cleanly with `J.x`.
        let _x_field = w.field(J_CLS, "x");
    });
}

// ============================================================================================
// 10. Regression tests for spec correctness findings
// ============================================================================================

#[test]
fn regression_spec_correctness_fixes() {
    with_j_program(|p| {
        let w = World::new(p);
        let facts = w.facts();
        let j_ty = w.ty(J_CLS);
        let open_a_ty = w.ty("Ltest/J$OpenA;");
        let open_a = w.class("Ltest/J$OpenA;");
        let open_b = w.class("Ltest/J$OpenB;");
        let str_ty = w.class("Ljava/lang/String;");
        let cs_ty = w.class("Ljava/lang/CharSequence;");
        let obj_ty = w.class("Ljava/lang/Object;");
        let int_box = w.class("Ljava/lang/Integer;");
        let long_box = w.class("Ljava/lang/Long;");
        let byte_box = w.class("Ljava/lang/Byte;");
        let double_box = w.class("Ljava/lang/Double;");
        let scope_void = Scope::new(&facts, j_ty).with_return(&JType::VOID);
        let scope_int = Scope::new(&facts, j_ty).with_return(&JType::INT);
        let scope_long = Scope::new(&facts, j_ty).with_return(&JType::LONG);
        let scope_char = Scope::new(&facts, j_ty).with_return(&JType::CHAR);
        let scope_bool = Scope::new(&facts, j_ty).with_return(&JType::BOOLEAN);
        let scope_obj = Scope::new(&facts, j_ty).with_return(&obj_ty);
        let scope_str = Scope::new(&facts, j_ty).with_return(&str_ty);

        // 1. Inferred local must NOT retain `KTy::lit`; `fill_locals` must set `explicit_type`
        //    for `long j = 5; return j;`.
        let unannotated_long_lit = Body {
            locals: vec![klocal(JType::LONG, KNull::NotNull, false)],
            stmts: vec![
                Stmt::Declare {
                    local: LocalId(0),
                    init: Some(lit_int(5)),
                },
                Stmt::Return(Some(local_e(0, JType::LONG))),
            ],
        };
        assert_eq!(
            check_kotlin(&unannotated_long_lit, &scope_long)
                .unwrap_err()
                .kind,
            KotlinTypeErrorKind::Return
        );
        let raw_long_lit = Body {
            locals: vec![LocalDecl::var(JType::LONG)],
            stmts: vec![
                Stmt::Declare {
                    local: LocalId(0),
                    init: Some(lit_int(5)),
                },
                Stmt::Return(Some(local_e(0, JType::LONG))),
            ],
        };
        let fixed_long_lit = legalise_body_in_unit(&w, JType::LONG, raw_long_lit);
        assert!(
            fixed_long_lit.locals[0]
                .kotlin
                .as_ref()
                .unwrap()
                .explicit_type
        );
        assert_eq!(check_kotlin(&fixed_long_lit, &scope_long), Ok(()));

        // 2. Assignment hoisting JLS §15.26.1 evaluation order on non-local targets:
        //    (a) `arr[i] = (i = 2)` must spill `i` into a temp BEFORE `i = 2`.
        let int_arr = JType::array_of(JType::INT);
        let alias_arr = Body {
            locals: vec![
                klocal(int_arr.clone(), KNull::NotNull, false),
                klocal(JType::INT, KNull::NotNull, false),
            ],
            stmts: vec![Stmt::Expr(assign_e(
                Expr::synth(
                    ExprKind::ArrayIndex {
                        arr: Box::new(local_e(0, int_arr.clone())),
                        idx: Box::new(local_e(1, JType::INT)),
                    },
                    JType::INT,
                ),
                None,
                assign_e(local_e(1, JType::INT), None, lit_int(2)),
            ))],
        };
        let fixed_alias_arr = legalise_body_in_unit(&w, JType::VOID, alias_arr);
        assert_eq!(check_kotlin(&fixed_alias_arr, &scope_void), Ok(()));
        // Statement 0 must be `val t = i`, statement 1 `i = 2`, statement 2 `arr[t] = i`.
        assert_eq!(fixed_alias_arr.stmts.len(), 3);
        assert!(matches!(
            &fixed_alias_arr.stmts[0],
            Stmt::Declare {
                init: Some(Expr {
                    kind: ExprKind::Local(LocalId(1)),
                    ..
                }),
                ..
            }
        ));
        assert!(matches!(
            &fixed_alias_arr.stmts[1],
            Stmt::Expr(Expr {
                kind: ExprKind::Assign { .. },
                ..
            })
        ));

        //    (b) `J.takeInt(J.getJ().f = J.compute())` must spill `J.getJ()` BEFORE `J.compute()`.
        let get_j = w.method("Ltest/J;->getJ()Ltest/J;");
        let compute = w.method("Ltest/J;->compute()I");
        let take_int = w.method("Ltest/J;->takeInt(I)V");
        let f_field = w.field(J_CLS, "f");
        let eval_order = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(static_call(
                take_int,
                vec![assign_e(
                    Expr::synth(
                        ExprKind::Field {
                            obj: Some(Box::new(static_call(get_j, vec![], w.class(J_CLS)))),
                            field: f_field,
                        },
                        JType::INT,
                    ),
                    None,
                    static_call(compute, vec![], JType::INT),
                )],
                JType::VOID,
            ))],
        };
        let fixed_eval_order = legalise_body_in_unit(&w, JType::VOID, eval_order);
        assert_eq!(check_kotlin(&fixed_eval_order, &scope_void), Ok(()));
        // First statement must evaluate `J.getJ()`, second must evaluate `J.compute()`.
        assert!(matches!(
            &fixed_eval_order.stmts[0],
            Stmt::Declare {
                init: Some(Expr {
                    kind: ExprKind::Call {
                        target: InvokeTarget::Method(m),
                        ..
                    },
                    ..
                }),
                ..
            } if *m == get_j
        ));
        assert!(matches!(
            &fixed_eval_order.stmts[1],
            Stmt::Declare {
                init: Some(Expr {
                    kind: ExprKind::Call {
                        target: InvokeTarget::Method(m),
                        ..
                    },
                    ..
                }),
                ..
            } if *m == compute
        ));

        // 3. Boxing/unboxing slot conditions:
        //    (a) `Object f(byte b) { return Integer.valueOf(b); }` must convert `b` to `Int`,
        //        not leave bare `b`.
        let int_val_of = w.method("Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;");
        let int_value = w.method("Ljava/lang/Integer;->intValue()I");
        let get_class = w.method("Ljava/lang/Object;->getClass()Ljava/lang/Class;");
        let boxed_int_m = w.method("Ltest/J;->boxedInt()Ljava/lang/Integer;");
        let box_byte = Body {
            locals: vec![klocal(JType::BYTE, KNull::NotNull, false)],
            stmts: vec![Stmt::Return(Some(static_call(
                int_val_of,
                vec![local_e(0, JType::BYTE)],
                int_box.clone(),
            )))],
        };
        let fixed_box_byte = legalise_body_in_unit(&w, obj_ty.clone(), box_byte);
        assert_eq!(check_kotlin(&fixed_box_byte, &scope_obj), Ok(()));
        assert!(matches!(
            &fixed_box_byte.stmts[0],
            Stmt::Return(Some(Expr {
                kind: ExprKind::Cast {
                    ty: JType::Prim(Prim::Int),
                    ..
                },
                ..
            }))
        ));

        //    (b) `Integer.valueOf(x).getClass()` must NOT strip `Integer.valueOf(x)`.
        let box_get_cls = Body {
            locals: vec![klocal(JType::INT, KNull::NotNull, false)],
            stmts: vec![Stmt::Return(Some(virt_call(
                static_call(int_val_of, vec![local_e(0, JType::INT)], int_box.clone()),
                get_class,
                vec![],
                w.class("Ljava/lang/Class;"),
            )))],
        };
        let fixed_box_cls = legalise_body_in_unit(&w, obj_ty.clone(), box_get_cls);
        assert_eq!(check_kotlin(&fixed_box_cls, &scope_obj), Ok(()));
        assert!(matches!(
            &fixed_box_cls.stmts[0],
            Stmt::Return(Some(Expr {
                kind: ExprKind::Call {
                    recv: Some(r),
                    ..
                },
                ..
            })) if matches!(r.kind, ExprKind::Call { target: InvokeTarget::Method(m), .. } if m == int_val_of)
        ));

        //    (c) `Object f() { return J.boxedInt().intValue(); }` must NOT strip `intValue()`.
        let unbox_in_obj = Body {
            locals: vec![],
            stmts: vec![Stmt::Return(Some(virt_call(
                static_call(boxed_int_m, vec![], int_box.clone()),
                int_value,
                vec![],
                JType::INT,
            )))],
        };
        let fixed_unbox_obj = legalise_body_in_unit(&w, obj_ty.clone(), unbox_in_obj);
        assert_eq!(check_kotlin(&fixed_unbox_obj, &scope_obj), Ok(()));
        assert!(matches!(
            &fixed_unbox_obj.stmts[0],
            Stmt::Return(Some(Expr {
                kind: ExprKind::Call {
                    target: InvokeTarget::Method(m),
                    ..
                },
                ..
            })) if *m == int_value
        ));

        //    (d) `J.boxedInt().intValue() == 1` must NOT strip `intValue()`.
        let unbox_in_eq = Body {
            locals: vec![],
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Eq,
                virt_call(
                    static_call(boxed_int_m, vec![], int_box.clone()),
                    int_value,
                    vec![],
                    JType::INT,
                ),
                lit_int(1),
                JType::BOOLEAN,
            )))],
        };
        let fixed_unbox_eq = legalise_body_in_unit(&w, JType::BOOLEAN, unbox_in_eq);
        assert_eq!(check_kotlin(&fixed_unbox_eq, &scope_bool), Ok(()));
        assert!(matches!(
            &fixed_unbox_eq.stmts[0],
            Stmt::Return(Some(Expr {
                kind: ExprKind::Binary { l, .. },
                ..
            })) if matches!(l.kind, ExprKind::Call { target: InvokeTarget::Method(m), .. } if m == int_value)
        ));

        // 4. `int f(char c) { return c + 1; }` (`e.ty = JType::INT`) must convert `c` to `Int`
        //    (`c.code + 1`), not treat as native Char arithmetic!
        let char_add_int = Body {
            locals: vec![klocal(JType::CHAR, KNull::NotNull, false)],
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Add,
                local_e(0, JType::CHAR),
                lit_int(1),
                JType::INT,
            )))],
        };
        let fixed_char_add = legalise_body_in_unit(&w, JType::INT, char_add_int);
        assert_eq!(check_kotlin(&fixed_char_add, &scope_int), Ok(()));
        assert!(matches!(
            &fixed_char_add.stmts[0],
            Stmt::Return(Some(Expr {
                kind: ExprKind::Binary { l, .. },
                ..
            })) if matches!(l.kind, ExprKind::Cast { ty: JType::Prim(Prim::Int), .. })
        ));

        // 5. Stale memo & `Char + Long` typing: `(char + long) * 2` and `(char + long) < 0L`
        //    must NOT truncate to Int; `return char + long` in Char method must insert `.toChar()`.
        let char_plus_long_mul = Body {
            locals: vec![
                klocal(JType::CHAR, KNull::NotNull, false),
                klocal(JType::LONG, KNull::NotNull, false),
            ],
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Mul,
                bin(
                    JBinOp::Add,
                    local_e(0, JType::CHAR),
                    local_e(1, JType::LONG),
                    JType::LONG,
                ),
                lit_int(2),
                JType::LONG,
            )))],
        };
        let fixed_cplm = legalise_body_in_unit(&w, JType::LONG, char_plus_long_mul);
        assert_eq!(check_kotlin(&fixed_cplm, &scope_long), Ok(()));
        // Outer return must be Binary(Mul, Binary(Add, Cast(Int, c), l), 2), NOT wrapped in Cast(Int)!
        assert!(matches!(
            &fixed_cplm.stmts[0],
            Stmt::Return(Some(Expr {
                kind: ExprKind::Binary {
                    op: JBinOp::Mul,
                    l,
                    ..
                },
                ..
            })) if matches!(l.kind, ExprKind::Binary { op: JBinOp::Add, .. })
        ));

        let char_plus_long_ret_char = Body {
            locals: vec![
                klocal(JType::CHAR, KNull::NotNull, false),
                klocal(JType::LONG, KNull::NotNull, false),
            ],
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Add,
                local_e(0, JType::CHAR),
                local_e(1, JType::LONG),
                JType::LONG,
            )))],
        };
        let fixed_cpl_char = legalise_body_in_unit(&w, JType::CHAR, char_plus_long_ret_char);
        assert_eq!(check_kotlin(&fixed_cpl_char, &scope_char), Ok(()));

        // 6. `cast_prints_non_null` matches `dexrs_ast::kotlin_cast_prints_non_null`.
        for expr in [
            Expr::synth(
                ExprKind::NotNull(Box::new(local_e(0, obj_ty.clone()))),
                obj_ty.clone(),
            ),
            Expr::synth(ExprKind::StringTemplate(vec![]), str_ty.clone()),
            Expr::synth(ExprKind::ObjectRef(j_ty), w.class(J_CLS)),
            Expr::synth(ExprKind::CoroutineContext, obj_ty.clone()),
            local_e(0, obj_ty.clone()),
        ] {
            assert_eq!(
                cast_prints_non_null(&expr),
                dexrs_ast::kotlin_cast_prints_non_null(&expr)
            );
        }

        // 7. Smart-cast flow analysis:
        let str_len = w.method("Ljava/lang/String;->length()I");
        //    (a) Labeled `break@L` allows labeled statement to complete normally -> smart cast invalid!
        let lbl = dexrs_ast::LabelId(0);
        let labeled_break_body = Body {
            locals: vec![
                klocal(str_ty.clone(), KNull::Nullable, true),
                klocal(JType::BOOLEAN, KNull::NotNull, false),
            ],
            stmts: vec![
                Stmt::If {
                    cond: bin(
                        JBinOp::Eq,
                        local_e(0, str_ty.clone()),
                        lit_null(),
                        JType::BOOLEAN,
                    ),
                    then: vec![Stmt::Labeled {
                        label: lbl,
                        stmt: Box::new(Stmt::Nested(vec![
                            Stmt::If {
                                cond: local_e(1, JType::BOOLEAN),
                                then: vec![Stmt::Break(Some(lbl))],
                                else_: vec![],
                            },
                            Stmt::Return(Some(lit_int(0))),
                        ])),
                    }],
                    else_: vec![],
                },
                Stmt::Return(Some(virt_call(
                    local_e(0, str_ty.clone()),
                    str_len,
                    vec![],
                    JType::INT,
                ))),
            ],
        };
        assert_eq!(
            check_kotlin(&labeled_break_body, &scope_int)
                .unwrap_err()
                .kind,
            KotlinTypeErrorKind::Nullability
        );

        //    (b) `KBlock` mutation kills smart cast: `if (s != null) { s = null; s } else "a"`.
        let kblock_mut = Body {
            locals: vec![klocal(str_ty.clone(), KNull::Nullable, true)],
            stmts: vec![Stmt::Return(Some(Expr::synth(
                ExprKind::IfExpr {
                    cond: Box::new(bin(
                        JBinOp::Ne,
                        local_e(0, str_ty.clone()),
                        lit_null(),
                        JType::BOOLEAN,
                    )),
                    then: Box::new(KBlock {
                        stmts: vec![Stmt::Expr(assign_e(
                            local_e(0, str_ty.clone()),
                            None,
                            lit_null(),
                        ))],
                        value: Some(Box::new(local_e(0, str_ty.clone()))),
                    }),
                    else_: Box::new(KBlock::value(lit_str(&w, "a"))),
                },
                str_ty.clone(),
            )))],
        };
        let take_str_m = w.method("Ltest/J;->takeString(Ljava/lang/String;)V");
        let w_nn = World::with_kotlin_sigs(
            p,
            &|m| {
                if m == take_str_m {
                    let mut d = KotlinDecl::default();
                    d.params.push(KotlinSlot {
                        ty: None,
                        nullability: Nullability::NotNull,
                        flexible: false,
                    });
                    Some(d)
                } else {
                    None
                }
            },
            &|_| None,
        );
        let facts_nn = w_nn.facts();
        let scope_void_nn = Scope::new(&facts_nn, j_ty).with_return(&JType::VOID);
        let kblock_mut_call = Body {
            locals: kblock_mut.locals,
            stmts: vec![Stmt::Expr(static_call(
                take_str_m,
                vec![match &kblock_mut.stmts[0] {
                    Stmt::Return(Some(e)) => e.clone(),
                    _ => unreachable!(),
                }],
                JType::VOID,
            ))],
        };
        assert_eq!(
            check_kotlin(&kblock_mut_call, &scope_void_nn)
                .unwrap_err()
                .kind,
            KotlinTypeErrorKind::Nullability
        );

        //    (c) Lambda capturing a local mutated later in body cannot use smart cast.
        let lam_mut_outer = Body {
            locals: vec![klocal(str_ty.clone(), KNull::Nullable, true)],
            stmts: vec![Stmt::If {
                cond: bin(
                    JBinOp::Ne,
                    local_e(0, str_ty.clone()),
                    lit_null(),
                    JType::BOOLEAN,
                ),
                then: vec![
                    Stmt::Expr(Expr::synth(
                        ExprKind::Lambda {
                            params: vec![],
                            typed_params: false,
                            body: LambdaBody::Expr(Box::new(virt_call(
                                local_e(0, str_ty.clone()),
                                str_len,
                                vec![],
                                JType::INT,
                            ))),
                            origin: LambdaOrigin::Impl(w.method("Ltest/J$SamRun;->run()V")),
                        },
                        w.class("Ltest/J$SamRun;"),
                    )),
                    Stmt::Expr(assign_e(local_e(0, str_ty.clone()), None, lit_null())),
                ],
                else_: vec![],
            }],
        };
        assert_eq!(
            check_kotlin(&lam_mut_outer, &scope_void).unwrap_err().kind,
            KotlinTypeErrorKind::Nullability
        );

        //    (d) `is`-check does not widen `String` to `CharSequence`, nor drop first bound in
        //        `x is OpenA && x is OpenB`.
        let take_open_a = w.method("Ltest/J;->takeOpenA(Ltest/J$OpenA;)V");
        let take_open_b = w.method("Ltest/J;->takeOpenB(Ltest/J$OpenB;)V");
        let is_no_widen = Body {
            locals: vec![klocal(str_ty.clone(), KNull::NotNull, false)],
            stmts: vec![Stmt::If {
                cond: Expr::synth(
                    ExprKind::InstanceOf {
                        e: Box::new(local_e(0, str_ty.clone())),
                        ty: cs_ty.clone(),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Expr(static_call(
                    take_str_m,
                    vec![local_e(0, str_ty.clone())],
                    JType::VOID,
                ))],
                else_: vec![],
            }],
        };
        assert_eq!(check_kotlin(&is_no_widen, &scope_void), Ok(()));

        let is_intersect = Body {
            locals: vec![klocal(obj_ty.clone(), KNull::Nullable, true)],
            stmts: vec![Stmt::If {
                cond: bin(
                    JBinOp::CondAnd,
                    Expr::synth(
                        ExprKind::InstanceOf {
                            e: Box::new(local_e(0, obj_ty.clone())),
                            ty: open_a.clone(),
                        },
                        JType::BOOLEAN,
                    ),
                    Expr::synth(
                        ExprKind::InstanceOf {
                            e: Box::new(local_e(0, obj_ty.clone())),
                            ty: open_b.clone(),
                        },
                        JType::BOOLEAN,
                    ),
                    JType::BOOLEAN,
                ),
                then: vec![
                    Stmt::Expr(static_call(
                        take_open_a,
                        vec![local_e(0, obj_ty.clone())],
                        JType::VOID,
                    )),
                    Stmt::Expr(static_call(
                        take_open_b,
                        vec![local_e(0, obj_ty.clone())],
                        JType::VOID,
                    )),
                ],
                else_: vec![],
            }],
        };
        assert_eq!(check_kotlin(&is_intersect, &scope_void), Ok(()));

        // 8. Hoist BEFORE conversions + `Stmt::For::update` expansion.
        let hoist_then_conv = Body {
            locals: vec![
                klocal(JType::LONG, KNull::NotNull, false),
                klocal(JType::INT, KNull::NotNull, false),
            ],
            stmts: vec![Stmt::Return(Some(assign_e(
                local_e(0, JType::LONG),
                None,
                local_e(1, JType::INT),
            )))],
        };
        let fixed_htc = legalise_body_in_unit(&w, JType::LONG, hoist_then_conv);
        assert_eq!(check_kotlin(&fixed_htc, &scope_long), Ok(()));

        let for_byte_update = Body {
            locals: vec![klocal(JType::BYTE, KNull::NotNull, false)],
            stmts: vec![Stmt::For {
                label: None,
                init: vec![Stmt::Declare {
                    local: LocalId(0),
                    init: Some(lit_int(0)),
                }],
                cond: Some(bin(
                    JBinOp::Lt,
                    local_e(0, JType::BYTE),
                    lit_int(10),
                    JType::BOOLEAN,
                )),
                update: vec![assign_e(
                    local_e(0, JType::BYTE),
                    Some(JBinOp::Add),
                    lit_int(1),
                )],
                body: vec![],
            }],
        };
        let fixed_for_byte = legalise_body_in_unit(&w, JType::VOID, for_byte_update);
        assert_eq!(check_kotlin(&fixed_for_byte, &scope_void), Ok(()));

        // 9. Equality legalisation: `Double? == 1.0` sets `NotNull.ty = Prim(Double)`,
        //    reference `Integer? == Long?` is NOT rewritten, `Byte? == int` inserts `!!` first.
        let double_eq = Body {
            locals: vec![klocal(double_box.clone(), KNull::Nullable, true)],
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Eq,
                local_e(0, double_box.clone()),
                Expr::synth(
                    ExprKind::Lit(Literal::Double(1.0_f64.to_bits())),
                    JType::DOUBLE,
                ),
                JType::BOOLEAN,
            )))],
        };
        let fixed_deq = legalise_body_in_unit(&w, JType::BOOLEAN, double_eq);
        assert_eq!(check_kotlin(&fixed_deq, &scope_bool), Ok(()));
        assert!(matches!(
            &fixed_deq.stmts[0],
            Stmt::Return(Some(Expr {
                kind: ExprKind::Binary { l, .. },
                ..
            })) if matches!(l.kind, ExprKind::NotNull(_)) && l.ty == JType::DOUBLE
        ));

        let ref_int_long_eq = Body {
            locals: vec![
                klocal(int_box.clone(), KNull::Nullable, true),
                klocal(long_box.clone(), KNull::Nullable, true),
            ],
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Eq,
                local_e(0, int_box.clone()),
                local_e(1, long_box.clone()),
                JType::BOOLEAN,
            )))],
        };
        let fixed_ril = legalise_body_in_unit(&w, JType::BOOLEAN, ref_int_long_eq);
        // Must NOT wrap `Int?` in `.toLong()`!
        assert!(matches!(
            &fixed_ril.stmts[0],
            Stmt::Return(Some(Expr {
                kind: ExprKind::Binary { l, r, .. },
                ..
            })) if matches!(l.kind, ExprKind::Local(LocalId(0)))
                && matches!(r.kind, ExprKind::Local(LocalId(1)))
        ));

        let byte_box_eq_int = Body {
            locals: vec![
                klocal(byte_box.clone(), KNull::Nullable, true),
                klocal(JType::INT, KNull::NotNull, false),
            ],
            stmts: vec![Stmt::Return(Some(bin(
                JBinOp::Eq,
                local_e(0, byte_box.clone()),
                local_e(1, JType::INT),
                JType::BOOLEAN,
            )))],
        };
        let fixed_bbe = legalise_body_in_unit(&w, JType::BOOLEAN, byte_box_eq_int);
        assert_eq!(check_kotlin(&fixed_bbe, &scope_bool), Ok(()));

        // 10. Increment on platform-nullable local is NOT wrapped in `!!`, and `(x!!)++` is
        //     rejected by `check_kotlin`.
        let inc_not_null = Body {
            locals: vec![klocal(int_box.clone(), KNull::Nullable, true)],
            stmts: vec![Stmt::Expr(un(
                JUnOp::PostInc,
                Expr::synth(
                    ExprKind::NotNull(Box::new(local_e(0, int_box.clone()))),
                    JType::INT,
                ),
                JType::INT,
            ))],
        };
        assert_eq!(
            check_kotlin(&inc_not_null, &scope_void).unwrap_err().kind,
            KotlinTypeErrorKind::Operand
        );
        let mut plat_decl = LocalDecl::var(int_box.clone());
        plat_decl.kotlin = Some(KLocal {
            ty: KType::nullable(int_box.clone()),
            null: KNull::Platform,
            explicit_type: true,
        });
        let plat_inc = Body {
            locals: vec![plat_decl],
            stmts: vec![Stmt::Expr(un(
                JUnOp::PostInc,
                local_e(0, int_box.clone()),
                JType::INT,
            ))],
        };
        let fixed_plat_inc = legalise_body_in_unit(&w, JType::VOID, plat_inc);
        assert!(matches!(
            &fixed_plat_inc.stmts[0],
            Stmt::Expr(Expr {
                kind: ExprKind::Unary { e, .. },
                ..
            }) if matches!(e.kind, ExprKind::Local(LocalId(0)))
        ));

        // 11. `SafeCall(PropertyRead::JavaGetter)` inside class `OpenA` checks `J`, not `OpenA`.
        let get_x = w.method("Ltest/J;->getX()I");
        let safe_java_prop = Body {
            locals: vec![klocal(w.class(J_CLS), KNull::Nullable, true)],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::SafeCall {
                    recv: Box::new(local_e(0, w.class(J_CLS))),
                    call: Box::new(Expr::synth(
                        ExprKind::PropertyRead {
                            recv: None,
                            prop: PropRef::JavaGetter {
                                get: get_x,
                                set: None,
                            },
                        },
                        JType::INT,
                    )),
                },
                int_box.clone(),
            ))],
        };
        let scope_open_a = Scope::new(&facts, open_a_ty).with_return(&JType::VOID);
        assert_eq!(
            check_kotlin(&safe_java_prop, &scope_open_a)
                .unwrap_err()
                .kind,
            KotlinTypeErrorKind::Overload
        );
        // Legalise inside `OpenA`!
        let mut cls_open_a = ClassAst::new(ClassId(1), open_a_ty, AccessFlags(1));
        let mut m_open_a = MethodAst::new(
            w.method("Ltest/J$OpenA;-><init>()V"),
            MethodKind::Instance,
            AccessFlags(1),
            JType::VOID,
        );
        m_open_a.body = safe_java_prop;
        cls_open_a.members.push(MemberAst::Method(m_open_a));
        let mut unit_open_a = UnitAst::new(ClassId(1), vec![cls_open_a]);
        let mut fuel = Fuel::new(100_000);
        let _ = run_legalise_with(&mut unit_open_a, &facts, legalise(), &mut fuel);
        let fixed_safe_prop = match &unit_open_a.classes[0].members[0] {
            MemberAst::Method(m) => &m.body,
            _ => unreachable!(),
        };
        assert_eq!(check_kotlin(fixed_safe_prop, &scope_open_a), Ok(()));

        //    `SafeCall(KCall)` overload check & `KCall` overload casts.
        let inst_pick_str = w.method("Ltest/J;->instPick(Ljava/lang/String;)V");
        let safe_kcall_null = Body {
            locals: vec![klocal(w.class(J_CLS), KNull::Nullable, true)],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::SafeCall {
                    recv: Box::new(local_e(0, w.class(J_CLS))),
                    call: Box::new(Expr::synth(
                        ExprKind::KCall(Box::new(dexrs_ast::KCall {
                            recv: None,
                            target: inst_pick_str,
                            kind: InvokeKind::Virtual,
                            args: vec![dexrs_ast::KArg {
                                param: 0,
                                name: None,
                                value: lit_null(),
                            }],
                            suspend: false,
                            composable: false,
                            default: None,
                        })),
                        JType::VOID,
                    )),
                },
                JType::VOID,
            ))],
        };
        assert_eq!(
            check_kotlin(&safe_kcall_null, &scope_void)
                .unwrap_err()
                .kind,
            KotlinTypeErrorKind::Overload
        );
        let fixed_safe_kcall = legalise_body_in_unit(&w, JType::VOID, safe_kcall_null);
        assert_eq!(check_kotlin(&fixed_safe_kcall, &scope_void), Ok(()));

        // 12. Overload resolution: `J.il(1)` (`int` vs `long`), `J.bi(1)` (`byte` vs `int`),
        //     and `private` rival on another class `J` called from `OpenA`.
        let il_int = w.method("Ltest/J;->il(I)V");
        let bi_int = w.method("Ltest/J;->bi(I)V");
        let priv_ov = w.method("Ltest/J;->privOverload(Ljava/lang/String;)V");
        let lit_overloads = Body {
            locals: vec![],
            stmts: vec![
                Stmt::Expr(static_call(il_int, vec![lit_int(1)], JType::VOID)),
                Stmt::Expr(static_call(bi_int, vec![lit_int(1)], JType::VOID)),
                Stmt::Expr(static_call(priv_ov, vec![lit_str(&w, "hi")], JType::VOID)),
            ],
        };
        assert_eq!(check_kotlin(&lit_overloads, &scope_open_a), Ok(()));

        // 13. `SafeCall` on non-null receiver ALWAYS has nullable type (`Int?`).
        let safe_nn_recv = Expr::synth(
            ExprKind::SafeCall {
                recv: Box::new(lit_str(&w, "hi")),
                call: Box::new(Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(str_len),
                        kind: InvokeKind::Virtual,
                        type_args: vec![],
                        args: vec![],
                    },
                    JType::INT,
                )),
            },
            int_box.clone(),
        );
        assert!(kotlin_type(&safe_nn_recv, &scope_void).nullable);
        let safe_nn_ret = Body {
            locals: vec![],
            stmts: vec![Stmt::Return(Some(safe_nn_recv))],
        };
        assert_eq!(
            check_kotlin(&safe_nn_ret, &scope_int).unwrap_err().kind,
            KotlinTypeErrorKind::Nullability
        );

        // 14. Cross-unit Kotlin extension function `KCall` drops receiver slot 0.
        let ext_m = w.method("Ltest/J;->extTarget(Ljava/lang/String;I)V");
        let w_ext = World::with_kotlin_sigs(
            p,
            &|m| {
                if m == ext_m {
                    Some(KotlinDecl {
                        params: vec![
                            KotlinSlot {
                                ty: None,
                                nullability: Nullability::NotNull,
                                flexible: false,
                            },
                            KotlinSlot {
                                ty: None,
                                nullability: Nullability::NotNull,
                                flexible: false,
                            },
                        ],
                        ret: KotlinSlot::default(),
                        receiver: Some(KotlinSlot {
                            ty: None,
                            nullability: Nullability::NotNull,
                            flexible: false,
                        }),
                        fields: vec![],
                    })
                } else {
                    None
                }
            },
            &|_| None,
        );
        let facts_ext = w_ext.facts();
        let scope_ext = Scope::new(&facts_ext, j_ty).with_return(&JType::VOID);
        let ext_kcall = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::KCall(Box::new(dexrs_ast::KCall {
                    recv: Some(lit_str(&w_ext, "recv")),
                    target: ext_m,
                    kind: InvokeKind::Static,
                    args: vec![dexrs_ast::KArg {
                        param: 0,
                        name: None,
                        value: lit_int(42),
                    }],
                    suspend: false,
                    composable: false,
                    default: None,
                })),
                JType::VOID,
            ))],
        };
        assert_eq!(check_kotlin(&ext_kcall, &scope_ext), Ok(()));

        // 15. `ExprKind::Range` rejects `Char..Int`, `Int..Int step Long`, `Long..Long step Int`.
        let bad_char_int_range = Expr::synth(
            ExprKind::Range {
                from: Box::new(lit_char(b'a' as u16)),
                to: Box::new(lit_int(10)),
                kind: RangeKind::Closed,
                step: None,
            },
            obj_ty.clone(),
        );
        assert_eq!(
            check_kotlin_expr(&bad_char_int_range, None, &scope_void)
                .unwrap_err()
                .kind,
            KotlinTypeErrorKind::Operand
        );
        let bad_step_long = Expr::synth(
            ExprKind::Range {
                from: Box::new(lit_int(1)),
                to: Box::new(lit_int(10)),
                kind: RangeKind::Closed,
                step: Some(Box::new(lit_long(2))),
            },
            obj_ty.clone(),
        );
        assert_eq!(
            check_kotlin_expr(&bad_step_long, None, &scope_void)
                .unwrap_err()
                .kind,
            KotlinTypeErrorKind::Operand
        );
        let bad_step_int_on_long = Body {
            locals: vec![klocal(JType::INT, KNull::NotNull, false)],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::Range {
                    from: Box::new(lit_long(1)),
                    to: Box::new(lit_long(10)),
                    kind: RangeKind::Closed,
                    step: Some(Box::new(local_e(0, JType::INT))),
                },
                obj_ty.clone(),
            ))],
        };
        assert_eq!(
            check_kotlin(&bad_step_int_on_long, &scope_void)
                .unwrap_err()
                .kind,
            KotlinTypeErrorKind::Operand
        );

        // 16. `ExprKind::New` on `java.lang.Integer` fits `Int`.
        let new_int_expr = Expr::synth(
            ExprKind::New {
                outer: None,
                ty: int_box.clone(),
                ctor: None,
                args: vec![lit_int(7)],
                body: None,
            },
            int_box.clone(),
        );
        assert_eq!(
            check_kotlin_expr(
                &new_int_expr,
                Some(&KType::not_null(JType::INT)),
                &scope_void
            ),
            Ok(())
        );

        // 17. `legalise_class` covers `KInit::Block`, `primary.delegation`, `KParam::default`,
        //     and enum constant arguments.
        let mut kcls = dexrs_ast::KotlinClassDecl::new(dexrs_ast::KClassKind::Class);
        kcls.locals.push(klocal(JType::INT, KNull::NotNull, false));
        kcls.primary = Some(dexrs_ast::PrimaryCtor {
            ctor: w.method("Ltest/J;-><init>()V"),
            visibility: dexrs_ast::KVisibility::Public,
            params: vec![dexrs_ast::KParam {
                local: LocalId(0),
                name: "x".into(),
                ty: KType::not_null(JType::LONG),
                default: Some(local_e(0, JType::INT)),
                vararg: false,
            }],
            property: vec![None],
            delegation: Some(vec![static_call(
                w.method("Ltest/J;->takeLong(J)V"),
                vec![local_e(0, JType::INT)],
                JType::VOID,
            )]),
            jvm: Vec::new(),
        });
        kcls.init_order
            .push(dexrs_ast::KInit::Block(vec![Stmt::Expr(static_call(
                w.method("Ltest/J;->takeLong(J)V"),
                vec![local_e(0, JType::INT)],
                JType::VOID,
            ))]));
        let mut cls = ClassAst::new(ClassId(0), j_ty, AccessFlags(1));
        cls.kotlin = Some(Box::new(kcls));
        cls.named_enum_constants.push((
            0,
            dexrs_ast::JEnumConstantNamed {
                name: "A".into(),
                args: vec![local_e(0, JType::INT)],
                body: None,
                locals: vec![klocal(JType::INT, KNull::NotNull, false)],
                annotations: vec![],
                comments: vec![],
            },
        ));
        let mut unit = UnitAst::new(ClassId(0), vec![cls]);
        let mut fuel = Fuel::new(100_000);
        let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);
        let kcls_after = unit.classes[0].kotlin.as_deref().unwrap();
        let def_after = kcls_after.primary.as_ref().unwrap().params[0]
            .default
            .as_ref()
            .unwrap();
        assert!(matches!(
            def_after.kind,
            ExprKind::Cast {
                ty: JType::Prim(Prim::Long),
                ..
            }
        ));
        let del_after = &kcls_after
            .primary
            .as_ref()
            .unwrap()
            .delegation
            .as_ref()
            .unwrap()[0];
        assert!(matches!(
            &del_after.kind,
            ExprKind::Call { args, .. } if matches!(args[0].kind, ExprKind::Cast { ty: JType::Prim(Prim::Long), .. })
        ));
        assert!(matches!(
            &kcls_after.init_order[0],
            dexrs_ast::KInit::Block(stmts) if matches!(
                &stmts[0],
                Stmt::Expr(Expr { kind: ExprKind::Call { args, .. }, .. })
                    if matches!(args[0].kind, ExprKind::Cast { ty: JType::Prim(Prim::Long), .. })
            )
        ));
        let _ = scope_str;
    });
}

// ============================================================================================
// 11. Adversarial robustness, stack-safety, fuel-budget and ABA-memo regression tests
// ============================================================================================

#[test]
fn robustness_adversarial_and_budget_fixes() {
    with_j_program(|p| {
        let w = World::new(p);
        let facts = w.facts();
        let j_ty = w.ty(J_CLS);
        let str_ty = w.class("Ljava/lang/String;");
        let obj_ty = w.class("Ljava/lang/Object;");
        let scope_void = Scope::new(&facts, j_ty).with_return(&JType::VOID);

        // 1. Sequential KCalls must NOT poison Cx::memo via freed temporary Vec<Expr> addresses.
        let h_int = w.method("Ltest/J;->h(I)V");
        let pick_str = w.method("Ltest/J;->pick(Ljava/lang/String;)V");
        let seq_kcalls = Body {
            locals: vec![],
            stmts: vec![
                Stmt::Expr(Expr::synth(
                    ExprKind::KCall(Box::new(dexrs_ast::KCall {
                        recv: None,
                        target: h_int,
                        kind: InvokeKind::Static,
                        args: vec![dexrs_ast::KArg {
                            param: 0,
                            name: None,
                            value: lit_int(1),
                        }],
                        suspend: false,
                        composable: false,
                        default: None,
                    })),
                    JType::VOID,
                )),
                Stmt::Expr(Expr::synth(
                    ExprKind::KCall(Box::new(dexrs_ast::KCall {
                        recv: None,
                        target: pick_str,
                        kind: InvokeKind::Static,
                        args: vec![dexrs_ast::KArg {
                            param: 0,
                            name: None,
                            value: lit_str(&w, "hi"),
                        }],
                        suspend: false,
                        composable: false,
                        default: None,
                    })),
                    JType::VOID,
                )),
            ],
        };
        assert_eq!(check_kotlin(&seq_kcalls, &scope_void), Ok(()));

        // 2. Fuel sweep on an overloaded call must NEVER return a false `Overload` error
        //    (only `Budget` or `Ok(())`), and a `TypeVar` argument must pass as undecided.
        let pick_call = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(static_call(
                pick_str,
                vec![lit_str(&w, "hi")],
                JType::VOID,
            ))],
        };
        for f in 0..=80 {
            let mut fuel = Fuel::new(f);
            match check_kotlin_with_fuel(&pick_call, &scope_void, &mut fuel) {
                Ok(()) => {}
                Err(e) => assert_eq!(
                    e.kind,
                    KotlinTypeErrorKind::Budget,
                    "fuel={f} produced unexpected error {e:?}"
                ),
            }
        }
        let typevar_ty = JType::TypeVar {
            owner: dexrs_ast::JTypeVarOwner::Class(j_ty),
            index: 0,
            name: "T".into(),
        };
        let typevar_call = Body {
            locals: vec![klocal(typevar_ty.clone(), KNull::NotNull, false)],
            stmts: vec![Stmt::Expr(static_call(
                pick_str,
                vec![local_e(0, typevar_ty)],
                JType::VOID,
            ))],
        };
        assert_eq!(check_kotlin(&typevar_call, &scope_void), Ok(()));

        // 3. Deep nesting of `Run`, `Labeled`, `Cast`, `Array` and hostile `ExternCall`
        //    descriptors must NEVER overflow the stack (unwind iteratively so Rust's recursive
        //    Drop doesn't overflow the 2 MiB debug test-thread stack).
        let mut deep_run = Expr::synth(
            ExprKind::Run(Box::new(KBlock::stmts(vec![Stmt::Return(None)]))),
            JType::VOID,
        );
        for _ in 0..4_000 {
            deep_run = Expr::synth(
                ExprKind::Run(Box::new(KBlock::stmts(vec![Stmt::Expr(deep_run)]))),
                JType::VOID,
            );
        }
        let mut run_body = Body {
            locals: vec![],
            stmts: vec![Stmt::If {
                cond: lit_bool(true),
                then: vec![Stmt::Expr(deep_run)],
                else_: vec![],
            }],
        };
        let _ = check_kotlin(&run_body, &scope_void);
        if let Some(Stmt::If { mut then, .. }) = run_body.stmts.pop() {
            if let Some(Stmt::Expr(mut cur)) = then.pop() {
                while let ExprKind::Run(mut b) = cur.kind {
                    if let Some(Stmt::Expr(next)) = b.stmts.pop() {
                        cur = next;
                    } else {
                        break;
                    }
                }
            }
        }

        let mut deep_lbl = Stmt::Return(None);
        for i in 0..4_000 {
            deep_lbl = Stmt::Labeled {
                label: dexrs_ast::LabelId(i),
                stmt: Box::new(deep_lbl),
            };
        }
        let lbl_body = Body {
            locals: vec![],
            stmts: vec![deep_lbl],
        };
        let mut lbl_unit = make_unit_with_body(&w, JType::VOID, lbl_body);
        let mut lbl_fuel = Fuel::unlimited();
        let _ = legalise().run(&mut lbl_unit, &facts, &mut lbl_fuel);
        if let MemberAst::Method(mut m) = lbl_unit.classes.pop().unwrap().members.pop().unwrap() {
            if let Some(mut cur) = m.body.stmts.pop() {
                while let Stmt::Labeled { stmt, .. } = cur {
                    cur = *stmt;
                }
            }
        }

        let mut deep_cast = lit_str(&w, "hi");
        for _ in 0..10_000 {
            deep_cast = cast_e(deep_cast, obj_ty.clone());
        }
        assert!(!cast_prints_non_null(&deep_cast));
        while let ExprKind::Cast { e, .. } = deep_cast.kind {
            deep_cast = *e;
        }

        let hostile_desc = format!("({}I)V", "[".repeat(50_000));
        let hostile_ext = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::ExternCall {
                    class: j_ty,
                    recv: None,
                    kind: InvokeKind::Static,
                    name: "f".into(),
                    descriptor: hostile_desc.into(),
                    type_args: vec![],
                    args: vec![lit_int(1)],
                },
                JType::VOID,
            ))],
        };
        assert_eq!(check_kotlin(&hostile_ext, &scope_void), Ok(()));
        let _ = legalise_body_in_unit(&w, JType::VOID, hostile_ext);

        // 4. `legalise` under tiny fuel must NOT run `hoist_assignments` after fuel runs out,
        //    and large `ArrayLit` ending with an `Assign` runs in linear time.
        let mut elems: Vec<Expr> = (0..4_000).map(lit_int).collect();
        elems.push(assign_e(local_e(0, JType::INT), None, lit_int(1)));
        let big_arr_body = Body {
            locals: vec![LocalDecl::var(JType::INT)],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::ArrayLit(elems),
                JType::array_of(JType::INT),
            ))],
        };
        let mut cls = ClassAst::new(ClassId(0), j_ty, AccessFlags(1));
        let mut m = MethodAst::new(h_int, MethodKind::Static, AccessFlags(9), JType::VOID);
        m.body = big_arr_body.clone();
        cls.members.push(MemberAst::Method(m));
        let mut unit_tiny = UnitAst::new(ClassId(0), vec![cls]);
        let mut tiny_fuel = Fuel::new(2);
        let changed = legalise().run(&mut unit_tiny, &facts, &mut tiny_fuel);
        assert_eq!(tiny_fuel.remaining(), 0);
        assert!(!changed);

        // With ample fuel, hoisting completes cleanly in linear time.
        let fixed_big = legalise_body_in_unit(&w, JType::VOID, big_arr_body);
        assert_eq!(check_kotlin(&fixed_big, &scope_void), Ok(()));
        assert_eq!(fixed_big.stmts.len(), 2);

        // 5. Additional AST node coverage: `While` smart-cast invalidation, `TryExpr`, `ForIn`,
        //    `Switch`.
        let str_len = w.method("Ljava/lang/String;->length()I");
        let while_inval = Body {
            locals: vec![
                klocal(str_ty.clone(), KNull::Nullable, true),
                klocal(JType::BOOLEAN, KNull::NotNull, false),
            ],
            stmts: vec![
                Stmt::If {
                    cond: bin(
                        JBinOp::Eq,
                        local_e(0, str_ty.clone()),
                        lit_null(),
                        JType::BOOLEAN,
                    ),
                    then: vec![Stmt::Return(None)],
                    else_: vec![],
                },
                Stmt::While {
                    label: None,
                    cond: local_e(1, JType::BOOLEAN),
                    body: vec![
                        Stmt::Expr(virt_call(
                            local_e(0, str_ty.clone()),
                            str_len,
                            vec![],
                            JType::INT,
                        )),
                        Stmt::Expr(assign_e(local_e(0, str_ty.clone()), None, lit_null())),
                    ],
                },
            ],
        };
        assert_eq!(
            check_kotlin(&while_inval, &scope_void).unwrap_err().kind,
            KotlinTypeErrorKind::Nullability
        );
    });
}

#[test]
fn assignments_smart_cast_and_decide_a_local_s_declared_type() {
    with_j_program(|p| {
        let w = World::new(p);
        let facts = w.facts();
        let str_ty = w.class("Ljava/lang/String;");
        let str_len = w.method("Ljava/lang/String;->length()I");
        let scope_int = Scope::new(&facts, w.ty(J_CLS)).with_return(&JType::INT);
        let x = || local_e(0, str_ty.clone());
        let is_null = || bin(JBinOp::Eq, x(), lit_null(), JType::BOOLEAN);
        let length = || Stmt::Return(Some(virt_call(x(), str_len, vec![], JType::INT)));
        let set = |v: Expr| Stmt::Expr(assign_e(x(), None, v));

        // `if (x == null) { x = "a" }; return x.length`: kotlinc merges both smart casts.
        let guarded = |then: Vec<Stmt>| Body {
            locals: vec![klocal(str_ty.clone(), KNull::Nullable, true)],
            stmts: vec![
                Stmt::If {
                    cond: is_null(),
                    then,
                    else_: vec![],
                },
                length(),
            ],
        };
        assert_eq!(
            check_kotlin(&guarded(vec![set(lit_str(&w, "a"))]), &scope_int),
            Ok(())
        );
        assert_eq!(
            check_kotlin(&guarded(vec![set(lit_null())]), &scope_int)
                .unwrap_err()
                .kind,
            KotlinTypeErrorKind::Nullability
        );

        // `var x = "a"; if (..) { x = null }; return x.length`: `var x: String? = "a"`, and the
        // dereference takes a `!!`.
        let reset = Body {
            locals: vec![
                klocal(str_ty.clone(), KNull::Nullable, false),
                klocal(JType::BOOLEAN, KNull::NotNull, true),
            ],
            stmts: vec![
                Stmt::Declare {
                    local: LocalId(0),
                    init: Some(lit_str(&w, "a")),
                },
                Stmt::If {
                    cond: local_e(1, JType::BOOLEAN),
                    then: vec![set(lit_null())],
                    else_: vec![],
                },
                length(),
            ],
        };
        let fixed = legalise_body_in_unit(&w, JType::INT, reset);
        let kotlin = fixed.locals[0].kotlin.as_ref().unwrap();
        assert!(kotlin.explicit_type && kotlin.ty.nullable, "{kotlin:?}");
        assert_eq!(check_kotlin(&fixed, &scope_int), Ok(()));

        // `var n = 0.toByte()` of an `int` variable that is assigned later is an `Int`.
        let narrow = Expr::synth(
            ExprKind::Cast {
                ty: JType::Prim(Prim::Byte),
                e: Box::new(lit_int(0)),
            },
            JType::Prim(Prim::Byte),
        );
        let n = || local_e(0, JType::INT);
        let sum = Body {
            locals: vec![klocal(JType::INT, KNull::NotNull, false)],
            stmts: vec![
                Stmt::Declare {
                    local: LocalId(0),
                    init: Some(narrow),
                },
                Stmt::Expr(assign_e(n(), Some(JBinOp::Add), lit_int(1000))),
                Stmt::Return(Some(n())),
            ],
        };
        let fixed = legalise_body_in_unit(&w, JType::INT, sum);
        assert!(
            matches!(&fixed.stmts[0], Stmt::Declare { init: Some(e), .. } if e.ty == JType::INT),
            "{:?}",
            fixed.stmts[0]
        );
        assert!(
            !format!("{:?}", fixed.stmts[1]).contains("Prim(Byte)"),
            "{:?}",
            fixed.stmts[1]
        );

        // `throw null` is `throw null!!`.
        let thrown = Body {
            locals: vec![],
            stmts: vec![Stmt::Throw(lit_null())],
        };
        assert!(check_kotlin(&thrown, &scope_int).is_err());
        let fixed = legalise_body_in_unit(&w, JType::INT, thrown);
        assert_eq!(check_kotlin(&fixed, &scope_int), Ok(()));
    });
}
