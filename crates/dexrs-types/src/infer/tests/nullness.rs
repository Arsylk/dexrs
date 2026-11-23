//! The nullability dataflow of a Kotlin method (`docs/KOTLIN.md` §2.3) over hand-built
//! IR: per rule a positive and a negative case, the Java rules unchanged, no type changed
//! by the Kotlin facts, the budget, and the Kotlin facts of the unit signatures.
//!
//! The ids come from `java-types.dex`: the dataflow reads only which member a call or an
//! access names, and the facts are given by hand.

use dexrs_ir::{BlockId, ConstValue, ElemKind, Fuel, InvokeTarget, Op, Terminator, TypeHint};
use dexrs_model::{FieldId, InvokeKind, MethodId, Program};

use super::{Build, Ids, branch, diamond, program, site};
use crate::declared::{DeclaredTypes, KotlinDecl, KotlinSlot};
use crate::lattice::{Nullability, Type};
use crate::sigs::UnitSignatures;
use crate::table::{TypeTable, UseAt, UseSite};

use Nullability::{NotNull, Nullable, Unknown};

/// A static method with four reference parameters: the own method of most cases.
const STATIC4: &str = "Lfx/java/types/Types;->casts(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)I";
/// An instance method with one parameter besides `this`.
const INSTANCE1: &str = "Lfx/java/types/Types;->copyInstance(Lfx/java/types/Types;)V";
/// The probe: a static call that reads its argument without checking it.
const PROBE: &str = "Lfx/java/types/Types;->instanceTests(Ljava/lang/Object;)I";
/// The member the cases give as a null check.
const CHECK: &str = "Lfx/java/types/Types;->copyStatic(Lfx/java/types/Types;)V";
/// A callee with a reference result.
const CALLEE: &str = "Lfx/java/types/Types;->classLiterals()[Ljava/lang/Class;";
/// An instance field of a reference type.
const FIELD: &str = "Lfx/java/types/Types;->o:Ljava/lang/Object;";
/// A static field of a reference type.
const SFIELD: &str = "Lfx/java/types/Types;->so:Ljava/lang/Object;";

const fn slot(n: Nullability) -> KotlinSlot {
    KotlinSlot::new(n)
}

/// The declarations of a Kotlin method: the parameters typed `Types`, the facts `params`.
fn kotlin_decl(ids: &Ids<'_>, m: MethodId, n: usize, params: Vec<KotlinSlot>) -> DeclaredTypes {
    let types = ids.class("Lfx/java/types/Types;");
    DeclaredTypes {
        method: m,
        params: vec![types; n],
        ret: Type::Prim(dexrs_model::Prim::Int),
        locals: Vec::new(),
        bindings: Vec::new(),
        kotlin: Some(KotlinDecl {
            params,
            ..KotlinDecl::default()
        }),
        ignored: Vec::new(),
    }
}

/// The same declarations as Java code.
fn as_java(decl: &DeclaredTypes) -> DeclaredTypes {
    DeclaredTypes {
        kotlin: None,
        ..decl.clone()
    }
}

/// Everything of a table but its nullability.
fn types_of(t: &TypeTable) -> impl PartialEq + core::fmt::Debug + '_ {
    let marks: Vec<_> = (0..t.len())
        .map(|v| t.marks(dexrs_ir::ValueId(u32::try_from(v).unwrap())))
        .collect();
    (
        t.values(),
        t.const_uses(),
        t.repairs(),
        t.erasure_casts(),
        t.copies(),
        marks,
        t.budget_exhausted(),
        t.counts(),
    )
}

/// Infers a Kotlin method; checks determinism, that the Kotlin facts change no type (the
/// same method inferred as Java code), and that the budget held.
fn kinfer(
    p: &Program<'_>,
    ir: &dexrs_ir::MethodIr,
    decl: &DeclaredTypes,
    sigs: &UnitSignatures,
) -> TypeTable {
    let t = super::super::infer(ir, p, decl, sigs, &mut Fuel::new(1_000_000));
    assert!(!t.budget_exhausted());
    assert!(!t.nullability_exhausted());
    assert_eq!(
        super::super::infer(ir, p, decl, sigs, &mut Fuel::new(1_000_000)),
        t
    );
    let java = super::super::infer(ir, p, &as_java(decl), sigs, &mut Fuel::new(1_000_000));
    assert_eq!(types_of(&java), types_of(&t), "Kotlin facts changed a type");
    assert!(java.nullability_sites().is_empty());
    assert!(!java.nullability_exhausted());
    // The sites are sorted, unique and differ from their value's own fact.
    let sites = t.nullability_sites();
    assert!(sites.windows(2).all(|w| w[0].0 < w[1].0));
    t
}

/// A static call of `PROBE` reading `v` in `blk`: the use site whose fact the cases read.
fn probe(b: &mut Build, ids: &Ids<'_>, blk: BlockId, v: dexrs_ir::ValueId) -> UseSite {
    call(b, ids, blk, PROBE, InvokeKind::Static, &[v])
}

fn call(
    b: &mut Build,
    ids: &Ids<'_>,
    blk: BlockId,
    desc: &str,
    kind: InvokeKind,
    args: &[dexrs_ir::ValueId],
) -> UseSite {
    let args = b.args(args);
    let i = b.stmt(
        blk,
        Op::Invoke {
            dst: None,
            kind,
            target: InvokeTarget::Method(ids.method(desc)),
            args,
        },
    );
    site(i, 0)
}

fn sigs_with(
    p: &Program<'_>,
    ir: &dexrs_ir::MethodIr,
    methods: &[(MethodId, KotlinDecl)],
    fields: &[(FieldId, KotlinSlot)],
    checks: Vec<MethodId>,
) -> UnitSignatures {
    let mut b = UnitSignatures::builder(p);
    b.add_ir(ir);
    b.kotlin_methods(&|m| {
        methods
            .iter()
            .find(|(x, _)| *x == m)
            .map(|(_, d)| d.clone())
    });
    b.kotlin_fields(&|f| fields.iter().find(|(x, _)| *x == f).map(|(_, s)| s.clone()));
    b.null_checks(checks);
    b.finish()
}

fn types_hint(ids: &Ids<'_>) -> TypeHint {
    TypeHint::Exact(ids.ty("Lfx/java/types/Types;"))
}

// ---- parameters and `this` ----

#[test]
fn this_is_not_null_and_a_static_first_parameter_is_not_this() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    // Instance method: `this` is NotNull with a default slot.
    let m = ids.method(INSTANCE1);
    let mut b = Build::new(m);
    let e = b.block();
    let this = b.param(types_hint(&ids));
    let other = b.param(types_hint(&ids));
    let at_this = probe(&mut b, &ids, e, this);
    let at_other = probe(&mut b, &ids, e, other);
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = kotlin_decl(&ids, m, 2, vec![]);
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());
    assert_eq!(t.nullability(this), NotNull);
    assert_eq!(t.nullability_at(at_this, this), NotNull);
    assert_eq!(t.nullability(other), Unknown, "a missing slot is Unknown");
    assert_eq!(t.nullability_at(at_other, other), Unknown);

    // Static method: the first parameter has its slot's fact, not `this`'s.
    let m = ids.method(STATIC4);
    let mut b = Build::new(m);
    let e = b.block();
    let ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = kotlin_decl(&ids, m, 4, vec![KotlinSlot::default(); 4]);
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());
    assert_eq!(t.nullability(ps[0]), Unknown);
}

#[test]
fn parameters_take_their_slots_and_a_platform_slot_is_unknown() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let mut b = Build::new(m);
    let e = b.block();
    let ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let flexible_not_null = KotlinSlot {
        flexible: true,
        ..slot(NotNull)
    };
    let decl = kotlin_decl(
        &ids,
        m,
        4,
        vec![
            slot(NotNull),
            slot(Nullable),
            flexible_not_null,
            KotlinSlot::platform(),
        ],
    );
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());
    assert_eq!(t.nullability(ps[0]), NotNull);
    assert_eq!(t.nullability(ps[1]), Nullable);
    assert_eq!(t.nullability(ps[2]), Unknown, "flexible wins over NotNull");
    assert_eq!(t.nullability(ps[3]), Unknown);
    // The same slots on a Java method are not read beyond the old rule (`kotlin: None`).
    let java = super::super::infer(
        &ir,
        &p,
        &as_java(&decl),
        &UnitSignatures::new(),
        &mut Fuel::new(1_000_000),
    );
    assert!(ps.iter().all(|&v| java.nullability(v) == Unknown));
}

// ---- definitions ----

#[test]
fn allocations_and_constants_are_not_null_and_the_null_constant_is_nullable() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let mut b = Build::new(m);
    let e = b.block();
    let _ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    let types = ids.ty("Lfx/java/types/Types;");
    let new = b.op(e, TypeHint::Exact(types), |dst| Op::NewInstance {
        dst,
        ty: types,
    });
    let class = b.konst(e, ConstValue::Class(types), TypeHint::Ref);
    let null = b.konst(e, ConstValue::I32(0), TypeHint::Null);
    let int = b.i32(e, 3);
    let java_call = b.op(e, TypeHint::Ref, |dst| Op::Invoke {
        dst: Some(dst),
        kind: InvokeKind::Static,
        target: InvokeTarget::Method(ids.method(CALLEE)),
        args: dexrs_ir::Operands::EMPTY,
    });
    for v in [new, class, null, java_call] {
        probe(&mut b, &ids, e, v);
    }
    let _ = int;
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = kotlin_decl(&ids, m, 4, vec![]);
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());
    assert_eq!(t.nullability(new), NotNull);
    assert_eq!(t.nullability(class), NotNull);
    assert_eq!(t.nullability(int), NotNull, "a primitive is never null");
    assert_eq!(t.nullability(null), Nullable);
    assert_eq!(t.nullability(java_call), Unknown, "a Java callee's result");
}

#[test]
fn a_kotlin_callee_result_takes_its_declared_nullability() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let callee = ids.method(CALLEE);
    let build = || {
        let mut b = Build::new(m);
        let e = b.block();
        let _ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
        let r = b.op(e, TypeHint::Ref, |dst| Op::Invoke {
            dst: Some(dst),
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(callee),
            args: dexrs_ir::Operands::EMPTY,
        });
        b.term(e, Terminator::Return(None));
        (b.finish(), r)
    };
    let (ir, r) = build();
    let decl = kotlin_decl(&ids, m, 4, vec![]);
    for (ret, want) in [
        (slot(NotNull), NotNull),
        (slot(Nullable), Nullable),
        (
            KotlinSlot {
                flexible: true,
                ..slot(NotNull)
            },
            Unknown,
        ),
    ] {
        let facts = KotlinDecl {
            ret,
            ..KotlinDecl::default()
        };
        let sigs = sigs_with(&p, &ir, &[(callee, facts)], &[], vec![]);
        let t = kinfer(&p, &ir, &decl, &sigs);
        assert_eq!(t.nullability(r), want);
    }
    // Without facts for the callee, its result is Unknown.
    let sigs = sigs_with(&p, &ir, &[], &[], vec![]);
    assert_eq!(kinfer(&p, &ir, &decl, &sigs).nullability(r), Unknown);
}

#[test]
fn a_field_read_takes_the_method_facts_then_the_unit_facts() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(INSTANCE1);
    let field = ids.field(FIELD);
    let sfield = ids.field(SFIELD);
    let mut b = Build::new(m);
    let e = b.block();
    let this = b.param(types_hint(&ids));
    let _other = b.param(types_hint(&ids));
    let get = b.op(e, TypeHint::Ref, |dst| Op::InstanceGet {
        dst,
        kind: ElemKind::Object,
        obj: this,
        field,
    });
    let sget = b.op(e, TypeHint::Ref, |dst| Op::StaticGet {
        dst,
        kind: ElemKind::Object,
        field: sfield.into(),
    });
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let mut decl = kotlin_decl(&ids, m, 2, vec![]);
    // Unit facts only.
    let sigs = sigs_with(
        &p,
        &ir,
        &[],
        &[(field, slot(NotNull)), (sfield, slot(Nullable))],
        vec![],
    );
    let t = kinfer(&p, &ir, &decl, &sigs);
    assert_eq!(t.nullability(get), NotNull);
    assert_eq!(t.nullability(sget), Nullable);
    // The method's own backing-field facts come first.
    decl.kotlin.as_mut().unwrap().fields = vec![(field, KotlinSlot::platform())];
    let t = kinfer(&p, &ir, &decl, &sigs);
    assert_eq!(t.nullability(get), Unknown);
    // No facts: Unknown.
    let none = sigs_with(&p, &ir, &[], &[], vec![]);
    decl.kotlin.as_mut().unwrap().fields.clear();
    let t = kinfer(&p, &ir, &decl, &none);
    assert_eq!(t.nullability(get), Unknown);
    assert_eq!(t.nullability(sget), Unknown);
}

// ---- null checks ----

#[test]
fn a_null_check_call_proves_its_first_argument_afterwards() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let mut b = Build::new(m);
    let e = b.block();
    let ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    let before = probe(&mut b, &ids, e, ps[0]);
    let at_check = call(&mut b, &ids, e, CHECK, InvokeKind::Static, &[ps[0]]);
    let after = probe(&mut b, &ids, e, ps[0]);
    // A static call that is not a null check (the probe itself) proves nothing.
    probe(&mut b, &ids, e, ps[1]);
    let other = probe(&mut b, &ids, e, ps[1]);
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = kotlin_decl(&ids, m, 4, vec![]);
    let check = ids.method(CHECK);
    // As a null check: the first argument is NotNull after the call, not before or at it.
    let sigs = sigs_with(&p, &ir, &[], &[], vec![check]);
    let t = kinfer(&p, &ir, &decl, &sigs);
    assert_eq!(t.nullability(ps[0]), Unknown);
    assert_eq!(t.nullability_at(before, ps[0]), Unknown);
    assert_eq!(t.nullability_at(at_check, ps[0]), Unknown);
    assert_eq!(t.nullability_at(after, ps[0]), NotNull);
    assert_eq!(t.nullability_at(other, ps[1]), Unknown);
    // Without the null-check member, nothing is proved.
    let sigs = sigs_with(&p, &ir, &[], &[], vec![]);
    let t = kinfer(&p, &ir, &decl, &sigs);
    assert_eq!(t.nullability_at(after, ps[0]), Unknown);
    assert!(t.nullability_sites().is_empty());
}

#[test]
fn a_dereference_proves_its_object_and_a_static_argument_does_not() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let mut b = Build::new(m);
    let e = b.block();
    let ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    // A virtual call on ps[0].
    call(
        &mut b,
        &ids,
        e,
        INSTANCE1,
        InvokeKind::Virtual,
        &[ps[0], ps[3]],
    );
    let after_call = probe(&mut b, &ids, e, ps[0]);
    // A field read of ps[1].
    b.op(e, TypeHint::Ref, |dst| Op::InstanceGet {
        dst,
        kind: ElemKind::Object,
        obj: ps[1],
        field: ids.field(FIELD),
    });
    let after_get = probe(&mut b, &ids, e, ps[1]);
    // Passing ps[2] to a static call that is no null check.
    call(&mut b, &ids, e, CHECK, InvokeKind::Static, &[ps[2]]);
    let after_static = probe(&mut b, &ids, e, ps[2]);
    // The argument (not the receiver) of the virtual call stays unchecked.
    let arg = probe(&mut b, &ids, e, ps[3]);
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = kotlin_decl(&ids, m, 4, vec![]);
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());
    assert_eq!(t.nullability_at(after_call, ps[0]), NotNull);
    assert_eq!(t.nullability_at(after_get, ps[1]), NotNull);
    assert_eq!(t.nullability_at(after_static, ps[2]), Unknown);
    assert_eq!(t.nullability_at(arg, ps[3]), Unknown);
}

#[test]
fn a_null_test_splits_its_branches_and_a_check_on_one_path_does_not_reach_the_join() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let mut b = Build::new(m);
    let ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    let (e, l, r, j) = diamond(&mut b);
    // if (ps[0] == null) goto r else l
    branch(&mut b, e, ps[0], l, r);
    let in_l = probe(&mut b, &ids, l, ps[0]);
    let in_r = probe(&mut b, &ids, r, ps[0]);
    // ps[1] is dereferenced on the left path only.
    call(
        &mut b,
        &ids,
        l,
        INSTANCE1,
        InvokeKind::Virtual,
        &[ps[1], ps[2]],
    );
    b.goto(l, j);
    b.goto(r, j);
    let at_join0 = probe(&mut b, &ids, j, ps[0]);
    let at_join1 = probe(&mut b, &ids, j, ps[1]);
    b.term(j, Terminator::Return(None));
    let ir = b.finish();
    let decl = kotlin_decl(&ids, m, 4, vec![]);
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());
    assert_eq!(
        t.nullability_at(in_l, ps[0]),
        NotNull,
        "the branch excluding null"
    );
    assert_eq!(
        t.nullability_at(in_r, ps[0]),
        Nullable,
        "the branch including null"
    );
    assert_eq!(t.nullability_at(at_join0, ps[0]), Unknown);
    assert_eq!(
        t.nullability_at(at_join1, ps[1]),
        Unknown,
        "checked on one path"
    );
}

#[test]
fn a_comparison_with_the_null_constant_is_a_null_test_and_a_check_on_every_path_reaches_the_join() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let mut b = Build::new(m);
    let ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    let (e, l, r, j) = diamond(&mut b);
    let null = b.konst(e, ConstValue::I32(0), TypeHint::Null);
    // if (null != ps[0]) goto l else r
    b.term(
        e,
        Terminator::If {
            cond: dexrs_ir::Cond::Ne,
            lhs: null,
            rhs: Some(ps[0]),
            then_: l,
            else_: r,
        },
    );
    let in_l = probe(&mut b, &ids, l, ps[0]);
    let in_r = probe(&mut b, &ids, r, ps[0]);
    // ps[1] is dereferenced on both paths.
    call(
        &mut b,
        &ids,
        l,
        INSTANCE1,
        InvokeKind::Virtual,
        &[ps[1], ps[2]],
    );
    call(
        &mut b,
        &ids,
        r,
        INSTANCE1,
        InvokeKind::Virtual,
        &[ps[1], ps[2]],
    );
    b.goto(l, j);
    b.goto(r, j);
    let at_join = probe(&mut b, &ids, j, ps[1]);
    b.term(j, Terminator::Return(None));
    let ir = b.finish();
    let decl = kotlin_decl(&ids, m, 4, vec![]);
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());
    assert_eq!(t.nullability_at(in_l, ps[0]), NotNull);
    assert_eq!(t.nullability_at(in_r, ps[0]), Nullable);
    assert_eq!(t.nullability_at(at_join, ps[1]), NotNull);
    // The terminator's own operands see the state before the test.
    let term = UseSite {
        at: UseAt::Term(e),
        slot: 1,
    };
    assert_eq!(t.nullability_at(term, ps[0]), Unknown);
}

#[test]
fn a_test_of_a_primitive_is_no_null_test() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method("Lfx/java/types/Types;->narrowInt(I)I");
    let mut b = Build::new(m);
    let x = b.param(TypeHint::Int32);
    let (e, l, r, j) = diamond(&mut b);
    branch(&mut b, e, x, l, r);
    b.goto(l, j);
    b.goto(r, j);
    b.term(j, Terminator::Return(Some(x)));
    let ir = b.finish();
    let mut decl = kotlin_decl(&ids, m, 1, vec![]);
    decl.params = vec![Type::Prim(dexrs_model::Prim::Int)];
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());
    assert_eq!(t.nullability(x), NotNull);
    assert!(t.nullability_sites().is_empty());
}

// ---- phis ----

#[test]
fn phis_join_their_operands_on_their_edges() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let mut b = Build::new(m);
    let ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    let (e, l, r, j) = diamond(&mut b);
    branch(&mut b, e, ps[0], l, r);
    let types = ids.ty("Lfx/java/types/Types;");
    let new_l = b.op(l, TypeHint::Exact(types), |dst| Op::NewInstance {
        dst,
        ty: types,
    });
    let new_r = b.op(r, TypeHint::Exact(types), |dst| Op::NewInstance {
        dst,
        ty: types,
    });
    let null_r = b.konst(r, ConstValue::I32(0), TypeHint::Null);
    b.goto(l, j);
    b.goto(r, j);
    let (all, all_i) = b.phi(j, types_hint(&ids));
    let (one, one_i) = b.phi(j, types_hint(&ids));
    let (unk, unk_i) = b.phi(j, types_hint(&ids));
    // ps[0] on its edges: NotNull from l (the branch excluding null), null from r.
    let (tested, tested_i) = b.phi(j, types_hint(&ids));
    let order: Vec<_> = b.b.preds(j).iter().map(|p| p.block).collect();
    let pick = |lv, rv| -> Vec<dexrs_ir::ValueId> {
        order
            .iter()
            .map(|&x| if x == l { lv } else { rv })
            .collect()
    };
    b.b.set_phi_args(all_i, &pick(new_l, new_r));
    b.b.set_phi_args(one_i, &pick(new_l, null_r));
    b.b.set_phi_args(unk_i, &pick(new_l, ps[1]));
    b.b.set_phi_args(tested_i, &pick(ps[0], ps[0]));
    b.term(j, Terminator::Return(None));
    let ir = b.finish();
    let decl = kotlin_decl(&ids, m, 4, vec![]);
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());
    assert_eq!(t.nullability(all), NotNull);
    assert_eq!(t.nullability(one), Nullable);
    assert_eq!(t.nullability(unk), Unknown);
    assert_eq!(t.nullability(tested), Nullable);
    // The phi operand sites carry the edge facts of ps[0].
    let slot_of = |blk| u32::try_from(order.iter().position(|&x| x == blk).unwrap()).unwrap();
    assert_eq!(t.nullability_at(site(tested_i, slot_of(l)), ps[0]), NotNull);
    assert_eq!(
        t.nullability_at(site(tested_i, slot_of(r)), ps[0]),
        Nullable
    );
}

#[test]
fn a_loop_phi_keeps_a_fact_its_back_edge_keeps() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let mut b = Build::new(m);
    let ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    let e = b.block();
    let head = b.block();
    let body = b.block();
    let exit = b.block();
    let types = ids.ty("Lfx/java/types/Types;");
    let init = b.op(e, TypeHint::Exact(types), |dst| Op::NewInstance {
        dst,
        ty: types,
    });
    b.goto(e, head);
    let (good, good_i) = b.phi(head, types_hint(&ids));
    let (bad, bad_i) = b.phi(head, types_hint(&ids));
    branch(&mut b, head, ps[0], body, exit);
    let next = b.op(body, TypeHint::Exact(types), |dst| Op::NewInstance {
        dst,
        ty: types,
    });
    b.goto(body, head);
    let order: Vec<_> = b.b.preds(head).iter().map(|p| p.block).collect();
    let pick = |ev, bv| -> Vec<dexrs_ir::ValueId> {
        order
            .iter()
            .map(|&x| if x == e { ev } else { bv })
            .collect()
    };
    // good = phi(new, new) around the loop; bad = phi(new, ps[1]).
    b.b.set_phi_args(good_i, &pick(init, next));
    b.b.set_phi_args(bad_i, &pick(init, ps[1]));
    b.term(exit, Terminator::Return(None));
    let ir = b.finish();
    let decl = kotlin_decl(&ids, m, 4, vec![]);
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());
    assert_eq!(t.nullability(good), NotNull);
    assert_eq!(t.nullability(bad), Unknown);
    let _ = (good, bad);
}

// ---- casts ----

#[test]
fn a_cast_preserves_its_operand_nullability() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let mut b = Build::new(m);
    let e = b.block();
    let ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    let types = ids.ty("Lfx/java/types/Types;");
    let checked = b.op(e, TypeHint::Exact(types), |dst| Op::CheckCast {
        dst,
        obj: ps[0],
        ty: types,
    });
    let unchecked = b.op(e, TypeHint::Exact(types), |dst| Op::CheckCast {
        dst,
        obj: ps[1],
        ty: types,
    });
    let nullable = b.op(e, TypeHint::Exact(types), |dst| Op::CheckCast {
        dst,
        obj: ps[2],
        ty: types,
    });
    let null = b.konst(e, ConstValue::I32(0), TypeHint::Null);
    let cast_null = b.op(e, TypeHint::Exact(types), |dst| Op::CheckCast {
        dst,
        obj: null,
        ty: types,
    });
    // Past a null check, casting a nullable value produces NotNull.
    call(&mut b, &ids, e, CHECK, InvokeKind::Static, &[ps[2]]);
    let after_check = b.op(e, TypeHint::Exact(types), |dst| Op::CheckCast {
        dst,
        obj: ps[2],
        ty: types,
    });
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = kotlin_decl(
        &ids,
        m,
        4,
        vec![slot(NotNull), slot(Unknown), slot(Nullable)],
    );
    let sigs = sigs_with(&p, &ir, &[], &[], vec![ids.method(CHECK)]);
    let t = kinfer(&p, &ir, &decl, &sigs);
    assert_eq!(t.nullability(checked), NotNull);
    assert_eq!(t.nullability(unchecked), Unknown);
    assert_eq!(t.nullability(nullable), Nullable);
    assert_eq!(t.nullability(cast_null), Nullable);
    assert_eq!(t.nullability(after_check), NotNull);
}

#[test]
fn instanceof_branch_proves_not_null_on_true_edge_only() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let types = ids.ty("Lfx/java/types/Types;");

    // `if-eqz (x instanceof Types) -> else_blk else then_blk` (kotlinc's `if (x is Types)`)
    let mut b = Build::new(m);
    let ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    let (e, then_blk, else_blk, j) = diamond(&mut b);
    let is_t = b.op(e, TypeHint::Prim(dexrs_model::Prim::Boolean), |dst| {
        Op::InstanceOf {
            dst,
            obj: ps[0],
            ty: types,
        }
    });
    b.term(
        e,
        Terminator::If {
            cond: dexrs_ir::Cond::Eq,
            lhs: is_t,
            rhs: None,
            then_: else_blk,
            else_: then_blk,
        },
    );
    let in_then = probe(&mut b, &ids, then_blk, ps[0]);
    let smart_cast = b.op(then_blk, TypeHint::Exact(types), |dst| Op::CheckCast {
        dst,
        obj: ps[0],
        ty: types,
    });
    let in_else = probe(&mut b, &ids, else_blk, ps[0]);
    b.goto(then_blk, j);
    b.goto(else_blk, j);
    let at_join = probe(&mut b, &ids, j, ps[0]);
    b.term(j, Terminator::Return(None));
    let ir = b.finish();
    let decl = kotlin_decl(&ids, m, 4, vec![slot(Nullable)]);
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());
    assert_eq!(t.nullability_at(in_then, ps[0]), NotNull);
    assert_eq!(t.nullability(smart_cast), NotNull);
    assert_eq!(
        t.nullability_at(in_else, ps[0]),
        Nullable,
        "!(x instanceof T) does not prove null or non-null"
    );
    assert_eq!(t.nullability_at(at_join, ps[0]), Nullable);

    // `if-nez (x instanceof Types) -> then_blk else else_blk`
    let mut b = Build::new(m);
    let ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    let (e, then_blk, else_blk, j) = diamond(&mut b);
    let is_t = b.op(e, TypeHint::Prim(dexrs_model::Prim::Boolean), |dst| {
        Op::InstanceOf {
            dst,
            obj: ps[0],
            ty: types,
        }
    });
    b.term(
        e,
        Terminator::If {
            cond: dexrs_ir::Cond::Ne,
            lhs: is_t,
            rhs: None,
            then_: then_blk,
            else_: else_blk,
        },
    );
    let in_then = probe(&mut b, &ids, then_blk, ps[0]);
    let in_else = probe(&mut b, &ids, else_blk, ps[0]);
    b.goto(then_blk, j);
    b.goto(else_blk, j);
    b.term(j, Terminator::Return(None));
    let ir = b.finish();
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());
    assert_eq!(t.nullability_at(in_then, ps[0]), NotNull);
    assert_eq!(t.nullability_at(in_else, ps[0]), Nullable);
}

// ---- exception edges ----

#[test]
fn a_check_inside_a_try_block_does_not_reach_its_handler() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let mut b = Build::new(m);
    let ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    let e = b.block();
    let covered = b.block();
    let handler = b.block();
    let exit = b.block();
    // ps[0] is dereferenced before the try block, ps[1] inside it.
    call(
        &mut b,
        &ids,
        e,
        INSTANCE1,
        InvokeKind::Virtual,
        &[ps[0], ps[3]],
    );
    b.goto(e, covered);
    call(
        &mut b,
        &ids,
        covered,
        INSTANCE1,
        InvokeKind::Virtual,
        &[ps[1], ps[3]],
    );
    let in_try = probe(&mut b, &ids, covered, ps[1]);
    b.goto(covered, exit);
    let thr = p.throwable_type();
    b.b.add_catch(covered, Some(thr), handler);
    let caught = b.op(handler, TypeHint::Exact(thr), |dst| Op::Exception { dst });
    let h0 = probe(&mut b, &ids, handler, ps[0]);
    let h1 = probe(&mut b, &ids, handler, ps[1]);
    b.goto(handler, exit);
    b.term(exit, Terminator::Return(None));
    let ir = b.finish();
    let decl = kotlin_decl(&ids, m, 4, vec![]);
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());
    assert_eq!(t.nullability(caught), NotNull, "a caught exception");
    assert_eq!(t.nullability_at(in_try, ps[1]), NotNull);
    assert_eq!(
        t.nullability_at(h0, ps[0]),
        NotNull,
        "checked before the try block"
    );
    assert_eq!(
        t.nullability_at(h1, ps[1]),
        Unknown,
        "checked inside the try block"
    );
}

// ---- budget ----

#[test]
fn running_out_drops_the_flow_facts_and_never_the_types() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let mut b = Build::new(m);
    let ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    let (e, l, r, j) = diamond(&mut b);
    branch(&mut b, e, ps[0], l, r);
    let in_l = probe(&mut b, &ids, l, ps[0]);
    let types = ids.ty("Lfx/java/types/Types;");
    let new_l = b.op(l, TypeHint::Exact(types), |dst| Op::NewInstance {
        dst,
        ty: types,
    });
    let new_r = b.op(r, TypeHint::Exact(types), |dst| Op::NewInstance {
        dst,
        ty: types,
    });
    b.goto(l, j);
    b.goto(r, j);
    let (phi, phi_i) = b.phi(j, types_hint(&ids));
    b.b.set_phi_args(phi_i, &[new_l, new_r]);
    b.term(j, Terminator::Return(None));
    let ir = b.finish();
    let decl = kotlin_decl(&ids, m, 4, vec![slot(Nullable)]);
    let sigs = UnitSignatures::new();
    // The types' own work, measured on the Java run.
    let mut fuel = Fuel::new(1_000_000);
    let java = super::super::infer(&ir, &p, &as_java(&decl), &sigs, &mut fuel);
    let types_work = 1_000_000 - fuel.remaining();
    // Exactly that much fuel: the types finish, the dataflow has nothing.
    let mut fuel = Fuel::new(types_work);
    let t = super::super::infer(&ir, &p, &decl, &sigs, &mut fuel);
    assert!(
        !t.budget_exhausted(),
        "the dataflow never exhausts the types"
    );
    assert!(t.nullability_exhausted());
    assert_eq!(types_of(&java), types_of(&t));
    assert_eq!(
        t.nullability(ps[0]),
        Nullable,
        "the definitions' facts stay"
    );
    assert_eq!(t.nullability(new_l), NotNull);
    assert_eq!(t.nullability(phi), Unknown, "phis are Unknown");
    assert!(t.nullability_sites().is_empty());
    assert_eq!(t.nullability_at(in_l, ps[0]), Nullable);
    // With enough fuel the same method is complete.
    let full = kinfer(&p, &ir, &decl, &sigs);
    assert_eq!(full.nullability(phi), NotNull);
    assert_eq!(full.nullability_at(in_l, ps[0]), NotNull);
    // When the types themselves run out, the table says both.
    let t = super::super::infer(&ir, &p, &decl, &sigs, &mut Fuel::new(1));
    assert!(t.budget_exhausted());
    assert!(t.nullability_exhausted());
    assert_eq!(t.nullability(ps[0]), Nullable);
    let _ = (in_l, j);
}

// ---- unit signatures ----

#[test]
fn the_builder_asks_about_every_named_member_once_in_id_order() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let a = ids.method(CALLEE);
    let c = ids.method(CHECK);
    let f = ids.field(FIELD);
    let mut b = UnitSignatures::builder(&p);
    b.add_callee(c, InvokeKind::Static);
    b.add_callee(a, InvokeKind::Static);
    b.add_field(f);
    let asked = std::cell::RefCell::new(Vec::new());
    b.kotlin_methods(&|m| {
        asked.borrow_mut().push(m);
        (m == a).then(|| KotlinDecl {
            ret: slot(NotNull),
            ..KotlinDecl::default()
        })
    });
    let mut want = vec![a, c];
    want.sort_unstable();
    assert_eq!(*asked.borrow(), want);
    // A second call asks only about the methods named since.
    asked.borrow_mut().clear();
    b.kotlin_methods(&|m| {
        asked.borrow_mut().push(m);
        None
    });
    assert!(asked.borrow().is_empty());
    let own = ids.method(STATIC4);
    b.add_method(own);
    b.kotlin_methods(&|m| {
        asked.borrow_mut().push(m);
        None
    });
    assert_eq!(*asked.borrow(), vec![own]);
    b.kotlin_fields(&|x| (x == f).then(KotlinSlot::platform));
    b.null_checks(vec![c, a, c]);
    b.null_checks(vec![a]);
    let sigs = b.finish();
    assert_eq!(
        sigs.kotlin_method(a).map(|d| d.ret.nullability),
        Some(NotNull)
    );
    assert_eq!(sigs.kotlin_method(c), None);
    assert_eq!(sigs.kotlin_field(f), Some(&KotlinSlot::platform()));
    let mut checks = vec![a, c];
    checks.sort_unstable();
    assert_eq!(sigs.null_checks(), checks.as_slice());
    assert!(sigs.is_null_check(c) && !sigs.is_null_check(own));
    assert!(!sigs.kotlin_exhausted() && !sigs.budget_exhausted());
}

#[test]
fn the_kotlin_facts_never_exhaust_the_declarations() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let a = ids.method(CALLEE);
    let c = ids.method(CHECK);
    let mut b = UnitSignatures::builder(&p);
    b.add_callee(a, InvokeKind::Static);
    b.add_callee(c, InvokeKind::Static);
    let spent = b.work();
    // Room for the declarations and one question.
    let mut b = UnitSignatures::builder(&p).with_limit(spent + 1);
    b.add_callee(a, InvokeKind::Static);
    b.add_callee(c, InvokeKind::Static);
    b.kotlin_methods(&|_| Some(KotlinDecl::default()));
    let sigs = b.finish();
    assert!(sigs.kotlin_exhausted());
    assert!(!sigs.budget_exhausted());
    // finish_charged: fuel for the declarations only.
    let mut b = UnitSignatures::builder(&p);
    b.add_callee(a, InvokeKind::Static);
    let work = b.work();
    b.null_checks(vec![a]);
    let sigs = b.finish_charged(&mut Fuel::new(work));
    assert!(!sigs.budget_exhausted());
    assert!(sigs.kotlin_exhausted());
    // A Java unit's builder is charged exactly what it was before.
    let mut b = UnitSignatures::builder(&p);
    b.add_callee(a, InvokeKind::Static);
    let mut fuel = Fuel::new(work);
    let sigs = b.finish_charged(&mut fuel);
    assert!(!sigs.budget_exhausted() && !sigs.kotlin_exhausted());
    assert_eq!(fuel.remaining(), 0);
}

#[test]
fn a_monitor_and_a_field_store_prove_their_object_and_not_the_stored_value() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let mut b = Build::new(m);
    let e = b.block();
    let ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    b.stmt(e, Op::MonitorEnter { obj: ps[0] });
    let after_enter = probe(&mut b, &ids, e, ps[0]);
    b.stmt(e, Op::MonitorExit { obj: ps[0] });
    // `ps[1].o = ps[2]`: the object is dereferenced, the stored value is not.
    b.stmt(
        e,
        Op::InstancePut {
            kind: ElemKind::Object,
            obj: ps[1],
            field: ids.field(FIELD),
            value: ps[2],
        },
    );
    let after_put = probe(&mut b, &ids, e, ps[1]);
    let stored = probe(&mut b, &ids, e, ps[2]);
    // No access of ps[3] at all.
    let untouched = probe(&mut b, &ids, e, ps[3]);
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = kotlin_decl(&ids, m, 4, vec![]);
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());
    assert_eq!(t.nullability_at(after_enter, ps[0]), NotNull);
    assert_eq!(t.nullability_at(after_put, ps[1]), NotNull);
    assert_eq!(t.nullability_at(stored, ps[2]), Unknown);
    assert_eq!(t.nullability_at(untouched, ps[3]), Unknown);
}

// ---- per-use const 0, primitive phis, and work bounds ----

#[test]
fn shared_zero_const_uses_per_site_const_use_in_phi_cast_and_null_test() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let types = ids.ty("Lfx/java/types/Types;");
    let mut b = Build::new(m);
    let ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    let (e, l, r, j) = diamond(&mut b);
    // Shared `const 0` with `TypeHint::Int32` (not `TypeHint::Null`): used as an int
    // argument AND as `null` in a 2-operand `if-eq`, a reference `CheckCast`, and a
    // reference `Phi`.
    let c0 = b.i32(e, 0);
    let int_call = call(
        &mut b,
        &ids,
        e,
        "Lfx/java/types/Types;->narrowInt(I)I",
        InvokeKind::Static,
        &[c0],
    );
    // 2-operand `if (ps[0] == c0) goto r else l`
    b.term(
        e,
        Terminator::If {
            cond: dexrs_ir::Cond::Eq,
            lhs: ps[0],
            rhs: Some(c0),
            then_: r,
            else_: l,
        },
    );
    let in_l = probe(&mut b, &ids, l, ps[0]);
    let in_r = probe(&mut b, &ids, r, ps[0]);
    let new_l = b.op(l, TypeHint::Exact(types), |dst| Op::NewInstance {
        dst,
        ty: types,
    });
    let cast_c0 = b.op(r, TypeHint::Exact(types), |dst| Op::CheckCast {
        dst,
        obj: c0,
        ty: types,
    });
    b.goto(l, j);
    b.goto(r, j);
    let (phi, phi_i) = b.phi(j, types_hint(&ids));
    let order: Vec<_> = b.b.preds(j).iter().map(|p| p.block).collect();
    let phi_args: Vec<_> = order
        .iter()
        .map(|&blk| if blk == l { new_l } else { c0 })
        .collect();
    b.b.set_phi_args(phi_i, &phi_args);
    let phi_c0_slot = u32::try_from(order.iter().position(|&blk| blk == r).unwrap()).unwrap();
    b.term(j, Terminator::Return(None));
    let ir = b.finish();
    dexrs_ir::verify(&ir).unwrap();
    let cast_site = site(ir.value(cast_c0).unwrap().def.inst().unwrap(), 0);
    let decl = kotlin_decl(&ids, m, 4, vec![]);
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());

    assert_eq!(t.value(c0), &Type::Prim(dexrs_model::Prim::Int));
    assert_eq!(
        t.const_use(int_call),
        Some(&Type::Prim(dexrs_model::Prim::Int))
    );
    assert_eq!(t.const_use(site(phi_i, phi_c0_slot)), Some(&Type::Null));
    assert_eq!(t.nullability_at(int_call, c0), NotNull);
    assert_eq!(t.nullability_at(site(phi_i, phi_c0_slot), c0), Nullable);
    assert_eq!(
        t.nullability(phi),
        Nullable,
        "phi(new, shared null) must be Nullable, not NotNull"
    );
    assert_eq!(t.nullability(cast_c0), Nullable);
    assert_eq!(t.nullability_at(cast_site, c0), Nullable);
    assert_eq!(t.nullability_at(in_l, ps[0]), NotNull);
    assert_eq!(t.nullability_at(in_r, ps[0]), Nullable);
}

#[test]
fn local_bound_null_constant_is_nullable_in_value_phi_and_if() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let types = ids.ty("Lfx/java/types/Types;");
    let mut b = Build::new(m);
    let ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    let (e, l, r, j) = diamond(&mut b);
    // `var s: Types? = null`: debug local binds `c0` (hint `Int32`) to `Type::Class(Types)`.
    let c0 = b.i32(e, 0);
    b.term(
        e,
        Terminator::If {
            cond: dexrs_ir::Cond::Eq,
            lhs: ps[0],
            rhs: Some(c0),
            then_: r,
            else_: l,
        },
    );
    let in_l = probe(&mut b, &ids, l, ps[0]);
    let in_r = probe(&mut b, &ids, r, ps[0]);
    let new_l = b.op(l, TypeHint::Exact(types), |dst| Op::NewInstance {
        dst,
        ty: types,
    });
    b.goto(l, j);
    b.goto(r, j);
    let (phi, phi_i) = b.phi(j, types_hint(&ids));
    let order: Vec<_> = b.b.preds(j).iter().map(|p| p.block).collect();
    let phi_args: Vec<_> = order
        .iter()
        .map(|&blk| if blk == l { new_l } else { c0 })
        .collect();
    b.b.set_phi_args(phi_i, &phi_args);
    b.term(j, Terminator::Return(None));
    let ir = b.finish();
    dexrs_ir::verify(&ir).unwrap();
    let mut decl = kotlin_decl(&ids, m, 4, vec![]);
    decl.locals = vec![Some(ids.class("Lfx/java/types/Types;"))];
    decl.bindings = vec![dexrs_ir::LocalBinding {
        local: dexrs_ir::LocalRangeId(0),
        value: c0,
        at: dexrs_model::CodeUnit(1),
    }];
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());

    assert_eq!(t.value(c0), &ids.class("Lfx/java/types/Types;"));
    assert_eq!(t.nullability(c0), Nullable);
    assert_eq!(t.nullability(phi), Nullable);
    assert_eq!(t.nullability_at(in_l, ps[0]), NotNull);
    assert_eq!(t.nullability_at(in_r, ps[0]), Nullable);
}

#[test]
fn primitive_phi_with_shared_null_hint_zero_stays_not_null() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method("Lfx/java/types/Types;->narrowInt(I)I");
    let mut b = Build::new(m);
    let x = b.param(TypeHint::Int32);
    let (e, l, r, j) = diamond(&mut b);
    // `const 0` with `TypeHint::Null` (from a reference call) shared with an `int` phi.
    let c0 = b.konst(e, ConstValue::I32(0), TypeHint::Null);
    let ref_call = probe(&mut b, &ids, e, c0);
    branch(&mut b, e, x, l, r);
    let five = b.i32(l, 5);
    b.goto(l, j);
    b.goto(r, j);
    let (phi, phi_i) = b.phi(j, TypeHint::Int32);
    let order: Vec<_> = b.b.preds(j).iter().map(|p| p.block).collect();
    let phi_args: Vec<_> = order
        .iter()
        .map(|&blk| if blk == l { five } else { c0 })
        .collect();
    b.b.set_phi_args(phi_i, &phi_args);
    let phi_c0_slot = u32::try_from(order.iter().position(|&blk| blk == r).unwrap()).unwrap();
    b.term(j, Terminator::Return(Some(phi)));
    let ir = b.finish();
    dexrs_ir::verify(&ir).unwrap();
    let mut decl = kotlin_decl(&ids, m, 1, vec![]);
    decl.params = vec![Type::Prim(dexrs_model::Prim::Int)];
    let t = kinfer(&p, &ir, &decl, &UnitSignatures::new());

    assert_eq!(t.value(phi), &Type::Prim(dexrs_model::Prim::Int));
    assert_eq!(
        t.nullability(phi),
        NotNull,
        "primitive phi must never be overwritten to Nullable"
    );
    assert_eq!(t.nullability(c0), Nullable);
    assert_eq!(t.nullability_at(ref_call, c0), Nullable);
    assert_eq!(t.nullability_at(site(phi_i, phi_c0_slot), c0), NotNull);
}

#[test]
fn switch_with_many_cases_is_charged_and_scales_linearly() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method("Lfx/java/types/Types;->narrowInt(I)I");

    let build_switch = |k: i32, with_phi: bool| {
        let mut b = Build::sized(m, 100, 100_000);
        let x = b.param(TypeHint::Int32);
        let e = b.block();
        let target = b.block();
        let cases: Vec<dexrs_ir::SwitchCase> = (0..k)
            .map(|key| dexrs_ir::SwitchCase { key, target })
            .collect();
        let table = b.b.add_switch_table(dexrs_ir::SwitchTable { cases });
        b.term(
            e,
            Terminator::Switch {
                key: x,
                table,
                default: target,
            },
        );
        if with_phi {
            let (phi, phi_i) = b.phi(target, TypeHint::Int32);
            let n = b.b.preds(target).len();
            b.b.set_phi_args(phi_i, &vec![x; n]);
            b.term(target, Terminator::Return(Some(phi)));
        } else {
            b.term(target, Terminator::Return(Some(x)));
        }
        let ir = b.finish();
        dexrs_ir::verify(&ir).unwrap();
        ir
    };

    let mut decl = kotlin_decl(&ids, m, 1, vec![]);
    decl.params = vec![Type::Prim(dexrs_model::Prim::Int)];
    let sigs = UnitSignatures::new();

    // Small budget must exhaust immediately on a large switch, even with empty states.
    let big = build_switch(4_000, false);
    let mut fuel = Fuel::new(100);
    let t = super::super::infer(&big, &p, &decl, &sigs, &mut fuel);
    assert!(t.nullability_exhausted());

    // With sufficient fuel, work scales linearly with case count (with or without a phi).
    for with_phi in [false, true] {
        let ir_a = build_switch(500, with_phi);
        let ir_b = build_switch(2_000, with_phi);
        let mut fa = Fuel::new(10_000_000);
        let ta = super::super::infer(&ir_a, &p, &decl, &sigs, &mut fa);
        assert!(!ta.nullability_exhausted());
        let work_a = 10_000_000 - fa.remaining();

        let mut fb = Fuel::new(10_000_000);
        let tb = super::super::infer(&ir_b, &p, &decl, &sigs, &mut fb);
        assert!(!tb.nullability_exhausted());
        let work_b = 10_000_000 - fb.remaining();

        assert!(
            work_b <= work_a * 6,
            "with_phi={with_phi}: expected linear scaling (4x), got work_a={work_a}, work_b={work_b}"
        );
    }
}

#[test]
fn zero_value_method_exhausts_dataflow_when_no_fuel_remains() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(CALLEE);
    let mut b = Build::new(m);
    let e = b.block();
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    assert!(ir.values.is_empty());
    let decl = DeclaredTypes {
        method: m,
        params: Vec::new(),
        ret: Type::Prim(dexrs_model::Prim::Void),
        locals: Vec::new(),
        bindings: Vec::new(),
        kotlin: Some(KotlinDecl::default()),
        ignored: Vec::new(),
    };
    let sigs = UnitSignatures::new();
    let mut probe_fuel = Fuel::new(1_000);
    let _ = super::super::infer(&ir, &p, &as_java(&decl), &sigs, &mut probe_fuel);
    let types_work = 1_000 - probe_fuel.remaining();
    let t = super::super::infer(&ir, &p, &decl, &sigs, &mut Fuel::new(types_work));
    assert!(!t.budget_exhausted());
    assert!(t.nullability_exhausted());
}

#[test]
fn many_kotlin_fields_are_indexed_with_first_entry_wins_and_charged() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method(STATIC4);
    let sfield = ids.field(SFIELD);
    let other_field = ids.field(FIELD);
    let mut b = Build::new(m);
    let e = b.block();
    let _ps: Vec<_> = (0..4).map(|_| b.param(types_hint(&ids))).collect();
    let mut gets = Vec::new();
    for _ in 0..64 {
        let g = b.op(e, TypeHint::Ref, |dst| Op::StaticGet {
            dst,
            kind: ElemKind::Object,
            field: sfield.into(),
        });
        gets.push(g);
    }
    let fallback = b.op(e, TypeHint::Ref, |dst| Op::StaticGet {
        dst,
        kind: ElemKind::Object,
        field: other_field.into(),
    });
    b.term(e, Terminator::Return(None));
    let ir = b.finish();

    // More than FIELD_INDEX_MIN entries, with duplicate entries for `sfield` (first wins).
    let mut fields: Vec<(FieldId, KotlinSlot)> = (10_000u32..10_500u32)
        .map(|i| (FieldId(i), slot(Unknown)))
        .collect();
    fields.push((sfield, slot(NotNull)));
    fields.push((sfield, slot(Nullable)));

    let mut decl = kotlin_decl(&ids, m, 4, vec![]);
    decl.kotlin.as_mut().unwrap().fields = fields;
    let sigs = sigs_with(&p, &ir, &[], &[(other_field, slot(Nullable))], vec![]);
    let t = kinfer(&p, &ir, &decl, &sigs);
    assert!(gets.iter().all(|&g| t.nullability(g) == NotNull));
    assert_eq!(t.nullability(fallback), Nullable);

    // Indexing the field list is charged: fuel for types + 100 (< 502 fields) must exhaust.
    let mut f = Fuel::new(1_000_000);
    let _ = super::super::infer(&ir, &p, &as_java(&decl), &sigs, &mut f);
    let types_work = 1_000_000 - f.remaining();
    let t = super::super::infer(&ir, &p, &decl, &sigs, &mut Fuel::new(types_work + 100));
    assert!(!t.budget_exhausted());
    assert!(t.nullability_exhausted());
    assert_eq!(t.nullability(gets[0]), NotNull, "base facts remain");
}

#[test]
fn signatures_builder_bounds_repeated_null_checks_and_exhausted_calls() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let a = ids.method(CALLEE);
    let c = ids.method(CHECK);
    let f = ids.field(FIELD);

    // Repeated single-element `null_checks` calls accumulate sorted & deduplicated.
    let mut b = UnitSignatures::builder(&p).with_limit(10_000);
    for i in (0u32..2_000).rev() {
        b.null_checks(vec![MethodId(i % 500)]);
    }
    let sigs = b.finish();
    assert!(!sigs.kotlin_exhausted());
    assert_eq!(sigs.null_checks().len(), 500);
    assert!(sigs.null_checks().windows(2).all(|w| w[0] < w[1]));

    // Once `kotlin_exhausted` is set, further `kotlin_methods`, `kotlin_fields`, and
    // `null_checks` calls return immediately without invoking closures or extending.
    let mut b = UnitSignatures::builder(&p).with_limit(100);
    b.add_callee(a, InvokeKind::Static);
    b.add_callee(c, InvokeKind::Static);
    b.add_field(f);
    b.null_checks((0u32..200).map(MethodId).collect());
    let calls = std::cell::Cell::new(0usize);
    for _ in 0..10 {
        b.kotlin_methods(&|_| {
            calls.set(calls.get() + 1);
            None
        });
        b.kotlin_fields(&|_| {
            calls.set(calls.get() + 1);
            None
        });
        b.null_checks(vec![a]);
    }
    assert_eq!(calls.get(), 0);
    let sigs = b.finish();
    assert!(sigs.kotlin_exhausted());
    assert!(sigs.null_checks().is_empty());

    // After declarations exhaust, `add_method` / `add_callee` / `add_field` do not grow
    // the Kotlin query sets.
    let mut b = UnitSignatures::builder(&p).with_limit(0);
    b.add_callee(a, InvokeKind::Static);
    assert!(b.work() > 0);
    for i in 0u32..1_000 {
        b.add_method(MethodId(10_000 + i));
        b.add_field(FieldId(10_000 + i));
    }
    let sigs = b.finish();
    assert!(sigs.budget_exhausted());
}
