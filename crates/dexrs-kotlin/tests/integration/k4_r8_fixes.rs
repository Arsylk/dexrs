//! Regression tests for the reviewed `k4r8` findings (`docs/KOTLIN.md` §4.15, R8 inversions):
//! evaluation order and effect preservation in `OUTLINE`, outline cascades and depth, member
//! visibility, `ENUM_UNBOXING`'s use whitelist, switch fallthrough, budget exhaustion and
//! utility classification, `INLINED_ACCESSOR`'s protected receivers and cross-unit folds, and
//! `MERGED_CONTINUATION` after §4.6's `when on Int`.
//!
//! Fixtures: `tests/data/k4_r8_fixes/fixes.dex` (smali under `src/`), `accessor_fix.dex`
//! (`acc/AccessorFix.kt`, `kotlinc` + `d8 --no-desugaring`), plus the `k4_r8` and corpus DEX
//! files.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stderr,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "integration tests assert directly on AST and plan outputs"
)]

use super::common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use dexrs_ast::{
    AliasTable, Body, Case, CaseLabel, ClassAst, ConcatMode, Expr, ExprKind, GroupId, JBinOp,
    JParam, JType, JvmDefaultMode, KBlock, KClassKind, KLog, KModifiers, KParam, KType,
    KotlinClassDecl, KotlinFunDecl, KotlinUnit, Literal, LocalDecl, LocalId, MemberAst, MethodAst,
    MethodKind, NameEnv, PrintContext, PrintOptions, Stmt, UnitAst, WhenArm, WhenCond, WhenExpr,
    WhenOrigin, WhenSubject, print_kotlin, verify_kotlin_method,
};
use dexrs_idioms::{Pass, Plan, PlanParts, UnitFacts, UnitId, UnitParts, walk};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget, Op};
use dexrs_kotlin::{KotlinBudgets, KotlinOptions, KotlinPlanned, languages, passes, plan};
use dexrs_model::{AccessFlags, ClassId, FieldId, MethodId, Program, TypeId};
use dexrs_types::UnitSignatures;

use common::plan_util;

const R8_PASSES: [&str; 4] = [
    "merged continuation",
    "outline",
    "enum unboxing",
    "inlined accessor",
];

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

fn pass_by_name(name: &str) -> &'static dyn Pass {
    passes()
        .iter()
        .find(|r| r.name() == name)
        .unwrap_or_else(|| panic!("missing Kotlin pass `{name}`"))
        .pass()
}

fn opts() -> KotlinOptions {
    KotlinOptions {
        compose_plain: false,
        libraries: Vec::new(),
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    }
}

fn planned_from(program: &Program<'_>, base_plan: Plan) -> (Plan, Arc<KotlinPlanned>) {
    let o = opts();
    let mut fuel = Fuel::new(o.budgets.plan);
    let lift = |m| plan_util::lift_method(program, m);
    let kp = plan(program, &o, &lift, &mut fuel);
    let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);
    let planned = Arc::new(KotlinPlanned {
        program: kp,
        units: ku,
    });
    let full = base_plan.with_kotlin(Arc::clone(&planned) as Arc<dyn dexrs_idioms::KotlinPlan>);
    (full, planned)
}

fn with_planned(path: &Path, f: impl FnOnce(&Program<'_>, &Plan, &KotlinPlanned)) {
    plan_util::with_program(path, |program| {
        let (full, planned) = planned_from(program, plan_util::build_units(program));
        f(program, &full, &planned);
    });
}

fn run_pass(
    program: &Program<'_>,
    full_plan: &Plan,
    unit_id: UnitId,
    unit: &mut UnitAst,
    pass_name: &str,
    fuel: u64,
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
    let mut fuel = Fuel::new(fuel);
    pass_by_name(pass_name).run(unit, &facts, &mut fuel)
}

fn class(program: &Program<'_>, desc: &str) -> (ClassId, TypeId) {
    let ty = program.symbols().lookup_type(desc).unwrap();
    (program.class_id(ty).unwrap(), ty)
}

fn method(program: &Program<'_>, desc: &str) -> MethodId {
    program
        .symbols()
        .lookup_method_desc(desc)
        .unwrap_or_else(|| panic!("method {desc} not found"))
}

fn field(program: &Program<'_>, class_desc: &str, name: &str) -> FieldId {
    let s = program.symbols();
    let ty = s.lookup_type(class_desc).unwrap();
    let def = program
        .get_class_by_id(program.class_id(ty).unwrap())
        .unwrap();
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

fn obj_ty(program: &Program<'_>, desc: &str) -> JType {
    JType::class(program.symbols().lookup_type(desc).unwrap())
}

fn unit_of(top: ClassId, classes: Vec<ClassAst>) -> UnitAst {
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

fn static_method(id: MethodId, ret: JType, params: &[LocalId], body: Body) -> MethodAst {
    let mut m = MethodAst::new(
        id,
        MethodKind::Static,
        AccessFlags::PUBLIC | AccessFlags::STATIC,
        ret,
    );
    m.params = params
        .iter()
        .map(|&local| JParam {
            local,
            annotations: Vec::new(),
        })
        .collect();
    m.body = body;
    m
}

/// A one-method unit for `cid`.
fn one_method_unit(program: &Program<'_>, cid: ClassId, m: MethodAst) -> UnitAst {
    let def = program.get_class_by_id(cid).unwrap();
    let mut cls = ClassAst::new(cid, def.ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
    cls.kotlin = Some(Box::new(KotlinClassDecl::new(KClassKind::Object)));
    cls.members.push(MemberAst::Method(m));
    unit_of(cid, vec![cls])
}

fn scall(m: MethodId, ret: JType, args: Vec<Expr>) -> Expr {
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
}

fn vcall(recv: Expr, m: MethodId, ret: JType, args: Vec<Expr>) -> Expr {
    Expr::synth(
        ExprKind::Call {
            recv: Some(Box::new(recv)),
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Virtual,
            type_args: Vec::new(),
            args,
        },
        ret,
    )
}

fn int(k: i32) -> Expr {
    Expr::lit(Literal::Int(k), JType::INT)
}

fn method_ast(unit: &UnitAst, m: MethodId) -> &MethodAst {
    unit.method(m).unwrap().1
}

fn refused(m: &MethodAst, pass: &str, why: &str) -> bool {
    m.kotlin_log
        .iter()
        .any(|(p, k)| *p == pass && matches!(k, KLog::Refused(r) if r.contains(why)))
}

/// Every call to `target` in `stmts`, in pre-order.
fn calls_to(stmts: &[Stmt], target: MethodId) -> Vec<&Expr> {
    let mut out = Vec::new();
    let _ = walk::for_each_expr(stmts, &mut |e| {
        if matches!(&e.kind, ExprKind::Call { target: InvokeTarget::Method(m), .. } if *m == target)
        {
            out.push(e);
        }
    });
    out
}

fn recv_local(e: &Expr) -> Option<LocalId> {
    match &e.kind {
        ExprKind::Call { recv: Some(r), .. } => walk::as_local(r),
        _ => None,
    }
}

// ============================================================================
// OUTLINE
// ============================================================================

struct OutlineFx {
    caller: ClassId,
    caller_m: MethodId,
    uid: UnitId,
    obj: JType,
    sb: JType,
    hash: MethodId,
    append: MethodId,
}

fn outline_fx(program: &Program<'_>, plan: &Plan) -> OutlineFx {
    let (caller, _) = class(program, "Lfx/other/CallerX;");
    OutlineFx {
        caller,
        caller_m: method(
            program,
            "Lfx/other/CallerX;->all(Ljava/lang/Object;Ljava/lang/StringBuilder;Lfx/fix/Sub;)V",
        ),
        uid: plan.unit_of(caller).unwrap(),
        obj: obj_ty(program, "Ljava/lang/Object;"),
        sb: obj_ty(program, "Ljava/lang/StringBuilder;"),
        hash: method(program, "Ljava/lang/Object;->hashCode()I"),
        append: method(
            program,
            "Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;",
        ),
    }
}

fn o1(program: &Program<'_>, sig: &str) -> MethodId {
    method(
        program,
        &format!("Lfx/fix/O1$$ExternalSyntheticOutline0;->{sig}"),
    )
}

#[test]
fn outline_refuses_cascading_outlines_and_never_grows() {
    with_planned(&data("k4_r8_fixes/fixes.dex"), |program, plan, _| {
        let fx = outline_fx(program, plan);
        let a = o1(program, "a(I)V");
        let mut body = Body::new();
        let p = body.add_local(LocalDecl::param(JType::INT)).unwrap();
        body.stmts = vec![Stmt::Expr(scall(
            a,
            JType::VOID,
            vec![Expr::local(p, JType::INT)],
        ))];
        let original = body.stmts.clone();
        let mut unit = one_method_unit(
            program,
            fx.caller,
            static_method(fx.caller_m, JType::VOID, &[p], body),
        );
        // Mutually recursive outline classes: inlining would grow the caller 2x per round.
        for _ in 0..8 {
            assert!(!run_pass(
                program, plan, fx.uid, &mut unit, "outline", 2_000_000
            ));
        }
        let m = method_ast(&unit, fx.caller_m);
        assert_eq!(m.body.stmts, original);
        assert!(
            refused(m, "outline", "outline calls another outline"),
            "{:?}",
            m.kotlin_log
        );
    });
}

#[test]
fn outline_hoists_argument_read_only_by_the_terminator() {
    with_planned(&data("k4_r8_fixes/fixes.dex"), |program, plan, _| {
        let fx = outline_fx(program, plan);
        let ret = o1(
            program,
            "ret(Ljava/lang/Object;Ljava/lang/StringBuilder;)Ljava/lang/Object;",
        );
        let mut body = Body::new();
        let sb = body.add_local(LocalDecl::param(fx.sb.clone())).unwrap();
        let r = body.add_local(LocalDecl::var(fx.obj.clone())).unwrap();
        // `val r = O.ret(sb.hashCode-ish effect, sb)`: the argument must run before `append`.
        let effect_arg = vcall(
            Expr::local(sb, fx.sb.clone()),
            fx.hash,
            fx.obj.clone(),
            vec![],
        );
        body.stmts = vec![Stmt::Declare {
            local: r,
            init: Some(scall(
                ret,
                fx.obj.clone(),
                vec![effect_arg, Expr::local(sb, fx.sb.clone())],
            )),
        }];
        let mut unit = one_method_unit(
            program,
            fx.caller,
            static_method(fx.caller_m, JType::VOID, &[sb], body),
        );
        assert!(run_pass(
            program, plan, fx.uid, &mut unit, "outline", 2_000_000
        ));
        let stmts = &method_ast(&unit, fx.caller_m).body.stmts;
        let first_hash = stmts
            .iter()
            .position(|s| !calls_to(std::slice::from_ref(s), fx.hash).is_empty())
            .expect("argument kept");
        let first_append = stmts
            .iter()
            .position(|s| !calls_to(std::slice::from_ref(s), fx.append).is_empty())
            .expect("append inlined");
        assert!(
            first_hash < first_append,
            "argument evaluated after the outline's effect: {stmts:#?}"
        );
    });
}

#[test]
fn outline_keeps_effect_order_and_dead_effects() {
    with_planned(&data("k4_r8_fixes/fixes.dex"), |program, plan, _| {
        let fx = outline_fx(program, plan);
        let order = o1(program, "order(Ljava/lang/Object;Ljava/lang/Object;)I");
        let dead = o1(program, "dead(Ljava/lang/Object;)I");
        let mut body = Body::new();
        let a = body.add_local(LocalDecl::param(fx.obj.clone())).unwrap();
        let b = body.add_local(LocalDecl::param(fx.obj.clone())).unwrap();
        let r = body.add_local(LocalDecl::var(JType::INT)).unwrap();
        let d = body.add_local(LocalDecl::var(JType::INT)).unwrap();
        let la = Expr::local(a, fx.obj.clone());
        let lb = Expr::local(b, fx.obj.clone());
        body.stmts = vec![
            Stmt::Declare {
                local: r,
                init: Some(scall(order, JType::INT, vec![la.clone(), lb])),
            },
            Stmt::Declare {
                local: d,
                init: Some(scall(dead, JType::INT, vec![la])),
            },
        ];
        let mut unit = one_method_unit(
            program,
            fx.caller,
            static_method(fx.caller_m, JType::VOID, &[a, b], body),
        );
        assert!(run_pass(
            program, plan, fx.uid, &mut unit, "outline", 2_000_000
        ));
        let m = method_ast(&unit, fx.caller_m);
        let hashes = calls_to(&m.body.stmts, fx.hash);
        let order_of: Vec<Option<LocalId>> = hashes.iter().map(|e| recv_local(e)).collect();
        // `a.hashCode()` (order), `b.hashCode()` (order), `a.hashCode()` (dead, not dropped).
        assert_eq!(
            order_of,
            vec![Some(a), Some(b), Some(a)],
            "{:#?}",
            m.body.stmts
        );
        verify_kotlin_method(
            unit.method(fx.caller_m).unwrap().0,
            m,
            Some(program.symbols()),
        )
        .expect("inlined body verifies");
    });
}

#[test]
fn outline_statement_position_keeps_the_discarded_value() {
    with_planned(&data("k4_r8_fixes/fixes.dex"), |program, plan, _| {
        let fx = outline_fx(program, plan);
        let sum = o1(program, "sum(Ljava/lang/Object;Ljava/lang/Object;)I");
        let mut body = Body::new();
        let a = body.add_local(LocalDecl::param(fx.obj.clone())).unwrap();
        let b = body.add_local(LocalDecl::param(fx.obj.clone())).unwrap();
        body.stmts = vec![Stmt::Expr(scall(
            sum,
            JType::INT,
            vec![
                Expr::local(a, fx.obj.clone()),
                Expr::local(b, fx.obj.clone()),
            ],
        ))];
        let mut unit = one_method_unit(
            program,
            fx.caller,
            static_method(fx.caller_m, JType::VOID, &[a, b], body),
        );
        assert!(run_pass(
            program, plan, fx.uid, &mut unit, "outline", 2_000_000
        ));
        let m = method_ast(&unit, fx.caller_m);
        assert_eq!(
            calls_to(&m.body.stmts, fx.hash).len(),
            2,
            "both calls must survive: {:#?}",
            m.body.stmts
        );
    });
}

#[test]
fn outline_refuses_throw_into_declaration_and_rolls_back_locals() {
    with_planned(&data("k4_r8_fixes/fixes.dex"), |program, plan, _| {
        let fx = outline_fx(program, plan);
        let throwval = o1(program, "throwval(Ljava/lang/String;)Ljava/lang/Object;");
        let str_ty = obj_ty(program, "Ljava/lang/String;");
        let mut body = Body::new();
        let msg = body.add_local(LocalDecl::param(str_ty.clone())).unwrap();
        let x = body.add_local(LocalDecl::var(fx.obj.clone())).unwrap();
        body.stmts = vec![
            Stmt::Declare {
                local: x,
                init: Some(scall(
                    throwval,
                    fx.obj.clone(),
                    vec![Expr::local(msg, str_ty)],
                )),
            },
            Stmt::Expr(vcall(
                Expr::local(x, fx.obj.clone()),
                fx.hash,
                JType::INT,
                vec![],
            )),
        ];
        let original = body.stmts.clone();
        let n_locals = body.locals.len();
        let mut unit = one_method_unit(
            program,
            fx.caller,
            static_method(fx.caller_m, JType::VOID, &[msg], body),
        );
        for _ in 0..3 {
            assert!(!run_pass(
                program, plan, fx.uid, &mut unit, "outline", 2_000_000
            ));
        }
        let m = method_ast(&unit, fx.caller_m);
        assert_eq!(m.body.stmts, original);
        assert_eq!(m.body.locals.len(), n_locals, "temporaries leaked");
        assert!(refused(m, "outline", "throwing outline in declaration"));
    });
}

#[test]
fn outline_types_boolean_temporaries_as_boolean() {
    with_planned(&data("k4_r8_fixes/fixes.dex"), |program, plan, _| {
        let fx = outline_fx(program, plan);
        let bools = o1(program, "bools(ZZ)Z");
        let mut body = Body::new();
        let p = body.add_local(LocalDecl::param(JType::BOOLEAN)).unwrap();
        let q = body.add_local(LocalDecl::param(JType::BOOLEAN)).unwrap();
        let r = body.add_local(LocalDecl::var(JType::BOOLEAN)).unwrap();
        body.stmts = vec![Stmt::Declare {
            local: r,
            init: Some(scall(
                bools,
                JType::BOOLEAN,
                vec![
                    Expr::local(p, JType::BOOLEAN),
                    Expr::local(q, JType::BOOLEAN),
                ],
            )),
        }];
        let n_locals = body.locals.len();
        let mut unit = one_method_unit(
            program,
            fx.caller,
            static_method(fx.caller_m, JType::VOID, &[p, q], body),
        );
        assert!(run_pass(
            program, plan, fx.uid, &mut unit, "outline", 2_000_000
        ));
        let m = method_ast(&unit, fx.caller_m);
        let temps = &m.body.locals[n_locals..];
        assert!(!temps.is_empty(), "the reused `p & q` needs a temporary");
        for t in temps {
            assert_eq!(t.ty, JType::BOOLEAN);
        }
    });
}

#[test]
fn outline_refuses_inherited_package_private_member() {
    with_planned(&data("k4_r8_fixes/fixes.dex"), |program, plan, _| {
        let fx = outline_fx(program, plan);
        let inh = o1(program, "inh(Lfx/fix/Sub;)I");
        let sub_ty = obj_ty(program, "Lfx/fix/Sub;");
        let mut body = Body::new();
        let s = body.add_local(LocalDecl::param(sub_ty.clone())).unwrap();
        let r = body.add_local(LocalDecl::var(JType::INT)).unwrap();
        body.stmts = vec![Stmt::Declare {
            local: r,
            init: Some(scall(inh, JType::INT, vec![Expr::local(s, sub_ty)])),
        }];
        let original = body.stmts.clone();
        let mut unit = one_method_unit(
            program,
            fx.caller,
            static_method(fx.caller_m, JType::VOID, &[s], body),
        );
        assert!(!run_pass(
            program, plan, fx.uid, &mut unit, "outline", 2_000_000
        ));
        let m = method_ast(&unit, fx.caller_m);
        assert_eq!(m.body.stmts, original);
        assert!(refused(m, "outline", "inaccessible member"));
    });
}

#[test]
fn outline_refuses_results_deeper_than_max_depth() {
    // On a 2 MiB stack, a rayon worker's: a body as deep as one may nest must not overflow it.
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(outline_deep_body)
        .unwrap()
        .join()
        .unwrap();
}

fn outline_deep_body() {
    with_planned(&data("k4_r8_fixes/fixes.dex"), |program, plan, _| {
        let fx = outline_fx(program, plan);
        let order = o1(program, "order(Ljava/lang/Object;Ljava/lang/Object;)I");
        // Nest the call in `if`s until the body sits exactly at `dexrs_ast::MAX_DEPTH`.
        let mut levels = 1usize;
        loop {
            let mut body = Body::new();
            let a = body.add_local(LocalDecl::param(fx.obj.clone())).unwrap();
            let flag = body.add_local(LocalDecl::param(JType::BOOLEAN)).unwrap();
            let r = body.add_local(LocalDecl::var(JType::INT)).unwrap();
            let mut stmts = vec![Stmt::Declare {
                local: r,
                init: Some(scall(
                    order,
                    JType::INT,
                    vec![
                        Expr::local(a, fx.obj.clone()),
                        Expr::local(a, fx.obj.clone()),
                    ],
                )),
            }];
            for _ in 0..levels {
                stmts = vec![Stmt::If {
                    cond: Expr::local(flag, JType::BOOLEAN),
                    then: stmts,
                    else_: Vec::new(),
                }];
            }
            let depth = walk::nesting(&stmts, dexrs_ast::MAX_DEPTH);
            if depth < dexrs_ast::MAX_DEPTH {
                levels += 1;
                continue;
            }
            assert_eq!(depth, dexrs_ast::MAX_DEPTH);
            body.stmts = stmts;
            let original = body.stmts.clone();
            let mut unit = one_method_unit(
                program,
                fx.caller,
                static_method(fx.caller_m, JType::VOID, &[a, flag], body),
            );
            assert!(!run_pass(
                program, plan, fx.uid, &mut unit, "outline", 2_000_000
            ));
            let m = method_ast(&unit, fx.caller_m);
            assert!(m.body.stmts == original, "deep body changed");
            assert!(refused(m, "outline", "inlined body too deep"));
            break;
        }
    });
}

// ============================================================================
// ENUM UNBOXING
// ============================================================================

struct EnumFx {
    user: ClassId,
    dummy: MethodId,
    uid: UnitId,
    color: TypeId,
    name: MethodId,
    str_val: MethodId,
    val_of: MethodId,
    compare: MethodId,
    str_ty: JType,
}

fn enum_fx(program: &Program<'_>, plan: &Plan) -> EnumFx {
    let (user, _) = class(program, "Lfx/r8test/EnumUser;");
    EnumFx {
        user,
        dummy: method(program, "Lfx/r8test/EnumUser;->dummy()V"),
        uid: plan.unit_of(user).unwrap(),
        color: class(program, "Lfx/r8test/Color;").1,
        name: method(
            program,
            "Lfx/r8test/Color$EnumUnboxingLocalUtility;->name(I)Ljava/lang/String;",
        ),
        str_val: method(
            program,
            "Lfx/r8test/Color$EnumUnboxingLocalUtility;->stringValueOf(I)Ljava/lang/String;",
        ),
        val_of: method(
            program,
            "Lfx/r8test/Color$EnumUnboxingLocalUtility;->valueOf(Ljava/lang/String;)I",
        ),
        compare: method(
            program,
            "Lfx/r8test/$EnumUnboxingSharedUtility;->compareTo(II)I",
        ),
        str_ty: obj_ty(program, "Ljava/lang/String;"),
    }
}

fn enum_unit(program: &Program<'_>, fx: &EnumFx, params: &[LocalId], body: Body) -> UnitAst {
    one_method_unit(
        program,
        fx.user,
        static_method(fx.dummy, JType::VOID, params, body),
    )
}

fn decl(local: LocalId, init: Expr) -> Stmt {
    Stmt::Declare {
        local,
        init: Some(init),
    }
}

fn assign(local: LocalId, ty: JType, value: Expr, op: Option<JBinOp>) -> Stmt {
    Stmt::Expr(Expr::synth(
        ExprKind::Assign {
            target: Box::new(Expr::local(local, ty.clone())),
            op,
            value: Box::new(value),
        },
        ty,
    ))
}

#[test]
fn enum_unboxing_refuses_component_uses_outside_the_whitelist() {
    with_planned(&data("k4_r8/r8_enum_unboxing.dex"), |program, plan, _| {
        let fx = enum_fx(program, plan);
        // `val c = 1; name(c); return if (flag) c else 2` (a conditional result).
        let mut body = Body::new();
        let flag = body.add_local(LocalDecl::param(JType::BOOLEAN)).unwrap();
        let c = body.add_local(LocalDecl::var(JType::INT)).unwrap();
        let s = body.add_local(LocalDecl::var(fx.str_ty.clone())).unwrap();
        let cond = Expr::synth(
            ExprKind::Cond {
                c: Box::new(Expr::local(flag, JType::BOOLEAN)),
                t: Box::new(Expr::local(c, JType::INT)),
                e: Box::new(int(2)),
            },
            JType::INT,
        );
        body.stmts = vec![
            decl(c, int(1)),
            decl(
                s,
                scall(fx.name, fx.str_ty.clone(), vec![Expr::local(c, JType::INT)]),
            ),
            Stmt::Return(Some(cond)),
        ];
        let mut unit = enum_unit(program, &fx, &[flag], body);
        let _ = run_pass(program, plan, fx.uid, &mut unit, "enum unboxing", 2_000_000);
        let m = method_ast(&unit, fx.dummy);
        assert_eq!(
            m.body.local(c).unwrap().ty,
            JType::INT,
            "{:#?}",
            m.body.stmts
        );
        assert!(refused(m, "enum unboxing", "crosses signature"));

        // `IntArray(c)`-style use (array length) is no sanctioned use either.
        let mut body = Body::new();
        let c = body.add_local(LocalDecl::var(JType::INT)).unwrap();
        let s = body.add_local(LocalDecl::var(fx.str_ty.clone())).unwrap();
        let arr_ty = JType::array_of(JType::INT);
        let arr = body.add_local(LocalDecl::var(arr_ty.clone())).unwrap();
        body.stmts = vec![
            decl(c, int(1)),
            decl(
                s,
                scall(fx.name, fx.str_ty.clone(), vec![Expr::local(c, JType::INT)]),
            ),
            decl(
                arr,
                Expr::synth(
                    ExprKind::NewArray {
                        ty: arr_ty.clone(),
                        dims: vec![Expr::local(c, JType::INT)],
                        init: None,
                    },
                    arr_ty,
                ),
            ),
        ];
        let mut unit = enum_unit(program, &fx, &[], body);
        let _ = run_pass(program, plan, fx.uid, &mut unit, "enum unboxing", 2_000_000);
        let m = method_ast(&unit, fx.dummy);
        assert_eq!(m.body.local(c).unwrap().ty, JType::INT);
    });
}

#[test]
fn enum_unboxing_refuses_switch_fallthrough_and_compare_to_null() {
    with_planned(&data("k4_r8/r8_enum_unboxing.dex"), |program, plan, _| {
        let fx = enum_fx(program, plan);
        // switch (c) { case 1: x = 1; case 2: x += 10; break; }
        let mut body = Body::new();
        let c = body.add_local(LocalDecl::var(JType::INT)).unwrap();
        let x = body.add_local(LocalDecl::var(JType::INT)).unwrap();
        let s = body.add_local(LocalDecl::var(fx.str_ty.clone())).unwrap();
        body.stmts = vec![
            decl(c, int(1)),
            decl(x, int(0)),
            Stmt::Switch {
                subject: Expr::local(c, JType::INT),
                cases: vec![
                    Case {
                        labels: vec![CaseLabel::Lit(Literal::Int(1))],
                        is_default: false,
                        body: vec![assign(x, JType::INT, int(1), None)],
                    },
                    Case {
                        labels: vec![CaseLabel::Lit(Literal::Int(2))],
                        is_default: false,
                        body: vec![
                            assign(x, JType::INT, int(10), Some(JBinOp::Add)),
                            Stmt::Break(None),
                        ],
                    },
                ],
            },
            decl(
                s,
                scall(fx.name, fx.str_ty.clone(), vec![Expr::local(c, JType::INT)]),
            ),
        ];
        let original = body.stmts.clone();
        let mut unit = enum_unit(program, &fx, &[], body);
        assert!(!run_pass(
            program,
            plan,
            fx.uid,
            &mut unit,
            "enum unboxing",
            2_000_000
        ));
        let m = method_ast(&unit, fx.dummy);
        assert_eq!(m.body.stmts, original);
        assert!(refused(m, "enum unboxing", "switch falls through"));

        // compareTo(c, 0): `Enum.compareTo` takes no `null`.
        let mut body = Body::new();
        let c = body.add_local(LocalDecl::var(JType::INT)).unwrap();
        let s = body.add_local(LocalDecl::var(fx.str_ty.clone())).unwrap();
        let k = body.add_local(LocalDecl::var(JType::INT)).unwrap();
        body.stmts = vec![
            decl(c, int(1)),
            decl(
                s,
                scall(fx.name, fx.str_ty.clone(), vec![Expr::local(c, JType::INT)]),
            ),
            decl(
                k,
                scall(
                    fx.compare,
                    JType::INT,
                    vec![Expr::local(c, JType::INT), int(0)],
                ),
            ),
        ];
        let mut unit = enum_unit(program, &fx, &[], body);
        assert!(!run_pass(
            program,
            plan,
            fx.uid,
            &mut unit,
            "enum unboxing",
            2_000_000
        ));
        let m = method_ast(&unit, fx.dummy);
        assert_eq!(m.body.local(c).unwrap().ty, JType::INT);
        assert!(refused(m, "enum unboxing", "constant out of range"));
    });
}

/// `var c = 1; if (flag) c = 0; val d = 1; val e = valueOf(name(d)); return stringValueOf(c)`.
fn nullable_body(fx: &EnumFx) -> (Body, [LocalId; 5]) {
    let mut body = Body::new();
    let flag = body.add_local(LocalDecl::param(JType::BOOLEAN)).unwrap();
    let c = body.add_local(LocalDecl::var(JType::INT)).unwrap();
    let d = body.add_local(LocalDecl::var(JType::INT)).unwrap();
    let e = body.add_local(LocalDecl::var(JType::INT)).unwrap();
    let s = body.add_local(LocalDecl::var(fx.str_ty.clone())).unwrap();
    body.stmts = vec![
        decl(c, int(1)),
        Stmt::If {
            cond: Expr::local(flag, JType::BOOLEAN),
            then: vec![assign(c, JType::INT, int(0), None)],
            else_: Vec::new(),
        },
        decl(d, int(2)),
        decl(
            e,
            scall(
                fx.val_of,
                JType::INT,
                vec![scall(
                    fx.name,
                    fx.str_ty.clone(),
                    vec![Expr::local(d, JType::INT)],
                )],
            ),
        ),
        decl(
            s,
            scall(
                fx.str_val,
                fx.str_ty.clone(),
                vec![Expr::local(c, JType::INT)],
            ),
        ),
    ];
    (body, [flag, c, d, e, s])
}

#[test]
fn enum_unboxing_states_nullable_types_and_rewrites_nested_utility_args() {
    with_planned(&data("k4_r8/r8_enum_unboxing.dex"), |program, plan, _| {
        let fx = enum_fx(program, plan);
        let (body, [flag, c, d, e, _]) = nullable_body(&fx);
        let mut m = static_method(fx.dummy, JType::VOID, &[flag], body);
        m.kotlin = Some(Box::new(KotlinFunDecl {
            name: "dummy".into(),
            modifiers: KModifiers::PUBLIC_FINAL,
            type_params: Vec::new(),
            receiver: None,
            receiver_local: None,
            params: vec![KParam {
                local: flag,
                name: "flag".into(),
                ty: KType::not_null(JType::BOOLEAN),
                default: None,
                vararg: false,
            }],
            ret: KType::not_null(JType::VOID),
        }));
        let mut unit = one_method_unit(program, fx.user, m);
        assert!(run_pass(
            program,
            plan,
            fx.uid,
            &mut unit,
            "enum unboxing",
            2_000_000
        ));
        let (cls, m) = unit.method(fx.dummy).unwrap();
        let color = JType::class(fx.color);
        for l in [c, d, e] {
            assert_eq!(m.body.local(l).unwrap().ty, color, "{:#?}", m.body.stmts);
        }
        let ck = m.body.local(c).unwrap().kotlin.as_ref().unwrap();
        assert!(
            ck.explicit_type,
            "a nullable enum local must state `: Color?`"
        );
        verify_kotlin_method(cls, m, Some(program.symbols())).expect("verifies");
        let aliases = AliasTable::default();
        let env = NameEnv::new();
        let popts = PrintOptions::default();
        let ctx = PrintContext {
            symbols: program.symbols(),
            aliases: &aliases,
            env: &env,
            options: &popts,
        };
        let printed = print_kotlin(&unit, &ctx).file_text();
        assert!(
            !printed.contains("EnumUnboxingLocalUtility") && printed.contains("Color.valueOf("),
            "nested utility argument left unrewritten:\n{printed}"
        );
        assert!(printed.contains("Color?"), "{printed}");
        if let Some(tool) = dexrs_testkit::ktcheck_or_skip("k4_r8_fixes") {
            compile_kotlin(
                tool,
                &[
                    (
                        "Color.kt",
                        "package fx.r8test\nenum class Color { RED, GREEN, BLUE }\n",
                    ),
                    ("EnumUser.kt", &printed),
                ],
            );
        }
    });
}

fn compile_kotlin(tool: &dexrs_testkit::Ktcheck, files: &[(&str, &str)]) {
    use dexrs_testkit::JsonValue;
    let dir = std::env::temp_dir().join(format!("dexrs-k4r8-fixes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("out")).unwrap();
    let mut srcs = Vec::new();
    for (name, content) in files {
        let p = dir.join("src").join(name);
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
        (
            "output",
            JsonValue::str(&dir.join("out").display().to_string()),
        ),
    ]);
    let resp = tool.run("compile", &input).expect("ktcheck compile");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        resp.get("success")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false),
        "kotlinc rejected:\n{files:?}\n{resp:?}"
    );
}

#[test]
fn enum_unboxing_is_all_or_nothing_under_any_budget() {
    with_planned(&data("k4_r8/r8_enum_unboxing.dex"), |program, plan, _| {
        let fx = enum_fx(program, plan);
        let (body, [flag, ..]) = nullable_body(&fx);
        let original = body.clone();
        let mut full = enum_unit(program, &fx, &[flag], body.clone());
        assert!(run_pass(
            program,
            plan,
            fx.uid,
            &mut full,
            "enum unboxing",
            2_000_000
        ));
        let rewritten = method_ast(&full, fx.dummy).body.clone();
        // Every budget either leaves the body untouched or yields the complete rewrite.
        let mut saw_partial_budget = false;
        for budget in 0..4_000u64 {
            let mut unit = enum_unit(program, &fx, &[flag], body.clone());
            let changed = run_pass(program, plan, fx.uid, &mut unit, "enum unboxing", budget);
            let got = &method_ast(&unit, fx.dummy).body;
            if changed {
                assert_eq!(got, &rewritten, "partial rewrite at budget {budget}");
            } else {
                saw_partial_budget = true;
                assert_eq!(
                    got, &original,
                    "mutated without a rewrite at budget {budget}"
                );
            }
        }
        assert!(saw_partial_budget);
    });
}

#[test]
fn enum_unboxing_bounds_deep_conditional_initialisers() {
    with_planned(&data("k4_r8/r8_enum_unboxing.dex"), |program, plan, _| {
        let fx = enum_fx(program, plan);
        let mut body = Body::new();
        let flag = body.add_local(LocalDecl::param(JType::BOOLEAN)).unwrap();
        let c = body.add_local(LocalDecl::var(JType::INT)).unwrap();
        let s = body.add_local(LocalDecl::var(fx.str_ty.clone())).unwrap();
        let mut init = int(1);
        for _ in 0..3_000 {
            init = Expr::synth(
                ExprKind::Cond {
                    c: Box::new(Expr::local(flag, JType::BOOLEAN)),
                    t: Box::new(init),
                    e: Box::new(int(2)),
                },
                JType::INT,
            );
        }
        body.stmts = vec![
            decl(c, init),
            decl(
                s,
                scall(fx.name, fx.str_ty.clone(), vec![Expr::local(c, JType::INT)]),
            ),
        ];
        let mut unit = enum_unit(program, &fx, &[flag], body);
        let _ = run_pass(program, plan, fx.uid, &mut unit, "enum unboxing", 2_000_000);
        let m = method_ast(&unit, fx.dummy);
        assert_eq!(m.body.local(c).unwrap().ty, JType::INT);
    });
}

#[test]
fn enum_unboxing_classifies_only_effect_free_utilities() {
    with_planned(&data("k4_r8_fixes/fixes.dex"), |program, plan, _| {
        let (caller, _) = class(program, "Lfx/other/CallerY;");
        let host = method(
            program,
            "Lfx/other/CallerY;->all(Ljava/lang/Object;Ljava/lang/StringBuilder;Lfx/fix/Sub;)V",
        );
        let uid = plan.unit_of(caller).unwrap();
        let str_ty = obj_ty(program, "Ljava/lang/String;");
        let gone = method(
            program,
            "Lfx/fix/Gone$EnumUnboxingLocalUtility;->name(I)Ljava/lang/String;",
        );
        let bad_ord = method(
            program,
            "Lfx/fix/$EnumUnboxingSharedUtility;->badOrdinal(I)I",
        );
        let iae = method(
            program,
            "Lfx/fix/$EnumUnboxingSharedUtility;->iaeZeroCheck(I)V",
        );
        for (extra, ret) in [(bad_ord, JType::INT), (iae, JType::VOID)] {
            let mut body = Body::new();
            let c = body.add_local(LocalDecl::var(JType::INT)).unwrap();
            let s = body.add_local(LocalDecl::var(str_ty.clone())).unwrap();
            body.stmts = vec![
                decl(c, int(1)),
                // `name` merges its cases through a shared return block (a phi).
                decl(
                    s,
                    scall(gone, str_ty.clone(), vec![Expr::local(c, JType::INT)]),
                ),
                Stmt::Expr(scall(extra, ret, vec![Expr::local(c, JType::INT)])),
            ];
            let mut unit =
                one_method_unit(program, caller, static_method(host, JType::VOID, &[], body));
            let _ = run_pass(program, plan, uid, &mut unit, "enum unboxing", 2_000_000);
            let m = method_ast(&unit, host);
            // The phi-merged `name` is recognised (constant-name comment for the removed enum).
            assert!(
                m.body.stmts.iter().any(|s| matches!(s, Stmt::Comment(t)
                    if t.contains("1=ALPHA") && t.contains("2=BETA"))),
                "{:#?}\n{:?}",
                m.body.stmts,
                m.kotlin_log
            );
            // The effectful / wrong-exception helper is an ordinary call, not a utility.
            assert!(
                refused(m, "enum unboxing", "crosses signature"),
                "{:?}",
                m.kotlin_log
            );
        }
    });
}

#[test]
fn enum_unboxing_handles_the_deepest_analysed_body_on_a_worker_stack() {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(enum_deep_body)
        .unwrap()
        .join()
        .unwrap();
}

fn enum_deep_body() {
    with_planned(&data("k4_r8/r8_enum_unboxing.dex"), |program, plan, _| {
        let fx = enum_fx(program, plan);
        let build = |levels: usize| {
            let mut body = Body::new();
            let flag = body.add_local(LocalDecl::param(JType::BOOLEAN)).unwrap();
            let c = body.add_local(LocalDecl::var(JType::INT)).unwrap();
            let s = body.add_local(LocalDecl::var(fx.str_ty.clone())).unwrap();
            let mut inner = vec![decl(
                s,
                scall(fx.name, fx.str_ty.clone(), vec![Expr::local(c, JType::INT)]),
            )];
            for _ in 0..levels {
                inner = vec![Stmt::If {
                    cond: Expr::local(flag, JType::BOOLEAN),
                    then: inner,
                    else_: Vec::new(),
                }];
            }
            body.stmts = vec![decl(c, int(1))];
            body.stmts.extend(inner);
            (body, flag, c)
        };
        // Up to 100 levels the flow is retyped; one level deeper the body is left alone.
        let mut levels = 1;
        while walk::nesting(&build(levels + 1).0.stmts, 200) <= 100 {
            levels += 1;
        }
        for (lv, retyped) in [(levels, true), (levels + 1, false)] {
            let (body, flag, c) = build(lv);
            let mut unit = enum_unit(program, &fx, &[flag], body);
            let _ = run_pass(program, plan, fx.uid, &mut unit, "enum unboxing", 2_000_000);
            let m = method_ast(&unit, fx.dummy);
            let ty = &m.body.local(c).unwrap().ty;
            assert_eq!(
                ty == &JType::class(fx.color),
                retyped,
                "levels {lv}: {ty:?}"
            );
        }
    });
}

// ============================================================================
// INLINED ACCESSOR
// ============================================================================

fn field_read(obj: Expr, f: FieldId, ty: JType) -> Expr {
    Expr::synth(
        ExprKind::Field {
            obj: Some(Box::new(obj)),
            field: f,
        },
        ty,
    )
}

fn instance_method(id: MethodId, params: &[LocalId], body: Body) -> MethodAst {
    let mut m = MethodAst::new(
        id,
        MethodKind::Instance,
        AccessFlags::PUBLIC | AccessFlags::FINAL,
        JType::INT,
    );
    m.params = params
        .iter()
        .map(|&local| JParam {
            local,
            annotations: Vec::new(),
        })
        .collect();
    m.body = body;
    m
}

#[test]
fn inlined_accessor_checks_protected_receivers_and_cross_unit_folds() {
    with_planned(&data("k4_r8_fixes/accessor_fix.dex"), |program, plan, _| {
        let (sub, sub_ty) = class(program, "Lfx/acc/Sub;");
        let base_ty = obj_ty(program, "Lfx/acc/Base;");
        let fx = field(program, "Lfx/acc/Base;", "x");
        let via_other = method(program, "Lfx/acc/Sub;->viaOther(Lfx/acc/Base;)I");
        let via_this = method(program, "Lfx/acc/Sub;->viaThis()I");
        let uid = plan.unit_of(sub).unwrap();

        // `b.x` with `b: Base` from `Sub`: protected access through a foreign receiver.
        let mut body = Body::new();
        let b = body.add_local(LocalDecl::param(base_ty.clone())).unwrap();
        body.stmts = vec![Stmt::Return(Some(field_read(
            Expr::local(b, base_ty.clone()),
            fx,
            JType::INT,
        )))];
        let original = body.stmts.clone();
        let mut cls = ClassAst::new(sub, sub_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
        cls.members
            .push(MemberAst::Method(instance_method(via_other, &[b], body)));
        // `this.x` from `Sub`: exact.
        let mut body = Body::new();
        body.stmts = vec![Stmt::Return(Some(field_read(
            Expr::synth(ExprKind::This, JType::class(sub_ty)),
            fx,
            JType::INT,
        )))];
        cls.members
            .push(MemberAst::Method(instance_method(via_this, &[], body)));
        let mut unit = unit_of(sub, vec![cls]);
        let _ = run_pass(program, plan, uid, &mut unit, "inlined accessor", 2_000_000);
        let m = method_ast(&unit, via_other);
        assert_eq!(
            m.body.stmts, original,
            "protected read through `Base` rewritten"
        );
        let this_m = method_ast(&unit, via_this);
        let this_rewritten = matches!(
            this_m.body.stmts.first(),
            Some(Stmt::Return(Some(e))) if matches!(e.kind, ExprKind::PropertyRead { .. })
        );
        if !this_rewritten {
            // Allowed only for a reason other than the receiver check.
            assert!(
                !refused(this_m, "inlined accessor", "foreign receiver"),
                "{:?}",
                this_m.kotlin_log
            );
        }

        // `s.y` where `Setter.y` has a custom setter: `PropertyPass` keeps it unfolded, so
        // neither `PropRef::Kotlin` nor Java property syntax may be emitted.
        let (reader, reader_ty) = class(program, "Lfx/acc/Reader2;");
        let setter_ty = obj_ty(program, "Lfx/acc/Setter;");
        let fy = field(program, "Lfx/acc/Setter;", "y");
        let read_setter = method(program, "Lfx/acc/Reader2;->readSetter(Lfx/acc/Setter;)I");
        let ruid = plan.unit_of(reader).unwrap();
        let mut body = Body::new();
        let s = body.add_local(LocalDecl::param(setter_ty.clone())).unwrap();
        body.stmts = vec![Stmt::Return(Some(field_read(
            Expr::local(s, setter_ty),
            fy,
            JType::INT,
        )))];
        let original = body.stmts.clone();
        let mut cls = ClassAst::new(reader, reader_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
        cls.members
            .push(MemberAst::Method(instance_method(read_setter, &[s], body)));
        let mut unit = unit_of(reader, vec![cls]);
        let _ = run_pass(
            program,
            plan,
            ruid,
            &mut unit,
            "inlined accessor",
            2_000_000,
        );
        let m = method_ast(&unit, read_setter);
        assert_eq!(m.body.stmts, original, "custom-setter property rewritten");
    });
}

// ============================================================================
// MERGED CONTINUATION
// ============================================================================

#[test]
fn merged_continuation_reads_the_outer_switch_after_when_on_int() {
    // `Lo;` in `kotlin-coroutines.r8o.dex` is a 5-way merged `SuspendLambda` (`byte e`).
    let dex = plan_util::fixtures_dir().join("dex/kotlin-coroutines.r8o.dex");
    plan_util::with_program(&dex, |program| {
        let (o_cid, o_ty) = class(program, "Lo;");
        let (host_cid, host_ty) = class(program, "Lfx/kotlin/coroutines/CoroutinesKt;");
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
        let base = Plan::new(
            program,
            PlanParts {
                units,
                ..PlanParts::default()
            },
        )
        .unwrap();
        let (full, _) = planned_from(program, base);
        let uid = full.unit_of(host_cid).unwrap();
        let id_field = field(program, "Lo;", "e");
        // R8 renamed `invokeSuspend` to `e`.
        let inv = method(program, "Lo;->e(Ljava/lang/Object;)Ljava/lang/Object;");
        let obj = obj_ty(program, "Ljava/lang/Object;");
        let subject = Expr::synth(
            ExprKind::Field {
                obj: Some(Box::new(Expr::synth(ExprKind::This, JType::class(o_ty)))),
                field: id_field,
            },
            JType::BYTE,
        );
        let arm_body = |k: i32| vec![Stmt::Return(Some(Expr::lit(Literal::Int(k), obj.clone())))];
        let as_switch = vec![Stmt::Switch {
            subject: subject.clone(),
            cases: (0..2)
                .map(|k| Case {
                    labels: vec![CaseLabel::Lit(Literal::Int(k))],
                    is_default: false,
                    body: arm_body(k),
                })
                .chain(std::iter::once(Case {
                    labels: Vec::new(),
                    is_default: true,
                    body: arm_body(9),
                }))
                .collect(),
        }];
        let as_when = vec![Stmt::Expr(Expr::synth(
            ExprKind::When(Box::new(WhenExpr {
                subject: Some(WhenSubject {
                    e: subject,
                    binding: None,
                }),
                arms: (0..2)
                    .map(|k| WhenArm {
                        conds: vec![WhenCond::Value(int(k))],
                        body: KBlock {
                            stmts: arm_body(k),
                            value: None,
                        },
                    })
                    .collect(),
                else_: Some(KBlock {
                    stmts: arm_body(9),
                    value: None,
                }),
                origin: WhenOrigin::IntSwitch,
                exhaustive: None,
            })),
            JType::VOID,
        ))];
        let run = |stmts: Vec<Stmt>| {
            let mut m = MethodAst::new(inv, MethodKind::Instance, AccessFlags::PUBLIC, obj.clone());
            let mut body = Body::new();
            let p = body.add_local(LocalDecl::param(obj.clone())).unwrap();
            body.stmts = stmts;
            m.params = vec![JParam {
                local: p,
                annotations: Vec::new(),
            }];
            m.body = body;
            let host = ClassAst::new(host_cid, host_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            let mut o_cls = ClassAst::new(o_cid, o_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
            o_cls.members.push(MemberAst::Method(m));
            let mut unit = unit_of(host_cid, vec![host, o_cls]);
            let changed = run_pass(
                program,
                &full,
                uid,
                &mut unit,
                "merged continuation",
                2_000_000,
            );
            let c = unit.class(o_cid).unwrap();
            let log: Vec<String> = c
                .kotlin_log
                .iter()
                .filter(|(p, _)| *p == "merged continuation")
                .map(|(_, k)| format!("{k:?}"))
                .collect();
            (
                changed,
                c.hidden.is_some(),
                log,
                method_ast(&unit, inv).body.stmts.clone(),
            )
        };
        let (sw_changed, sw_hidden, sw_log, _) = run(as_switch);
        let (w_changed, w_hidden, w_log, w_after) = run(as_when.clone());
        assert_eq!(
            (w_changed, w_hidden, &w_log),
            (sw_changed, sw_hidden, &sw_log)
        );
        assert!(
            !w_log
                .iter()
                .any(|l| l.contains("outer switch not structured")),
            "{w_log:?}"
        );
        if !w_changed {
            assert_eq!(
                w_after, as_when,
                "a refused fold must restore invokeSuspend"
            );
        }
    });
}

// ============================================================================
// Real fixtures: synthetic bodies built from every method's real call and field-read sites
// ============================================================================

/// Builds one method AST per method with code in `cid`, whose body replays the method's
/// static calls (`Outline.m(..)`, unboxing utilities) and instance field reads with fresh
/// parameter locals, so the R8 passes classify and instantiate the program's real outlines,
/// utilities and getters.
fn replay_class(program: &Program<'_>, cid: ClassId) -> Option<ClassAst> {
    let def = program.get_class_by_id(cid)?;
    let s = program.symbols();
    let jty = |t: TypeId| match s.prim(t) {
        Some(p) => JType::Prim(p),
        None if s.component_type(t).is_some() => JType::array_of(JType::INT),
        None => JType::class(t),
    };
    let mut ca = ClassAst::new(cid, def.ty, def.access);
    for md in &def.methods {
        if md.code.is_none() {
            continue;
        }
        let Some(ir) = plan_util::lift_method(program, md.id) else {
            continue;
        };
        let mut body = Body::new();
        let mut params = Vec::new();
        for inst in &ir.insts {
            match inst.op {
                Op::Invoke {
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(m),
                    ..
                } => {
                    let Some(ms) = s.get_method(m) else { continue };
                    let Some(proto) = s.get_proto(ms.proto) else {
                        continue;
                    };
                    let mut args = Vec::new();
                    for &p in &proto.params {
                        let ty = jty(p);
                        let Some(l) = body.add_local(LocalDecl::param(ty.clone())) else {
                            continue;
                        };
                        params.push(l);
                        args.push(Expr::local(l, ty));
                    }
                    if args.len() != proto.params.len() {
                        continue;
                    }
                    let ret = jty(proto.ret);
                    let call = scall(m, ret.clone(), args);
                    if ret == JType::VOID {
                        body.stmts.push(Stmt::Expr(call));
                    } else if let Some(v) = body.add_local(LocalDecl::var(ret)) {
                        body.stmts.push(decl(v, call));
                    }
                }
                Op::InstanceGet { field: f, .. } => {
                    let Some(fs) = s.get_field(f) else { continue };
                    let owner = JType::class(fs.class);
                    let fty = jty(fs.ty);
                    let (Some(o), Some(v)) = (
                        body.add_local(LocalDecl::param(owner.clone())),
                        body.add_local(LocalDecl::var(fty.clone())),
                    ) else {
                        continue;
                    };
                    params.push(o);
                    body.stmts
                        .push(decl(v, field_read(Expr::local(o, owner), f, fty)));
                }
                _ => {}
            }
        }
        if body.stmts.is_empty() {
            continue;
        }
        ca.members.push(MemberAst::Method(static_method(
            md.id,
            JType::VOID,
            &params,
            body,
        )));
    }
    Some(ca)
}

/// Runs the four R8 rows over every Kotlin unit of `path` (at most `max_units`), with replayed
/// bodies, at the full budget and at a tight one; returns `(units, methods, rewrites)`.
fn replay_corpus(path: &Path, max_units: usize) -> (usize, usize, usize) {
    let mut totals = (0usize, 0usize, 0usize);
    with_planned(path, |program, plan, planned| {
        for (i, u) in plan.units().iter().enumerate() {
            let uid = UnitId(u32::try_from(i).unwrap());
            if !planned.units.is_kotlin_unit(uid) {
                continue;
            }
            if totals.0 >= max_units {
                break;
            }
            totals.0 += 1;
            let classes: Vec<ClassAst> = u
                .classes()
                .iter()
                .filter_map(|&cid| replay_class(program, cid))
                .collect();
            let methods: usize = classes.iter().map(|c| c.methods().count()).sum();
            totals.1 += methods;
            if methods == 0 {
                continue;
            }
            for budget in [2_000_000u64, 300] {
                let mut unit = unit_of(u.top(), classes.clone());
                for pass in R8_PASSES {
                    let _ = run_pass(program, plan, uid, &mut unit, pass, budget);
                }
                // Every rewritten body stays within the AST nesting bound.
                for c in &unit.classes {
                    for m in c.methods() {
                        assert!(
                            walk::nesting(&m.body.stmts, dexrs_ast::MAX_DEPTH)
                                <= dexrs_ast::MAX_DEPTH
                        );
                        if budget > 300 {
                            totals.2 += m
                                .kotlin_log
                                .iter()
                                .filter(|(p, k)| R8_PASSES.contains(p) && *k == KLog::Rewrite)
                                .count();
                        }
                    }
                }
                // A second full run changes nothing the first did not (no cascades).
                if budget > 300 {
                    let snapshot = unit.clone();
                    for pass in ["outline", "enum unboxing"] {
                        let _ = run_pass(program, plan, uid, &mut unit, pass, budget);
                    }
                    for (a, b) in snapshot.classes.iter().zip(&unit.classes) {
                        for (ma, mb) in a.methods().zip(b.methods()) {
                            assert_eq!(ma.body.stmts, mb.body.stmts, "second round rewrote");
                        }
                    }
                }
            }
        }
    });
    totals
}

#[test]
fn r8_passes_rewrite_replayed_bodies_on_r8_fixtures() {
    let mut all = (0usize, 0usize);
    for set in [
        "basics",
        "classes",
        "control",
        "coroutines",
        "coroutinesx",
        "objects",
    ] {
        for suffix in [".r8", ".r8o"] {
            let dex = plan_util::fixtures_dir().join(format!("dex/kotlin-{set}{suffix}.dex"));
            let (units, methods, rewrites) = replay_corpus(&dex, usize::MAX);
            eprintln!(
                "kotlin-{set}{suffix}: {units} units, {methods} replayed methods, {rewrites} rewrites"
            );
            all.0 += units;
            all.1 += methods;
        }
    }
    assert!(all.0 > 0 && all.1 > 0, "no replayed Kotlin bodies: {all:?}");
}

/// Real-application test (env-gated by `DEXRS_APKS`): the four R8 rows over replayed bodies of
/// the first 3,000 Kotlin units of `mobywatel`.
#[test]
#[ignore = "real APK test; run with DEXRS_APKS=..."]
fn apk_mobywatel_r8_replayed_bodies() {
    let apks = std::env::var("DEXRS_APKS").unwrap_or_default();
    let Some(moby) = apks
        .split(':')
        .map(PathBuf::from)
        .find(|p| p.to_string_lossy().contains("mobywatel"))
    else {
        eprintln!("DEXRS_APKS does not include mobywatel; skipping");
        return;
    };
    let (units, methods, rewrites) = replay_corpus(&moby, 3_000);
    eprintln!("mobywatel: {units} units, {methods} replayed methods, {rewrites} rewrites");
    assert!(units > 0 && methods > 0);
}
