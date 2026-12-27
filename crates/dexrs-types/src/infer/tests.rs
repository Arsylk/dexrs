//! Unit tests of inference over hand-built IR: every constraint row of `docs/TYPES.md`
//! §3, every repair of §4, the defaults and marks, local bindings (§3.1a) and the budget.
//! The ids come from the fixture programs (`java-types.dex`, `java-arrays.dex`), whose
//! symbols name the types, fields and methods the IR uses.

use std::sync::LazyLock;

use dexrs_ir::{
    BinOp, BlockId, CmpOp, Cond, ConstValue, ElemKind, Fuel, InstId, InvokeTarget, IrBuilder,
    LocalBinding, LocalRangeId, MethodIr, MethodMeta, NumKind, Op, Operands, Terminator, TypeHint,
    UnOp, ValueId,
};
use dexrs_model::{CodeUnit, Dex, FieldId, InvokeKind, MethodId, Prim, Program, Role, TypeId};

use crate::declared::DeclaredTypes;
use crate::lattice::{Candidates, Type};
use crate::sigs::UnitSignatures;
use crate::table::{Conversion, Marks, RepairKind, TypeTable, UseAt, UseSite};

fn bytes(name: &str) -> &'static [u8] {
    static TYPES: LazyLock<Vec<u8>> = LazyLock::new(|| read("java-types.dex"));
    static ARRAYS: LazyLock<Vec<u8>> = LazyLock::new(|| read("java-arrays.dex"));
    static GENERICS: LazyLock<Vec<u8>> = LazyLock::new(|| read("java-generics.dex"));
    static STRINGS: LazyLock<Vec<u8>> = LazyLock::new(|| read("java-strings.dex"));
    match name {
        "java-types.dex" => &TYPES,
        "java-generics.dex" => &GENERICS,
        "java-strings.dex" => &STRINGS,
        _ => &ARRAYS,
    }
}

fn read(name: &str) -> Vec<u8> {
    std::fs::read(dexrs_testkit::fixtures_dir().join(name)).unwrap()
}

fn program(name: &str) -> Program<'static> {
    let mut p = Program::new();
    p.add_dex(name, Dex::open(bytes(name)).unwrap(), Role::Primary)
        .unwrap();
    p.finish().unwrap();
    p
}

/// Ids of a fixture program, by descriptor.
struct Ids<'p> {
    p: &'p Program<'static>,
}

impl Ids<'_> {
    fn ty(&self, d: &str) -> TypeId {
        self.p
            .symbols()
            .lookup_type(d)
            .unwrap_or_else(|| panic!("no type {d}"))
    }
    fn method(&self, d: &str) -> MethodId {
        self.p
            .symbols()
            .lookup_method_desc(d)
            .unwrap_or_else(|| panic!("no method {d}"))
    }
    fn field(&self, d: &str) -> FieldId {
        self.p
            .symbols()
            .lookup_field_desc(d)
            .unwrap_or_else(|| panic!("no field {d}"))
    }
    fn class(&self, d: &str) -> Type {
        Type::class(self.ty(d))
    }
}

/// A method under construction: block `k` covers code units `1000 k ..`, and each
/// instruction takes the next unit of its block.
struct Build {
    b: IrBuilder,
    next: Vec<u32>,
    spacing: u32,
}

impl Build {
    fn new(method: MethodId) -> Self {
        Self::sized(method, 1000, 100_000)
    }

    /// A method whose blocks start `spacing` code units apart, `units` long: for the
    /// large methods of the work-bound tests.
    fn sized(method: MethodId, spacing: u32, units: u32) -> Self {
        let meta = MethodMeta {
            registers: 64,
            units,
            ..MethodMeta::default()
        };
        Self {
            b: IrBuilder::new(method, meta),
            next: Vec::new(),
            spacing,
        }
    }

    fn at_in(&mut self, blk: BlockId) -> CodeUnit {
        let n = &mut self.next[blk.index()];
        *n += 1;
        CodeUnit(*n)
    }

    fn block(&mut self) -> BlockId {
        let start = self.spacing * self.next.len() as u32;
        self.next.push(start);
        self.b.new_block(CodeUnit(start))
    }

    fn param(&mut self, hint: TypeHint) -> ValueId {
        self.b.new_param(hint)
    }

    fn konst(&mut self, blk: BlockId, value: ConstValue, hint: TypeHint) -> ValueId {
        self.op(blk, hint, |dst| Op::Const { dst, value })
    }

    fn i32(&mut self, blk: BlockId, n: i32) -> ValueId {
        self.konst(blk, ConstValue::I32(n), TypeHint::Int32)
    }

    fn op(&mut self, blk: BlockId, hint: TypeHint, f: impl FnOnce(ValueId) -> Op) -> ValueId {
        let v = self.b.new_value(hint);
        let at = self.at_in(blk);
        self.b.push_inst(blk, f(v), at);
        v
    }

    fn stmt(&mut self, blk: BlockId, op: Op) -> InstId {
        let at = self.at_in(blk);
        self.b.push_inst(blk, op, at)
    }

    fn args(&mut self, values: &[ValueId]) -> Operands {
        self.b.operands(values)
    }

    fn phi(&mut self, blk: BlockId, hint: TypeHint) -> (ValueId, InstId) {
        let v = self.b.new_value(hint);
        let start = self.b.block_start(blk).unwrap();
        let i = self.b.push_inst(
            blk,
            Op::Phi {
                dst: v,
                args: Operands::EMPTY,
            },
            start,
        );
        (v, i)
    }

    fn term(&mut self, blk: BlockId, t: Terminator) {
        let at = self.at_in(blk);
        self.b.set_term(blk, t, Some(at));
    }

    fn goto(&mut self, blk: BlockId, to: BlockId) {
        self.b.set_term(blk, Terminator::Goto(to), None);
    }

    fn finish(self) -> MethodIr {
        let ir = self.b.finish().unwrap();
        dexrs_ir::verify(&ir).unwrap();
        ir
    }
}

/// The blocks of a diamond: `entry`, `left`, `right` and `join`.
fn diamond(b: &mut Build) -> (BlockId, BlockId, BlockId, BlockId) {
    let entry = b.block();
    let left = b.block();
    let right = b.block();
    let join = b.block();
    (entry, left, right, join)
}

fn branch(b: &mut Build, entry: BlockId, cond: ValueId, left: BlockId, right: BlockId) {
    b.term(
        entry,
        Terminator::If {
            cond: Cond::Eq,
            lhs: cond,
            rhs: None,
            then_: right,
            else_: left,
        },
    );
}

fn declared(m: MethodId, params: Vec<Type>, ret: Type) -> DeclaredTypes {
    DeclaredTypes {
        method: m,
        params,
        ret,
        locals: Vec::new(),
        bindings: Vec::new(),
        kotlin: None,
        ignored: Vec::new(),
    }
}

fn infer(p: &Program<'_>, ir: &MethodIr, decl: &DeclaredTypes) -> TypeTable {
    let sigs = UnitSignatures::new();
    let t = super::infer(ir, p, decl, &sigs, &mut Fuel::new(1_000_000));
    assert!(!t.budget_exhausted());
    // Inference is deterministic.
    assert_eq!(
        super::infer(ir, p, decl, &sigs, &mut Fuel::new(1_000_000)),
        t
    );
    t
}

fn site(i: InstId, slot: u32) -> UseSite {
    UseSite {
        at: UseAt::Inst(i),
        slot,
    }
}

const fn prim(p: Prim) -> Type {
    Type::Prim(p)
}

/// The own method of the hand-built IR: any method id serves, since the declarations are
/// given by hand.
fn own(ids: &Ids<'_>) -> MethodId {
    ids.method("Lfx/java/types/Types;->narrowInt(I)I")
}

// ---- §3.1: constants ----

#[test]
fn one_constant_is_typed_per_use() {
    // d8 shares `const/4 v1, 1` between an int and a boolean use.
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let this = b.param(TypeHint::Exact(ids.ty("Lfx/java/types/Types;")));
    let one = b.i32(e, 1);
    let put_i = b.stmt(
        e,
        Op::InstancePut {
            kind: ElemKind::Int,
            obj: this,
            field: ids.field("Lfx/java/types/Types;->i:I"),
            value: one,
        },
    );
    let put_z = b.stmt(
        e,
        Op::InstancePut {
            kind: ElemKind::Boolean,
            obj: this,
            field: ids.field("Lfx/java/types/Types;->z:Z"),
            value: one,
        },
    );
    let put_c = b.stmt(
        e,
        Op::InstancePut {
            kind: ElemKind::Char,
            obj: this,
            field: ids.field("Lfx/java/types/Types;->c:C"),
            value: one,
        },
    );
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![ids.class("Lfx/java/types/Types;")],
        prim(Prim::Void),
    );
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.const_use(site(put_i, 1)), Some(&prim(Prim::Int)));
    assert_eq!(t.const_use(site(put_z, 1)), Some(&prim(Prim::Boolean)));
    assert_eq!(t.const_use(site(put_c, 1)), Some(&prim(Prim::Char)));
    assert!(t.repairs().is_empty());
}

#[test]
fn constants_typed_by_their_uses_and_unused_ones_default() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let this = b.param(TypeHint::Exact(ids.ty("Lfx/java/types/Types;")));
    let zero = b.i32(e, 0);
    let wide = b.konst(e, ConstValue::I64(0x4000_0000_0000_0000), TypeHint::Wide);
    let unused = b.i32(e, 7);
    let s_null = b.stmt(
        e,
        Op::InstancePut {
            kind: ElemKind::Object,
            obj: this,
            field: ids.field("Lfx/java/types/Types;->str:Ljava/lang/String;"),
            value: zero,
        },
    );
    let s_f = b.stmt(
        e,
        Op::InstancePut {
            kind: ElemKind::Int,
            obj: this,
            field: ids.field("Lfx/java/types/Types;->f:F"),
            value: zero,
        },
    );
    let s_d = b.stmt(
        e,
        Op::InstancePut {
            kind: ElemKind::Wide,
            obj: this,
            field: ids.field("Lfx/java/types/Types;->d:D"),
            value: wide,
        },
    );
    let s_l = b.stmt(
        e,
        Op::InstancePut {
            kind: ElemKind::Wide,
            obj: this,
            field: ids.field("Lfx/java/types/Types;->l:J"),
            value: wide,
        },
    );
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![ids.class("Lfx/java/types/Types;")],
        prim(Prim::Void),
    );
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.const_use(site(s_null, 1)), Some(&Type::Null));
    assert_eq!(t.const_use(site(s_f, 1)), Some(&prim(Prim::Float)));
    assert_eq!(t.const_use(site(s_d, 1)), Some(&prim(Prim::Double)));
    assert_eq!(t.const_use(site(s_l, 1)), Some(&prim(Prim::Long)));
    // An unused 32-bit constant defaults to int, marked.
    assert_eq!(t.value(unused), &prim(Prim::Int));
    assert!(t.marks(unused).contains(Marks::DEFAULTED));
    // A constant whose uses disagree defaults too; the uses keep their own types.
    assert!(t.marks(zero).contains(Marks::DEFAULTED));
    assert!(t.repairs().is_empty());
}

#[test]
fn a_constant_too_wide_for_a_narrow_slot_gets_a_narrowing_cast() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let this = b.param(TypeHint::Exact(ids.ty("Lfx/java/types/Types;")));
    let big = b.i32(e, 200);
    let put = b.stmt(
        e,
        Op::InstancePut {
            kind: ElemKind::Byte,
            obj: this,
            field: ids.field("Lfx/java/types/Types;->b:B"),
            value: big,
        },
    );
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![ids.class("Lfx/java/types/Types;")],
        prim(Prim::Void),
    );
    let t = infer(&p, &ir, &decl);
    let r = t.repair_at(site(put, 1)).expect("a repair");
    assert_eq!(r.kind, RepairKind::Narrowing);
    assert_eq!(r.conversion, Conversion::Narrow(Prim::Byte));
}

// ---- §3: arithmetic, conversions, compares ----

#[test]
fn int_arithmetic_takes_narrow_operands_and_gives_int() {
    // Types.byteOps: `(byte) (a + b)` over two byte parameters.
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method("Lfx/java/types/Types;->byteOps(BB)B");
    let mut b = Build::new(m);
    let e = b.block();
    let x = b.param(TypeHint::Exact(ids.ty("B")));
    let y = b.param(TypeHint::Exact(ids.ty("B")));
    let sum = b.op(e, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Add,
        kind: NumKind::Int,
        lhs: x,
        rhs: y,
    });
    let narrow = b.op(e, TypeHint::Prim(Prim::Byte), |dst| Op::Unary {
        dst,
        op: UnOp::IntToByte,
        src: sum,
    });
    b.term(e, Terminator::Return(Some(narrow)));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![prim(Prim::Byte), prim(Prim::Byte)],
        prim(Prim::Byte),
    );
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(sum), &prim(Prim::Int));
    assert_eq!(t.value(narrow), &prim(Prim::Byte));
    assert!(t.repairs().is_empty());
}

#[test]
fn long_shifts_take_an_int_amount_and_wide_arithmetic_is_exact() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method("Lfx/java/types/Types;->fromLong(J)D");
    let mut b = Build::new(m);
    let e = b.block();
    let x = b.param(TypeHint::Exact(ids.ty("J")));
    let amount = b.i32(e, 3);
    let shl = b.op(e, TypeHint::Wide, |dst| Op::Binary {
        dst,
        op: BinOp::Shl,
        kind: NumKind::Long,
        lhs: x,
        rhs: amount,
    });
    let two = b.konst(e, ConstValue::I64(2), TypeHint::Wide);
    let add = b.op(e, TypeHint::Wide, |dst| Op::Binary {
        dst,
        op: BinOp::Add,
        kind: NumKind::Long,
        lhs: shl,
        rhs: two,
    });
    let d = b.op(e, TypeHint::Prim(Prim::Double), |dst| Op::Unary {
        dst,
        op: UnOp::LongToDouble,
        src: add,
    });
    let half = b.konst(e, ConstValue::I64(0x3fe0_0000_0000_0000), TypeHint::Wide);
    let mul = b.op(e, TypeHint::Wide, |dst| Op::Binary {
        dst,
        op: BinOp::Mul,
        kind: NumKind::Double,
        lhs: d,
        rhs: half,
    });
    b.term(e, Terminator::Return(Some(mul)));
    let ir = b.finish();
    let decl = declared(m, vec![prim(Prim::Long)], prim(Prim::Double));
    let t = infer(&p, &ir, &decl);
    let shl_i = ir.value(shl).unwrap().def.inst().unwrap();
    assert_eq!(t.const_use(site(shl_i, 1)), Some(&prim(Prim::Int)));
    assert_eq!(t.value(shl), &prim(Prim::Long));
    let add_i = ir.value(add).unwrap().def.inst().unwrap();
    assert_eq!(t.const_use(site(add_i, 1)), Some(&prim(Prim::Long)));
    let mul_i = ir.value(mul).unwrap().def.inst().unwrap();
    assert_eq!(t.const_use(site(mul_i, 1)), Some(&prim(Prim::Double)));
    assert_eq!(t.value(mul), &prim(Prim::Double));
}

#[test]
fn unary_operators_and_conversions_type_source_and_result() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method("Lfx/java/types/Types;->charOps(CC)C");
    let mut b = Build::new(m);
    let e = b.block();
    let c = b.param(TypeHint::Exact(ids.ty("C")));
    let _c2 = b.param(TypeHint::Exact(ids.ty("C")));
    let neg = b.op(e, TypeHint::Int32, |dst| Op::Unary {
        dst,
        op: UnOp::NegInt,
        src: c,
    });
    let f = b.op(e, TypeHint::Prim(Prim::Float), |dst| Op::Unary {
        dst,
        op: UnOp::IntToFloat,
        src: neg,
    });
    let g = b.op(e, TypeHint::Prim(Prim::Float), |dst| Op::Unary {
        dst,
        op: UnOp::NegFloat,
        src: f,
    });
    let back = b.op(e, TypeHint::Prim(Prim::Int), |dst| Op::Unary {
        dst,
        op: UnOp::FloatToInt,
        src: g,
    });
    let ch = b.op(e, TypeHint::Prim(Prim::Char), |dst| Op::Unary {
        dst,
        op: UnOp::IntToChar,
        src: back,
    });
    b.term(e, Terminator::Return(Some(ch)));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![prim(Prim::Char), prim(Prim::Char)],
        prim(Prim::Char),
    );
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(neg), &prim(Prim::Int));
    assert_eq!(t.value(f), &prim(Prim::Float));
    assert_eq!(t.value(g), &prim(Prim::Float));
    assert_eq!(t.value(ch), &prim(Prim::Char));
    assert!(t.repairs().is_empty());
}

#[test]
fn compares_take_their_kind_and_give_int() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let x = b.param(TypeHint::Exact(ids.ty("I")));
    let zero = b.i32(e, 0);
    let c = b.op(e, TypeHint::Prim(Prim::Int), |dst| Op::Compare {
        dst,
        op: CmpOp::CmplFloat,
        lhs: zero,
        rhs: zero,
    });
    let sum = b.op(e, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Add,
        kind: NumKind::Int,
        lhs: c,
        rhs: x,
    });
    b.term(e, Terminator::Return(Some(sum)));
    let ir = b.finish();
    let decl = declared(m, vec![prim(Prim::Int)], prim(Prim::Int));
    let t = infer(&p, &ir, &decl);
    let ci = ir.value(c).unwrap().def.inst().unwrap();
    assert_eq!(t.const_use(site(ci, 0)), Some(&prim(Prim::Float)));
    assert_eq!(t.const_use(site(ci, 1)), Some(&prim(Prim::Float)));
    assert_eq!(t.value(c), &prim(Prim::Int));
    assert_eq!(t.value(sum), &prim(Prim::Int));
}

// ---- §3: boolean operators ----

#[test]
fn boolean_operators_stay_boolean_and_not_is_xor_with_one() {
    // Types.boolOps: `a & b`, and `!a` as `xor-int/lit8 a, 1`.
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method("Lfx/java/types/Types;->boolOps(ZZ)Z");
    let mut b = Build::new(m);
    let e = b.block();
    let x = b.param(TypeHint::Exact(ids.ty("Z")));
    let y = b.param(TypeHint::Exact(ids.ty("Z")));
    let and = b.op(e, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::And,
        kind: NumKind::Int,
        lhs: x,
        rhs: y,
    });
    let one = b.i32(e, 1);
    let not = b.op(e, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Xor,
        kind: NumKind::Int,
        lhs: and,
        rhs: one,
    });
    b.term(e, Terminator::Return(Some(not)));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![prim(Prim::Boolean), prim(Prim::Boolean)],
        prim(Prim::Boolean),
    );
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(and), &prim(Prim::Boolean));
    assert_eq!(t.value(not), &prim(Prim::Boolean));
    let xi = ir.value(not).unwrap().def.inst().unwrap();
    assert_eq!(t.const_use(site(xi, 1)), Some(&prim(Prim::Boolean)));
    assert!(t.repairs().is_empty());
}

#[test]
fn a_boolean_in_int_arithmetic_is_converted_exactly() {
    // R8 uses a boolean as an int: `z | 2`. The result is an int and the boolean
    // operand prints `(z ? 1 : 0)` (repair 3); `z != 0` on the int side would change it.
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    let two = b.i32(e, 2);
    let or = b.op(e, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Or,
        kind: NumKind::Int,
        lhs: z,
        rhs: two,
    });
    let add = b.op(e, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Add,
        kind: NumKind::Int,
        lhs: z,
        rhs: or,
    });
    b.term(e, Terminator::Return(Some(add)));
    let ir = b.finish();
    let decl = declared(m, vec![prim(Prim::Boolean)], prim(Prim::Int));
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(or), &prim(Prim::Int));
    assert_eq!(t.value(z), &prim(Prim::Boolean));
    let oi = ir.value(or).unwrap().def.inst().unwrap();
    let ai = ir.value(add).unwrap().def.inst().unwrap();
    for s in [site(oi, 0), site(ai, 0)] {
        let r = t.repair_at(s).expect("a repair");
        assert_eq!(r.kind, RepairKind::Boolean);
        assert_eq!(r.conversion, Conversion::BoolToInt);
    }
    assert!(t.marks(z).contains(Marks::REPAIRED));
}

#[test]
fn an_int_used_as_a_boolean_prints_a_test() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let x = b.param(TypeHint::Exact(ids.ty("I")));
    let one = b.i32(e, 1);
    let and = b.op(e, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::And,
        kind: NumKind::Int,
        lhs: x,
        rhs: one,
    });
    b.term(e, Terminator::Return(Some(and)));
    let ir = b.finish();
    let decl = declared(m, vec![prim(Prim::Int)], prim(Prim::Boolean));
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(and), &prim(Prim::Int));
    let r = t
        .repair_at(UseSite {
            at: UseAt::Term(BlockId(0)),
            slot: 0,
        })
        .expect("a repair");
    assert_eq!(r.conversion, Conversion::IntToBool);
}

// ---- §3: conditions and switches ----

#[test]
fn conditions_on_booleans_ints_and_references() {
    // Conditions.viaLocal / compareCompares: `if-eqz` on a boolean, `if-eq` on two
    // booleans; `if-lt` on ints; `if-eq` on two references.
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    let s = b.param(TypeHint::Exact(ids.ty("Ljava/lang/String;")));
    let (e, l, r, j) = diamond(&mut b);
    let t1 = b.op(e, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Xor,
        kind: NumKind::Int,
        lhs: z,
        rhs: z,
    });
    let zero = b.i32(e, 0);
    b.term(
        e,
        Terminator::If {
            cond: Cond::Eq,
            lhs: t1,
            rhs: Some(z),
            then_: r,
            else_: l,
        },
    );
    let five = b.i32(l, 5);
    b.term(
        l,
        Terminator::If {
            cond: Cond::Lt,
            lhs: five,
            rhs: Some(zero),
            then_: j,
            else_: r,
        },
    );
    b.term(
        r,
        Terminator::If {
            cond: Cond::Eq,
            lhs: s,
            rhs: Some(zero),
            then_: j,
            else_: j,
        },
    );
    b.term(j, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![prim(Prim::Boolean), ids.class("Ljava/lang/String;")],
        prim(Prim::Void),
    );
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(t1), &prim(Prim::Boolean));
    let term = |bl: BlockId, slot| UseSite {
        at: UseAt::Term(bl),
        slot,
    };
    assert_eq!(t.const_use(term(l, 0)), Some(&prim(Prim::Int)));
    assert_eq!(t.const_use(term(l, 1)), Some(&prim(Prim::Int)));
    assert_eq!(t.const_use(term(r, 1)), Some(&Type::Null));
    assert!(t.repairs().is_empty());
}

#[test]
fn a_switch_key_widens_to_int() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let c = b.param(TypeHint::Exact(ids.ty("C")));
    let e = b.block();
    let d = b.block();
    let table = b.b.add_switch_table(dexrs_ir::SwitchTable {
        cases: vec![dexrs_ir::SwitchCase { key: 1, target: d }],
    });
    b.term(
        e,
        Terminator::Switch {
            key: c,
            table,
            default: d,
        },
    );
    b.term(d, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(m, vec![prim(Prim::Char)], prim(Prim::Void));
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(c), &prim(Prim::Char));
    assert!(t.repairs().is_empty());
}

// ---- §3: arrays ----

#[test]
fn array_elements_follow_the_array_type() {
    // Arrays.scaleFloat / accumulateDouble / negateShort: `aget` serves float[],
    // `aget-wide` double[], `aput-short` a narrowing store.
    let p = program("java-arrays.dex");
    let ids = Ids { p: &p };
    let m = ids.method("Lfx/java/arrays/Arrays;->scaleFloat([FIF)F");
    let mut b = Build::new(m);
    let e = b.block();
    let fa = b.param(TypeHint::Exact(ids.ty("[F")));
    let k = b.param(TypeHint::Exact(ids.ty("F")));
    let zero = b.i32(e, 0);
    let x = b.op(e, TypeHint::Int32, |dst| Op::ArrayGet {
        dst,
        kind: ElemKind::Int,
        array: fa,
        index: zero,
    });
    let y = b.op(e, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Mul,
        kind: NumKind::Float,
        lhs: x,
        rhs: k,
    });
    let put = b.stmt(
        e,
        Op::ArrayPut {
            kind: ElemKind::Int,
            array: fa,
            index: zero,
            value: y,
        },
    );
    let one = b.i32(e, 1);
    let put_c = b.stmt(
        e,
        Op::ArrayPut {
            kind: ElemKind::Int,
            array: fa,
            index: zero,
            value: one,
        },
    );
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![Type::Array(Box::new(prim(Prim::Float))), prim(Prim::Float)],
        prim(Prim::Void),
    );
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(x), &prim(Prim::Float));
    assert_eq!(t.value(y), &prim(Prim::Float));
    assert_eq!(t.const_use(site(put_c, 2)), Some(&prim(Prim::Float)));
    assert_eq!(
        t.const_use(site(put, 1)),
        Some(&prim(Prim::Int)),
        "the index"
    );
    assert!(t.repairs().is_empty());
}

#[test]
fn wide_and_narrow_array_accesses() {
    let p = program("java-arrays.dex");
    let ids = Ids { p: &p };
    let m = own_arrays(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let da = b.param(TypeHint::Exact(ids.ty("[D")));
    let sa = b.param(TypeHint::Exact(ids.ty("[S")));
    let i = b.param(TypeHint::Exact(ids.ty("I")));
    let zero = b.i32(e, 0);
    let d = b.op(e, TypeHint::Wide, |dst| Op::ArrayGet {
        dst,
        kind: ElemKind::Wide,
        array: da,
        index: zero,
    });
    b.stmt(
        e,
        Op::ArrayPut {
            kind: ElemKind::Wide,
            array: da,
            index: zero,
            value: d,
        },
    );
    let s = b.op(e, TypeHint::Int32, |dst| Op::ArrayGet {
        dst,
        kind: ElemKind::Short,
        array: sa,
        index: zero,
    });
    let neg = b.op(e, TypeHint::Int32, |dst| Op::Unary {
        dst,
        op: UnOp::NegInt,
        src: s,
    });
    // `a[i] = -a[i]` without the int-to-short R8 can drop: a narrowing store (repair 5).
    let put = b.stmt(
        e,
        Op::ArrayPut {
            kind: ElemKind::Short,
            array: sa,
            index: i,
            value: neg,
        },
    );
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![
            Type::Array(Box::new(prim(Prim::Double))),
            Type::Array(Box::new(prim(Prim::Short))),
            prim(Prim::Int),
        ],
        prim(Prim::Void),
    );
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(d), &prim(Prim::Double));
    assert_eq!(t.value(s), &prim(Prim::Short));
    assert_eq!(t.value(neg), &prim(Prim::Int));
    let r = t.repair_at(site(put, 2)).expect("a narrowing repair");
    assert_eq!(r.kind, RepairKind::Narrowing);
    assert_eq!(r.conversion, Conversion::Narrow(Prim::Short));
}

fn own_arrays(ids: &Ids<'_>) -> MethodId {
    ids.method("Lfx/java/arrays/Arrays;->scaleFloat([FIF)F")
}

#[test]
fn object_arrays_give_their_component_and_lengths_are_int() {
    let p = program("java-arrays.dex");
    let ids = Ids { p: &p };
    let m = own_arrays(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let ss = b.param(TypeHint::Exact(ids.ty("[[Ljava/lang/String;")));
    let zero = b.i32(e, 0);
    let row = b.op(e, TypeHint::Ref, |dst| Op::ArrayGet {
        dst,
        kind: ElemKind::Object,
        array: ss,
        index: zero,
    });
    let cell = b.op(e, TypeHint::Ref, |dst| Op::ArrayGet {
        dst,
        kind: ElemKind::Object,
        array: row,
        index: zero,
    });
    let len = b.op(e, TypeHint::Prim(Prim::Int), |dst| Op::ArrayLength {
        dst,
        array: row,
    });
    let len_ty = ids.ty("[I");
    let n = b.op(e, TypeHint::Exact(len_ty), |dst| Op::NewArray {
        dst,
        ty: len_ty,
        len,
    });
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![Type::of_descriptor(p.symbols(), ids.ty("[[Ljava/lang/String;")).unwrap()],
        prim(Prim::Void),
    );
    let t = infer(&p, &ir, &decl);
    let string = ids.class("Ljava/lang/String;");
    assert_eq!(t.value(row), &Type::Array(Box::new(string.clone())));
    assert_eq!(t.value(cell), &string);
    assert_eq!(t.value(len), &prim(Prim::Int));
    assert_eq!(t.value(n), &Type::Array(Box::new(prim(Prim::Int))));
    assert!(!t.marks(cell).contains(Marks::WIDENED));
}

// ---- §3: fields, invokes, returns, allocations, casts ----

#[test]
fn calls_fields_and_allocations_give_exact_types() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let c = b.param(TypeHint::Exact(ids.ty("C")));
    let args = b.args(&[c]);
    let upper2 = b.op(e, TypeHint::Exact(ids.ty("C")), |dst| Op::Invoke {
        dst: Some(dst),
        kind: InvokeKind::Static,
        target: InvokeTarget::Method(ids.method("Ljava/lang/Character;->toUpperCase(C)C")),
        args,
    });
    let boxed_args = b.args(&[upper2]);
    let boxed = b.op(e, TypeHint::Exact(ids.ty("Ljava/lang/Character;")), |dst| {
        Op::Invoke {
            dst: Some(dst),
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(
                ids.method("Ljava/lang/Character;->valueOf(C)Ljava/lang/Character;"),
            ),
            args: boxed_args,
        }
    });
    let st = b.op(e, TypeHint::Exact(ids.ty("Z")), |dst| Op::StaticGet {
        dst,
        kind: ElemKind::Boolean,
        field: ids.field("Lfx/java/types/Types;->sz:Z").into(),
    });
    let str_ty = ids.ty("Ljava/lang/String;");
    let s = b.konst(
        e,
        ConstValue::String(p.symbols().lookup_string("Ljava/lang/String;").unwrap()),
        TypeHint::Exact(str_ty),
    );
    let obj_ty = ids.ty("Ljava/lang/Object;");
    let o = b.op(e, TypeHint::Exact(obj_ty), |dst| Op::NewInstance {
        dst,
        ty: obj_ty,
    });
    let inst = b.op(e, TypeHint::Prim(Prim::Boolean), |dst| Op::InstanceOf {
        dst,
        obj: o,
        ty: str_ty,
    });
    let cast = b.op(e, TypeHint::Exact(str_ty), |dst| Op::CheckCast {
        dst,
        obj: o,
        ty: str_ty,
    });
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(m, vec![prim(Prim::Char)], prim(Prim::Void));
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(upper2), &prim(Prim::Char));
    assert_eq!(t.value(boxed), &ids.class("Ljava/lang/Character;"));
    assert_eq!(t.value(st), &prim(Prim::Boolean));
    assert_eq!(t.value(s), &ids.class("Ljava/lang/String;"));
    assert_eq!(t.value(o), &ids.class("Ljava/lang/Object;"));
    assert_eq!(t.value(inst), &prim(Prim::Boolean));
    assert_eq!(t.value(cast), &ids.class("Ljava/lang/String;"));
    assert_eq!(t.nullability(o), crate::Nullability::NotNull);
    assert_eq!(t.nullability(s), crate::Nullability::NotNull);
}

#[test]
fn a_reference_that_misses_its_slot_gets_a_cast() {
    // R8 drops check-casts its analysis proves: an Object stored into a String field
    // needs `(String) o` (repair 2).
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let this = b.param(TypeHint::Exact(ids.ty("Lfx/java/types/Types;")));
    let o = b.op(e, TypeHint::Exact(ids.ty("Ljava/lang/Object;")), |dst| {
        Op::InstanceGet {
            dst,
            kind: ElemKind::Object,
            obj: this,
            field: ids.field("Lfx/java/types/Types;->o:Ljava/lang/Object;"),
        }
    });
    let put = b.stmt(
        e,
        Op::InstancePut {
            kind: ElemKind::Object,
            obj: this,
            field: ids.field("Lfx/java/types/Types;->str:Ljava/lang/String;"),
            value: o,
        },
    );
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![ids.class("Lfx/java/types/Types;")],
        prim(Prim::Void),
    );
    let t = infer(&p, &ir, &decl);
    let r = t.repair_at(site(put, 1)).expect("a cast");
    assert_eq!(r.kind, RepairKind::RefCast);
    assert_eq!(
        r.conversion,
        Conversion::Cast(ids.class("Ljava/lang/String;"))
    );
    assert!(t.marks(o).contains(Marks::REPAIRED));
}

#[test]
fn returns_and_narrow_returns() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let x = b.param(TypeHint::Exact(ids.ty("I")));
    b.term(e, Terminator::Return(Some(x)));
    let ir = b.finish();
    // An int returned from a method declared to return a char: `(char) x` (repair 5).
    let decl = declared(m, vec![prim(Prim::Int)], prim(Prim::Char));
    let t = infer(&p, &ir, &decl);
    let r = t
        .repair_at(UseSite {
            at: UseAt::Term(BlockId(0)),
            slot: 0,
        })
        .expect("a narrowing return");
    assert_eq!(r.conversion, Conversion::Narrow(Prim::Char));
}

// ---- §3: phis and repair 4 ----

#[test]
fn a_phi_of_zeros_becomes_a_constant_typed_at_each_use() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    let (e, l, r, j) = diamond(&mut b);
    branch(&mut b, e, z, l, r);
    let zeros = [b.i32(l, 0), b.i32(r, 0)];
    let one = b.i32(r, 1);
    b.goto(l, j);
    b.goto(r, j);
    let (all, alli) = b.phi(j, TypeHint::Int32);
    let (some, somei) = b.phi(j, TypeHint::Int32);
    b.b.set_phi_args(alli, &zeros);
    b.b.set_phi_args(somei, &[zeros[0], one]);
    // Read as an int and as a reference: one value has no such type.
    let sum = b.op(j, TypeHint::Prim(Prim::Int), |dst| Op::Binary {
        dst,
        op: BinOp::Add,
        kind: NumKind::Int,
        lhs: all,
        rhs: some,
    });
    let _ = sum;
    b.term(j, Terminator::Return(Some(all)));
    let mut ir = b.finish();
    assert_eq!(crate::fold_zero_phis(&mut ir), 1);
    dexrs_ir::verify(&ir).unwrap();
    assert!(matches!(ir.inst(alli).unwrap().op, Op::Const { dst, .. } if dst == all));
    assert!(ir.inst(somei).unwrap().op.is_phi());
    assert_eq!(crate::fold_zero_phis(&mut ir), 0);
    let decl = declared(
        m,
        vec![prim(Prim::Boolean)],
        ids.class("Ljava/lang/String;"),
    );
    let t = infer(&p, &ir, &decl);
    let add = ir.value(sum).unwrap().def.inst().unwrap();
    assert_eq!(
        t.const_use(UseSite {
            at: UseAt::Inst(add),
            slot: 0
        }),
        Some(&prim(Prim::Int))
    );
    assert_eq!(
        t.const_use(UseSite {
            at: UseAt::Term(j),
            slot: 0
        }),
        Some(&Type::Null)
    );
}

#[test]
fn phis_join_their_operands() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let bp = b.param(TypeHint::Exact(ids.ty("B")));
    let sp = b.param(TypeHint::Exact(ids.ty("S")));
    let cp = b.param(TypeHint::Exact(ids.ty("C")));
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    let s = b.param(TypeHint::Exact(ids.ty("Ljava/lang/String;")));
    let (e, l, r, j) = diamond(&mut b);
    branch(&mut b, e, z, l, r);
    let null = b.konst(l, ConstValue::I32(0), TypeHint::Int32);
    b.goto(l, j);
    b.goto(r, j);
    let (bs, bsi) = b.phi(j, TypeHint::Int32);
    let (bc, bci) = b.phi(j, TypeHint::Int32);
    let (sn, sni) = b.phi(j, TypeHint::Ref);
    let (cc, cci) = b.phi(j, TypeHint::Int32);
    b.b.set_phi_args(bsi, &[bp, sp]);
    b.b.set_phi_args(bci, &[bp, cp]);
    b.b.set_phi_args(sni, &[null, s]);
    let seven = b.i32(e, 7);
    b.b.set_phi_args(cci, &[seven, cp]);
    b.term(j, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![
            prim(Prim::Byte),
            prim(Prim::Short),
            prim(Prim::Char),
            prim(Prim::Boolean),
            ids.class("Ljava/lang/String;"),
        ],
        prim(Prim::Void),
    );
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(bs), &prim(Prim::Short), "byte ⊔ short");
    assert_eq!(t.value(bc), &prim(Prim::Int), "byte ⊔ char");
    assert_eq!(
        t.value(sn),
        &ids.class("Ljava/lang/String;"),
        "null ⊔ String"
    );
    // A constant operand takes the phi's type at its position.
    assert_eq!(t.value(cc), &prim(Prim::Char));
    assert_eq!(t.const_use(site(cci, 0)), Some(&prim(Prim::Char)));
    assert_eq!(t.const_use(site(sni, 0)), Some(&Type::Null));
    assert!(t.repairs().is_empty());
}

#[test]
fn a_phi_of_a_boolean_and_an_int_is_split_at_the_merge() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    let x = b.param(TypeHint::Exact(ids.ty("I")));
    let (e, l, r, j) = diamond(&mut b);
    branch(&mut b, e, z, l, r);
    b.goto(l, j);
    b.goto(r, j);
    let (v, vi) = b.phi(j, TypeHint::Int32);
    b.b.set_phi_args(vi, &[z, x]);
    b.term(j, Terminator::Return(Some(v)));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![prim(Prim::Boolean), prim(Prim::Int)],
        prim(Prim::Int),
    );
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(v), &prim(Prim::Int));
    let r = t.repair_at(site(vi, 0)).expect("a split");
    assert_eq!(r.kind, RepairKind::PhiSplit);
    assert_eq!(r.conversion, Conversion::BoolToInt);
    assert!(t.marks(v).contains(Marks::REPAIRED));
}

#[test]
fn phis_of_references_join_through_the_hierarchy() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    let s = b.param(TypeHint::Exact(ids.ty("Ljava/lang/String;")));
    let o = b.param(TypeHint::Exact(ids.ty("Ljava/lang/Object;")));
    let (e, l, r, j) = diamond(&mut b);
    branch(&mut b, e, z, l, r);
    b.goto(l, j);
    b.goto(r, j);
    let (v, vi) = b.phi(j, TypeHint::Ref);
    b.b.set_phi_args(vi, &[s, o]);
    b.term(j, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![
            prim(Prim::Boolean),
            ids.class("Ljava/lang/String;"),
            ids.class("Ljava/lang/Object;"),
        ],
        prim(Prim::Void),
    );
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(v), &ids.class("Ljava/lang/Object;"));
    assert!(!t.marks(v).contains(Marks::WIDENED));
}

#[test]
fn an_int_family_phi_with_no_narrowing_use_defaults_to_int() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    let (e, l, r, j) = diamond(&mut b);
    branch(&mut b, e, z, l, r);
    let a = b.i32(l, 3);
    let c = b.i32(r, 4);
    b.goto(l, j);
    b.goto(r, j);
    let (v, vi) = b.phi(j, TypeHint::Int32);
    b.b.set_phi_args(vi, &[a, c]);
    let sum = b.op(j, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Add,
        kind: NumKind::Int,
        lhs: v,
        rhs: v,
    });
    b.term(j, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(m, vec![prim(Prim::Boolean)], prim(Prim::Void));
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(v), &prim(Prim::Int));
    assert!(t.marks(v).contains(Marks::DEFAULTED));
    assert_eq!(t.value(sum), &prim(Prim::Int));
    assert!(!t.marks(sum).contains(Marks::DEFAULTED));
    // A phi of 0 and 1 tested only against zero reads as a boolean.
    let mut b = Build::new(m);
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    let (e, l, r, j) = diamond(&mut b);
    branch(&mut b, e, z, l, r);
    let a = b.i32(l, 0);
    let c = b.i32(r, 1);
    b.goto(l, j);
    b.goto(r, j);
    let (v, vi) = b.phi(j, TypeHint::Int32);
    b.b.set_phi_args(vi, &[a, c]);
    let end = b.block();
    b.term(
        j,
        Terminator::If {
            cond: Cond::Eq,
            lhs: v,
            rhs: None,
            then_: end,
            else_: end,
        },
    );
    b.term(end, Terminator::Return(None));
    let ir = b.finish();
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(v), &prim(Prim::Boolean));
    assert!(t.marks(v).contains(Marks::DEFAULTED));
}

// ---- §3: monitors, throws, exceptions ----

#[test]
fn monitors_take_references_and_throws_throwables() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let o = b.param(TypeHint::Exact(ids.ty("Ljava/lang/Object;")));
    b.stmt(e, Op::MonitorEnter { obj: o });
    b.stmt(e, Op::MonitorExit { obj: o });
    // An Object thrown needs a cast to Throwable.
    b.term(e, Terminator::Throw(o));
    let ir = b.finish();
    let decl = declared(m, vec![ids.class("Ljava/lang/Object;")], prim(Prim::Void));
    let t = infer(&p, &ir, &decl);
    let r = t
        .repair_at(UseSite {
            at: UseAt::Term(BlockId(0)),
            slot: 0,
        })
        .expect("a cast to Throwable");
    assert_eq!(
        r.conversion,
        Conversion::Cast(Type::class(p.throwable_type()))
    );
}

// ---- §3, the last row and §3.1a: local bindings ----

#[test]
fn declared_locals_decide_open_values_and_lose_to_exact_ones() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    let o = b.param(TypeHint::Exact(ids.ty("Ljava/lang/Object;")));
    let (e, l, r, j) = diamond(&mut b);
    branch(&mut b, e, z, l, r);
    let a = b.i32(l, 65);
    let c = b.i32(r, 66);
    b.goto(l, j);
    b.goto(r, j);
    let (v, vi) = b.phi(j, TypeHint::Int32);
    b.b.set_phi_args(vi, &[a, c]);
    let s_ty = ids.ty("Ljava/lang/String;");
    let cast = b.op(j, TypeHint::Exact(s_ty), |dst| Op::CheckCast {
        dst,
        obj: o,
        ty: s_ty,
    });
    b.term(j, Terminator::Return(None));
    let ir = b.finish();
    let mut decl = declared(
        m,
        vec![prim(Prim::Boolean), ids.class("Ljava/lang/Object;")],
        prim(Prim::Void),
    );
    // l0: `char v` holds the phi; l1: `Object k` holds the cast (wider: wins);
    // l2: a stale `int` range holds the cast (conflicts: loses, marked).
    decl.locals = vec![
        Some(prim(Prim::Char)),
        Some(ids.class("Ljava/lang/Object;")),
        Some(prim(Prim::Int)),
    ];
    decl.bindings = vec![
        LocalBinding {
            local: LocalRangeId(0),
            value: v,
            at: CodeUnit(10),
        },
        LocalBinding {
            local: LocalRangeId(1),
            value: cast,
            at: CodeUnit(12),
        },
    ];
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(v), &prim(Prim::Char));
    assert!(!t.marks(v).contains(Marks::DEFAULTED));
    let vi_site = site(vi, 0);
    assert_eq!(t.const_use(vi_site), Some(&prim(Prim::Char)));
    assert_eq!(t.value(cast), &ids.class("Ljava/lang/Object;"));
    assert_eq!(t.owner(v), Some(LocalRangeId(0)));
    // A declared primitive that contradicts an exact reference loses.
    decl.bindings = vec![LocalBinding {
        local: LocalRangeId(2),
        value: cast,
        at: CodeUnit(12),
    }];
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(cast), &ids.class("Ljava/lang/String;"));
    assert!(t.marks(cast).contains(Marks::DECLARED_CONFLICT));
}

#[test]
fn a_value_bound_by_several_locals_belongs_to_the_first() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let h = b.param(TypeHint::Exact(ids.ty("Ljava/lang/String;")));
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let mut decl = declared(m, vec![ids.class("Ljava/lang/String;")], prim(Prim::Void));
    // `String h` from 0, `Object k = h;` from 5, `CharSequence q = h;` from 5 too.
    decl.locals = vec![
        Some(ids.class("Ljava/lang/String;")),
        Some(ids.class("Ljava/lang/Object;")),
        Some(ids.class("Ljava/lang/CharSequence;")),
    ];
    decl.bindings = vec![
        LocalBinding {
            local: LocalRangeId(0),
            value: h,
            at: CodeUnit(0),
        },
        LocalBinding {
            local: LocalRangeId(1),
            value: h,
            at: CodeUnit(5),
        },
        LocalBinding {
            local: LocalRangeId(2),
            value: h,
            at: CodeUnit(5),
        },
    ];
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.owner(h), Some(LocalRangeId(0)));
    assert_eq!(t.value(h), &ids.class("Ljava/lang/String;"));
    let copies: Vec<(LocalRangeId, u32)> = t.copies().iter().map(|c| (c.local, c.at.0)).collect();
    assert_eq!(copies, [(LocalRangeId(1), 5), (LocalRangeId(2), 5)]);
    assert_eq!(t.copies()[0].ty, Some(ids.class("Ljava/lang/Object;")));
}

/// `Types.casts(Object o, Object p, Object q, Object r)` as d8 `--release` and R8 build
/// it: each check-cast writes its parameter's register, so the parameter's `Object`
/// range, which spans the method, binds the cast as well. Returns the IR, the four casts,
/// the array-length instructions and the bindings (parameter, then cast, per local).
fn casts_ir(ids: &Ids<'_>) -> (MethodIr, [ValueId; 4], [InstId; 2], Vec<LocalBinding>) {
    let m = ids.method(
        "Lfx/java/types/Types;->casts(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)I",
    );
    let mut b = Build::new(m);
    let e = b.block();
    let obj = TypeHint::Exact(ids.ty("Ljava/lang/Object;"));
    let params: Vec<ValueId> = (0..4).map(|_| b.param(obj)).collect();
    let targets = [
        "Ljava/lang/String;",
        "Ljava/lang/CharSequence;",
        "[I",
        "[Ljava/lang/String;",
    ];
    let casts: Vec<ValueId> = params
        .iter()
        .zip(targets)
        .map(|(&o, d)| {
            let ty = ids.ty(d);
            b.op(e, TypeHint::Exact(ty), |dst| Op::CheckCast {
                dst,
                obj: o,
                ty,
            })
        })
        .collect();
    let int = TypeHint::Exact(ids.ty("I"));
    let mut lengths = Vec::new();
    let mut calls = Vec::new();
    for (k, desc) in [
        "Ljava/lang/String;->length()I",
        "Ljava/lang/CharSequence;->length()I",
    ]
    .into_iter()
    .enumerate()
    {
        let args = b.args(&[casts[k]]);
        let kind = if k == 0 {
            InvokeKind::Virtual
        } else {
            InvokeKind::Interface
        };
        calls.push(b.op(e, int, |dst| Op::Invoke {
            dst: Some(dst),
            kind,
            target: InvokeTarget::Method(ids.method(desc)),
            args,
        }));
    }
    let mut sum = b.op(e, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Add,
        kind: NumKind::Int,
        lhs: calls[0],
        rhs: calls[1],
    });
    for &array in &casts[2..] {
        let len = b.op(e, TypeHint::Prim(Prim::Int), |dst| Op::ArrayLength {
            dst,
            array,
        });
        lengths.push(len);
        let prev = sum;
        sum = b.op(e, TypeHint::Int32, |dst| Op::Binary {
            dst,
            op: BinOp::Add,
            kind: NumKind::Int,
            lhs: prev,
            rhs: len,
        });
    }
    b.term(e, Terminator::Return(Some(sum)));
    let ir = b.finish();
    let lengths: Vec<InstId> = lengths
        .iter()
        .map(|&v| ir.value(v).unwrap().def.inst().unwrap())
        .collect();
    let mut bindings = Vec::new();
    for k in 0..4u32 {
        bindings.push(LocalBinding {
            local: LocalRangeId(k),
            value: params[k as usize],
            at: CodeUnit(0),
        });
        bindings.push(LocalBinding {
            local: LocalRangeId(k),
            value: casts[k as usize],
            at: CodeUnit(2 * k + 2),
        });
    }
    (
        ir,
        [casts[0], casts[1], casts[2], casts[3]],
        [lengths[0], lengths[1]],
        bindings,
    )
}

#[test]
fn a_parameter_range_does_not_widen_a_cast_that_reuses_its_register() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let (ir, casts, lengths, bindings) = casts_ir(&ids);
    let object = ids.class("Ljava/lang/Object;");
    let mut decl = declared(ir.method, vec![object.clone(); 4], prim(Prim::Int));
    decl.locals = vec![Some(object.clone()); 4];
    decl.bindings = bindings.clone();
    let t = infer(&p, &ir, &decl);
    let int_array = Type::Array(Box::new(prim(Prim::Int)));
    let string = ids.class("Ljava/lang/String;");
    assert_eq!(t.value(casts[0]), &string);
    assert_eq!(t.value(casts[1]), &ids.class("Ljava/lang/CharSequence;"));
    assert_eq!(t.value(casts[2]), &int_array);
    assert_eq!(t.value(casts[3]), &Type::Array(Box::new(string)));
    // `String s = (String) o; .. s.length() + .. + ints.length`: nothing to repair, and
    // each cast keeps its owner (the parameter's range, which names it).
    assert!(t.repairs().is_empty(), "{:?}", t.repairs());
    for (k, &c) in casts.iter().enumerate() {
        assert_eq!(t.owner(c), Some(LocalRangeId(k as u32)));
        assert!(t.marks(c).is_empty(), "{:?}", t.marks(c));
    }
    // The same locals without the parameters bound are not parameter ranges: `Object k =
    // (String) o;` keeps its declared type, and each use the declared type does not meet
    // is cast (repair 2), the array accesses included: `((int[]) k).length`.
    decl.bindings = bindings.into_iter().filter(|b| b.at.0 > 0).collect();
    let t = infer(&p, &ir, &decl);
    for &c in &casts {
        assert_eq!(t.value(c), &object);
        assert!(t.marks(c).contains(Marks::REPAIRED));
    }
    let r = t
        .repair_at(site(lengths[0], 0))
        .expect("a cast at array-length");
    assert_eq!(r.kind, RepairKind::RefCast);
    assert_eq!(r.conversion, Conversion::Cast(int_array));
    let r = t
        .repair_at(site(lengths[1], 0))
        .expect("a cast at array-length");
    assert_eq!(
        r.conversion,
        Conversion::Cast(Type::Array(Box::new(ids.class("Ljava/lang/String;"))))
    );
    assert_eq!(t.repairs().len(), 4, "{:?}", t.repairs());
}

#[test]
fn a_parameter_range_keeps_a_declared_type_with_the_cast_erasure() {
    // A cast to the erasure of the declared type is no new variable (`Class<?> c =
    // (Class) o;` reusing `o`'s register): the declared type still applies, where a
    // proper supertype (`Object`) does not.
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = ids.method("Lfx/java/types/Types;->instanceTests(Ljava/lang/Object;)I");
    let mut b = Build::new(m);
    let e = b.block();
    let o = b.param(TypeHint::Exact(ids.ty("Ljava/lang/Object;")));
    let class_ty = ids.ty("Ljava/lang/Class;");
    let c = b.op(e, TypeHint::Exact(class_ty), |dst| Op::CheckCast {
        dst,
        obj: o,
        ty: class_ty,
    });
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let object = ids.class("Ljava/lang/Object;");
    let wildcard = Type::Class {
        ty: class_ty,
        args: vec![crate::lattice::TypeArg::Wildcard(None)].into(),
    };
    let mut decl = declared(m, vec![object.clone()], prim(Prim::Int));
    decl.bindings = vec![
        LocalBinding {
            local: LocalRangeId(0),
            value: o,
            at: CodeUnit(0),
        },
        LocalBinding {
            local: LocalRangeId(0),
            value: c,
            at: CodeUnit(2),
        },
    ];
    decl.locals = vec![Some(wildcard.clone())];
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(c), &wildcard);
    decl.locals = vec![Some(object)];
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(c), &Type::class(class_ty));
    assert_eq!(t.owner(c), Some(LocalRangeId(0)));
}

/// `Arrays.lengthOfAny(Object o)` reusing `o`'s register: an `int[]` allocation read by
/// `array-length` and `aget`, then a phi of two `byte[]` allocations (hint `Ref`) read by
/// `aget-byte`. Returns the IR, `o`, the `int[]`, the phi, and the three accesses
/// (`array-length`, `aget`, `aget-byte`) with the values the two reads give.
fn widened_arrays_ir(ids: &Ids<'_>) -> (MethodIr, [ValueId; 5], [InstId; 3]) {
    let m = ids.method("Lfx/java/arrays/Arrays;->lengthOfAny(Ljava/lang/Object;)I");
    let mut b = Build::new(m);
    let o = b.param(TypeHint::Exact(ids.ty("Ljava/lang/Object;")));
    let (e, l, r, j) = diamond(&mut b);
    let three = b.i32(e, 3);
    let int_ty = ids.ty("[I");
    let ints = b.op(e, TypeHint::Exact(int_ty), |dst| Op::NewArray {
        dst,
        ty: int_ty,
        len: three,
    });
    let len = b.op(e, TypeHint::Prim(Prim::Int), |dst| Op::ArrayLength {
        dst,
        array: ints,
    });
    let zero = b.i32(e, 0);
    let x = b.op(e, TypeHint::Int32, |dst| Op::ArrayGet {
        dst,
        kind: ElemKind::Int,
        array: ints,
        index: zero,
    });
    branch(&mut b, e, len, l, r);
    let byte_ty = ids.ty("[B");
    let left = b.op(l, TypeHint::Exact(byte_ty), |dst| Op::NewArray {
        dst,
        ty: byte_ty,
        len: three,
    });
    let right = b.op(r, TypeHint::Exact(byte_ty), |dst| Op::NewArray {
        dst,
        ty: byte_ty,
        len: three,
    });
    b.goto(l, j);
    b.goto(r, j);
    let (bytes, bi) = b.phi(j, TypeHint::Ref);
    b.b.set_phi_args(bi, &[left, right]);
    let one = b.i32(j, 1);
    let y = b.op(j, TypeHint::Int32, |dst| Op::ArrayGet {
        dst,
        kind: ElemKind::Byte,
        array: bytes,
        index: one,
    });
    let sum = b.op(j, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Add,
        kind: NumKind::Int,
        lhs: x,
        rhs: y,
    });
    b.term(j, Terminator::Return(Some(sum)));
    let ir = b.finish();
    let inst = |v: ValueId| ir.value(v).unwrap().def.inst().unwrap();
    let accesses = [inst(len), inst(x), inst(y)];
    (ir, [o, ints, bytes, x, y], accesses)
}

/// The bindings of local `l0` to `values` at their code units.
fn bind_l0(values: &[(ValueId, u32)]) -> Vec<LocalBinding> {
    values
        .iter()
        .map(|&(value, at)| LocalBinding {
            local: LocalRangeId(0),
            value,
            at: CodeUnit(at),
        })
        .collect()
}

#[test]
fn a_stale_parameter_range_gives_way_to_the_arrays_its_definitions_give() {
    // d8 `--release` and R8 keep only the parameter's `Object` range, over the whole
    // method, and reuse its register for an allocation and for a phi of allocations
    // (`int[] ints = new int[3]; .. byte[] bytes = c ? new byte[3] : new byte[3];`). Each
    // value keeps its owner but takes the type its definition gives, so every access
    // reads an array and nothing is cast.
    let p = program("java-arrays.dex");
    let ids = Ids { p: &p };
    let (ir, [o, ints, bytes, x, y], _) = widened_arrays_ir(&ids);
    let object = ids.class("Ljava/lang/Object;");
    let mut decl = declared(ir.method, vec![object.clone()], prim(Prim::Int));
    decl.locals = vec![Some(object.clone())];
    decl.bindings = bind_l0(&[(o, 0), (ints, 3), (bytes, 3000)]);
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(o), &object);
    assert_eq!(t.value(ints), &Type::Array(Box::new(prim(Prim::Int))));
    assert_eq!(t.value(bytes), &Type::Array(Box::new(prim(Prim::Byte))));
    assert!(t.repairs().is_empty(), "{:?}", t.repairs());
    for v in [ints, bytes] {
        assert_eq!(t.owner(v), Some(LocalRangeId(0)));
        assert!(t.marks(v).is_empty(), "{:?}", t.marks(v));
    }
    assert_eq!(t.value(x), &prim(Prim::Int));
    assert_eq!(t.value(y), &prim(Prim::Byte));
}

#[test]
fn an_array_access_on_a_widened_value_is_cast_to_the_array_its_definition_proves() {
    // An `Object` local that is not a parameter's range (`Object k = new int[3];`, where
    // the declared type applies) binds an allocation and a phi of allocations: each array
    // access casts the value back (repair 2), to what the definition proves or, for a
    // byte access through a merge, to what the verifier proves.
    let p = program("java-arrays.dex");
    let ids = Ids { p: &p };
    let (ir, [_, ints, bytes, x, y], [len_i, get_i, byte_i]) = widened_arrays_ir(&ids);
    let object = ids.class("Ljava/lang/Object;");
    let mut decl = declared(ir.method, vec![object.clone()], prim(Prim::Int));
    decl.locals = vec![Some(object.clone())];
    decl.bindings = bind_l0(&[(ints, 3), (bytes, 3000)]);
    let t = infer(&p, &ir, &decl);
    let int_array = Type::Array(Box::new(prim(Prim::Int)));
    let byte_array = Type::Array(Box::new(prim(Prim::Byte)));
    // Neither is a cast: the declared type applies.
    assert_eq!(t.value(ints), &object);
    assert_eq!(t.value(bytes), &object);
    for (i, want) in [
        (len_i, &int_array),
        (get_i, &int_array),
        (byte_i, &byte_array),
    ] {
        let r = t.repair_at(site(i, 0)).expect("a cast at the array access");
        assert_eq!(r.kind, RepairKind::RefCast);
        assert_eq!(r.conversion, Conversion::Cast(want.clone()));
    }
    assert!(t.marks(ints).contains(Marks::REPAIRED));
    assert!(t.marks(bytes).contains(Marks::REPAIRED));
    // The element follows the array the access is cast to.
    assert_eq!(t.value(x), &prim(Prim::Int));
    assert!(!t.marks(x).contains(Marks::DEFAULTED));
    assert_eq!(t.value(y), &prim(Prim::Byte));
    // Unbound, the same values are what their definitions give, and nothing is cast.
    decl.bindings.clear();
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(ints), &int_array);
    assert_eq!(t.value(bytes), &byte_array);
    assert!(t.repairs().is_empty(), "{:?}", t.repairs());
}

#[test]
fn a_stale_parameter_range_gives_way_to_a_phi_of_arrays_with_different_hints() {
    // `static int a7(Object o, int[][] m, int n) { o.hashCode(); int[] a = mk(n); int s =
    // 0; while (s < 10) { s += a[0] + 1; a = m[s % 2]; } return s; }` built by d8
    // `--release`: the loop's phi of the call's `int[]` (hint `Exact`) and of an
    // `aget-object` (hint `Ref`) has hint `Ref`, and `o`'s range binds it. The phi takes
    // the join of its operands, `int[]`, so `aget` reads an array with no cast.
    let p = program("java-arrays.dex");
    let ids = Ids { p: &p };
    let m = ids.method("Lfx/java/arrays/Arrays;->lengthOfAny(Ljava/lang/Object;)I");
    let mut b = Build::new(m);
    let o = b.param(TypeHint::Exact(ids.ty("Ljava/lang/Object;")));
    let rows = b.param(TypeHint::Exact(ids.ty("[[I")));
    let n = b.param(TypeHint::Exact(ids.ty("I")));
    let entry = b.block();
    let head = b.block();
    let body = b.block();
    let exit = b.block();
    let int_array_ty = ids.ty("[I");
    let call = b.op(entry, TypeHint::Exact(int_array_ty), |dst| Op::Invoke {
        dst: Some(dst),
        kind: InvokeKind::Static,
        target: InvokeTarget::Method(ids.method("Lfx/java/arrays/Arrays;->fillInts()[I")),
        args: Operands::EMPTY,
    });
    let zero = b.i32(entry, 0);
    b.goto(entry, head);
    let (a, ai) = b.phi(head, TypeHint::Ref);
    let (s, si) = b.phi(head, TypeHint::Int32);
    let ten = b.i32(head, 10);
    b.term(
        head,
        Terminator::If {
            cond: Cond::Ge,
            lhs: s,
            rhs: Some(ten),
            then_: exit,
            else_: body,
        },
    );
    let x = b.op(body, TypeHint::Int32, |dst| Op::ArrayGet {
        dst,
        kind: ElemKind::Int,
        array: a,
        index: zero,
    });
    let s2 = b.op(body, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Add,
        kind: NumKind::Int,
        lhs: s,
        rhs: x,
    });
    let row = b.op(body, TypeHint::Ref, |dst| Op::ArrayGet {
        dst,
        kind: ElemKind::Object,
        array: rows,
        index: s2,
    });
    b.goto(body, head);
    b.b.set_phi_args(ai, &[call, row]);
    b.b.set_phi_args(si, &[zero, s2]);
    b.term(exit, Terminator::Return(Some(s)));
    let ir = b.finish();
    let get_i = ir.value(x).unwrap().def.inst().unwrap();
    let object = ids.class("Ljava/lang/Object;");
    let int_array = Type::Array(Box::new(prim(Prim::Int)));
    let mut decl = declared(
        m,
        vec![
            object.clone(),
            Type::Array(Box::new(int_array.clone())),
            prim(Prim::Int),
        ],
        prim(Prim::Int),
    );
    decl.locals = vec![
        Some(object.clone()),
        Some(Type::Array(Box::new(int_array.clone()))),
        Some(prim(Prim::Int)),
    ];
    decl.bindings = vec![
        LocalBinding {
            local: LocalRangeId(0),
            value: o,
            at: CodeUnit(0),
        },
        LocalBinding {
            local: LocalRangeId(0),
            value: call,
            at: CodeUnit(7),
        },
        LocalBinding {
            local: LocalRangeId(0),
            value: a,
            at: CodeUnit(1000),
        },
        LocalBinding {
            local: LocalRangeId(1),
            value: rows,
            at: CodeUnit(0),
        },
        LocalBinding {
            local: LocalRangeId(2),
            value: n,
            at: CodeUnit(0),
        },
    ];
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(call), &int_array);
    assert_eq!(t.value(a), &int_array);
    assert_eq!(t.value(row), &int_array);
    assert_eq!(t.owner(a), Some(LocalRangeId(0)));
    assert!(t.repair_at(site(get_i, 0)).is_none());
    assert!(t.repairs().is_empty(), "{:?}", t.repairs());
    assert!(!t.marks(a).contains(Marks::REPAIRED));
}

#[test]
fn a_parameter_range_keeps_its_declared_type_where_other_locals_are_declared() {
    // d8 `--debug` keeps every local, so a parameter's range is accurate: a cast it binds
    // is the parameter reassigned in the source (`int h = ..; o = (String) o;`) and keeps
    // the declared type, with casts at the uses that need more (repair 2).
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let (ir, casts, lengths, bindings) = casts_ir(&ids);
    let object = ids.class("Ljava/lang/Object;");
    let mut decl = declared(ir.method, vec![object.clone(); 4], prim(Prim::Int));
    // l0..l3 are the parameters' ranges; l4, `int h`, binds the first call's result.
    decl.locals = vec![Some(object.clone()); 4];
    decl.locals.push(Some(prim(Prim::Int)));
    decl.bindings = bindings;
    let first_call = ir
        .insts
        .iter()
        .find_map(|inst| match inst.op {
            Op::Invoke { dst, .. } => dst,
            _ => None,
        })
        .unwrap();
    decl.bindings.push(LocalBinding {
        local: LocalRangeId(4),
        value: first_call,
        at: CodeUnit(20),
    });
    let t = infer(&p, &ir, &decl);
    for (k, &c) in casts.iter().enumerate() {
        assert_eq!(t.value(c), &object, "cast {k}");
        assert_eq!(t.owner(c), Some(LocalRangeId(k as u32)));
        assert!(t.marks(c).contains(Marks::REPAIRED));
    }
    let r = t
        .repair_at(site(lengths[0], 0))
        .expect("a cast at array-length");
    assert_eq!(
        r.conversion,
        Conversion::Cast(Type::Array(Box::new(prim(Prim::Int))))
    );
    assert_eq!(t.repairs().len(), 4, "{:?}", t.repairs());
}

#[test]
fn an_alias_of_a_parameter_is_not_a_parameter_range() {
    // `Object k = o; .. k = (String) o;` in a d8 `--debug` build: `k` binds the parameter's
    // value, but from its own start, not from code unit 0, so `k` is not the parameter's
    // range and its declared type applies to the cast it binds.
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let o = b.param(TypeHint::Exact(ids.ty("Ljava/lang/Object;")));
    let s_ty = ids.ty("Ljava/lang/String;");
    let cast = b.op(e, TypeHint::Exact(s_ty), |dst| Op::CheckCast {
        dst,
        obj: o,
        ty: s_ty,
    });
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let object = ids.class("Ljava/lang/Object;");
    let mut decl = declared(m, vec![object.clone()], prim(Prim::Void));
    decl.locals = vec![Some(object.clone()), Some(object.clone())];
    decl.bindings = vec![
        LocalBinding {
            local: LocalRangeId(0),
            value: o,
            at: CodeUnit(0),
        },
        LocalBinding {
            local: LocalRangeId(1),
            value: o,
            at: CodeUnit(2),
        },
        LocalBinding {
            local: LocalRangeId(1),
            value: cast,
            at: CodeUnit(6),
        },
    ];
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.owner(o), Some(LocalRangeId(0)));
    assert_eq!(t.owner(cast), Some(LocalRangeId(1)));
    assert_eq!(t.value(cast), &object);
    // The parameter's own range reassigned with the cast, with nothing else declared, is
    // stale: the cast keeps its own type.
    decl.locals.truncate(1);
    decl.bindings = vec![
        LocalBinding {
            local: LocalRangeId(0),
            value: o,
            at: CodeUnit(0),
        },
        LocalBinding {
            local: LocalRangeId(0),
            value: cast,
            at: CodeUnit(6),
        },
    ];
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(cast), &ids.class("Ljava/lang/String;"));
}

#[test]
fn a_stale_parameter_range_gives_way_to_a_string_constant() {
    // R8 writes a string constant into a parameter's register: the constant is a
    // `String`, not the range's `Object`.
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let o = b.param(TypeHint::Exact(ids.ty("Ljava/lang/Object;")));
    let str_ty = ids.ty("Ljava/lang/String;");
    let s = b.konst(
        e,
        ConstValue::String(p.symbols().lookup_string("Ljava/lang/String;").unwrap()),
        TypeHint::Exact(str_ty),
    );
    let args = b.args(&[s]);
    let len = b.op(e, TypeHint::Exact(ids.ty("I")), |dst| Op::Invoke {
        dst: Some(dst),
        kind: InvokeKind::Virtual,
        target: InvokeTarget::Method(ids.method("Ljava/lang/String;->length()I")),
        args,
    });
    b.term(e, Terminator::Return(Some(len)));
    let ir = b.finish();
    let object = ids.class("Ljava/lang/Object;");
    let mut decl = declared(m, vec![object.clone()], prim(Prim::Int));
    decl.locals = vec![Some(object.clone())];
    decl.bindings = bind_l0(&[(o, 0), (s, 2)]);
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(s), &ids.class("Ljava/lang/String;"));
    assert_eq!(t.owner(s), Some(LocalRangeId(0)));
    assert!(t.repairs().is_empty(), "{:?}", t.repairs());
    // Where the declared type applies, the constant takes it (its uses agree with it).
    decl.bindings = bind_l0(&[(s, 2)]);
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(s), &object);
}

#[test]
fn an_array_access_on_a_wider_array_is_not_cast() {
    // `Object[] arr = new String[3]; arr[0] = o;` (javac accepts the store, ART checks it):
    // the access reads any array, so neither the array nor the stored value is cast;
    // `((String[]) arr)[0] = o` would not compile.
    let p = program("java-arrays.dex");
    let ids = Ids { p: &p };
    let m = ids.method("Lfx/java/arrays/Arrays;->lengthOfAny(Ljava/lang/Object;)I");
    let mut b = Build::new(m);
    let o = b.param(TypeHint::Exact(ids.ty("Ljava/lang/Object;")));
    let e = b.block();
    let three = b.i32(e, 3);
    let str_ty = ids.ty("[Ljava/lang/String;");
    let arr = b.op(e, TypeHint::Exact(str_ty), |dst| Op::NewArray {
        dst,
        ty: str_ty,
        len: three,
    });
    let zero = b.i32(e, 0);
    let put = b.stmt(
        e,
        Op::ArrayPut {
            kind: ElemKind::Object,
            array: arr,
            index: zero,
            value: o,
        },
    );
    let len = b.op(e, TypeHint::Prim(Prim::Int), |dst| Op::ArrayLength {
        dst,
        array: arr,
    });
    b.term(e, Terminator::Return(Some(len)));
    let ir = b.finish();
    let object = ids.class("Ljava/lang/Object;");
    let object_array = Type::Array(Box::new(object.clone()));
    let mut decl = declared(m, vec![object.clone()], prim(Prim::Int));
    decl.locals = vec![Some(object_array.clone())];
    decl.bindings = vec![LocalBinding {
        local: LocalRangeId(0),
        value: arr,
        at: CodeUnit(3),
    }];
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(arr), &object_array);
    assert!(t.repair_at(site(put, 0)).is_none());
    assert!(t.repair_at(site(put, 2)).is_none());
    assert!(t.repairs().is_empty(), "{:?}", t.repairs());
}

/// `static int s(Object o, Object v, String str) { Object[] arr = single(str); arr[0] =
/// v; arr[1] = str; return arr.length; }` with the `String[]` that `single` returns.
/// Returns the IR, `o`, `str`, the array, and the two stores and the `array-length`.
fn covariant_ir(ids: &Ids<'_>) -> (MethodIr, [ValueId; 4], [InstId; 3]) {
    let m = ids.method("Lfx/java/arrays/Arrays;->lengthOfAny(Ljava/lang/Object;)I");
    let mut b = Build::new(m);
    let e = b.block();
    let object = TypeHint::Exact(ids.ty("Ljava/lang/Object;"));
    let o = b.param(object);
    let v = b.param(object);
    let str = b.param(TypeHint::Exact(ids.ty("Ljava/lang/String;")));
    let args = b.args(&[str]);
    let arr =
        b.op(e, TypeHint::Exact(ids.ty("[Ljava/lang/String;")), |dst| {
            Op::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(ids.method(
                    "Lfx/java/arrays/Arrays;->single(Ljava/lang/String;)[Ljava/lang/String;",
                )),
                args,
            }
        });
    let zero = b.i32(e, 0);
    let put_v = b.stmt(
        e,
        Op::ArrayPut {
            kind: ElemKind::Object,
            array: arr,
            index: zero,
            value: v,
        },
    );
    let one = b.i32(e, 1);
    let put_str = b.stmt(
        e,
        Op::ArrayPut {
            kind: ElemKind::Object,
            array: arr,
            index: one,
            value: str,
        },
    );
    let len = b.op(e, TypeHint::Prim(Prim::Int), |dst| Op::ArrayLength {
        dst,
        array: arr,
    });
    b.term(e, Terminator::Return(Some(len)));
    let ir = b.finish();
    let len_i = ir.value(len).unwrap().def.inst().unwrap();
    (ir, [o, v, str, arr], [put_v, put_str, len_i])
}

#[test]
fn a_store_into_a_narrower_array_casts_the_array_not_the_value() {
    // `Object[] arr = single(str); arr[0] = v;` with `v` an `Object` (a covariant store,
    // or R8 having dropped a check-cast it proved). `aput-object` checks the value against
    // the array's run-time component and throws `ArrayStoreException`; `(String) v` would
    // throw `ClassCastException` instead. So the value is not cast: the array is, to
    // `Object[]` (`((Object[]) arr)[0] = v;`), and a value that fits is stored as it is.
    let p = program("java-arrays.dex");
    let ids = Ids { p: &p };
    let (ir, [o, v, str, arr], [put_v, put_str, len_i]) = covariant_ir(&ids);
    let object = ids.class("Ljava/lang/Object;");
    let string = ids.class("Ljava/lang/String;");
    let strings = Type::Array(Box::new(string.clone()));
    let objects = Type::Array(Box::new(object.clone()));
    let mut decl = declared(
        ir.method,
        vec![object.clone(), object.clone(), string.clone()],
        prim(Prim::Int),
    );
    let check = |t: &TypeTable| {
        assert_eq!(t.value(arr), &strings);
        let r = t.repair_at(site(put_v, 0)).expect("a cast of the array");
        assert_eq!(r.kind, RepairKind::RefCast);
        assert_eq!(r.conversion, Conversion::Cast(objects.clone()));
        assert!(t.repair_at(site(put_v, 2)).is_none(), "{:?}", t.repairs());
        assert!(t.repairs().len() == 1, "{:?}", t.repairs());
        assert!(t.marks(arr).contains(Marks::REPAIRED));
        assert!(!t.marks(v).contains(Marks::REPAIRED));
    };
    // Unbound (the shape that printed `arr[0] = (String) v;` before).
    check(&infer(&p, &ir, &decl));
    // Bound by `o`'s stale range, which d8 `--release` reuses for the array: the array
    // takes its own type, and the store is the same.
    decl.locals = vec![
        Some(object.clone()),
        Some(object.clone()),
        Some(string.clone()),
    ];
    decl.bindings = vec![
        LocalBinding {
            local: LocalRangeId(0),
            value: o,
            at: CodeUnit(0),
        },
        LocalBinding {
            local: LocalRangeId(0),
            value: arr,
            at: CodeUnit(4),
        },
        LocalBinding {
            local: LocalRangeId(1),
            value: v,
            at: CodeUnit(0),
        },
        LocalBinding {
            local: LocalRangeId(2),
            value: str,
            at: CodeUnit(0),
        },
    ];
    let t = infer(&p, &ir, &decl);
    check(&t);
    assert_eq!(t.owner(arr), Some(LocalRangeId(0)));
    // Bound by an `Object` local whose declared type applies: the accesses cast the array
    // to the `String[]` its definition proves, except the store of `v`, which casts it to
    // `Object[]` and leaves `v` alone.
    decl.locals = vec![Some(object.clone())];
    decl.bindings = vec![LocalBinding {
        local: LocalRangeId(0),
        value: arr,
        at: CodeUnit(4),
    }];
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(arr), &object);
    for (i, want) in [(put_v, &objects), (put_str, &strings), (len_i, &strings)] {
        let r = t.repair_at(site(i, 0)).expect("a cast of the array");
        assert_eq!(r.conversion, Conversion::Cast(want.clone()));
    }
    assert!(t.repair_at(site(put_v, 2)).is_none());
    assert!(t.repair_at(site(put_str, 2)).is_none());
    assert_eq!(t.repairs().len(), 3, "{:?}", t.repairs());
}

#[test]
fn a_store_casts_its_value_to_a_type_variable_only_when_the_cast_cannot_fail() {
    // `T[] a; a[0] = (T) o;` is an unchecked cast when `T` erases to `Object` (`<T> T[]
    // toArray(..)`): javac checks nothing, so the cast stays. Where `T` erases to
    // `Comparable` (`<T extends Comparable<T>> T max(..)`), `(T) o` checks the value
    // against `Comparable`, so the array is cast to `Object[]` instead.
    let p = program("java-generics.dex");
    let ids = Ids { p: &p };
    let to_array = ids.method(
        "Lfx/java/generics/Generics;->toArray(Ljava/util/List;[Ljava/lang/Object;)[Ljava/lang/Object;",
    );
    let max =
        ids.method("Lfx/java/generics/Generics;->max(Ljava/util/List;)Ljava/lang/Comparable;");
    let mut sb = UnitSignatures::builder(&p);
    sb.add_method(to_array);
    sb.add_method(max);
    let sigs = sb.finish();
    let object = ids.class("Ljava/lang/Object;");
    for (m, unchecked) in [(to_array, true), (max, false)] {
        let t_var = Type::TypeVar(crate::lattice::TypeVar {
            owner: crate::lattice::TypeVarOwner::Method(m),
            index: 0,
        });
        let mut b = Build::new(m);
        let e = b.block();
        let a = b.param(TypeHint::Ref);
        let o = b.param(TypeHint::Exact(ids.ty("Ljava/lang/Object;")));
        let zero = b.i32(e, 0);
        let put = b.stmt(
            e,
            Op::ArrayPut {
                kind: ElemKind::Object,
                array: a,
                index: zero,
                value: o,
            },
        );
        b.term(e, Terminator::Return(None));
        let ir = b.finish();
        let decl = declared(
            m,
            vec![Type::Array(Box::new(t_var.clone())), object.clone()],
            prim(Prim::Void),
        );
        let t = super::infer(&ir, &p, &decl, &sigs, &mut Fuel::new(100_000));
        if unchecked {
            let r = t.repair_at(site(put, 2)).expect("an unchecked cast");
            assert_eq!(r.conversion, Conversion::Cast(t_var));
            assert!(t.repair_at(site(put, 0)).is_none());
        } else {
            let r = t.repair_at(site(put, 0)).expect("a cast of the array");
            assert_eq!(
                r.conversion,
                Conversion::Cast(Type::Array(Box::new(object.clone())))
            );
            assert!(t.repair_at(site(put, 2)).is_none());
        }
        assert_eq!(t.repairs().len(), 1, "{:?}", t.repairs());
    }
}

// ---- §4: defaults, widening, budget ----

#[test]
fn a_reference_with_no_class_is_object_widened() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let o = b.param(TypeHint::Exact(ids.ty("Ljava/lang/Object;")));
    let zero = b.i32(e, 0);
    // `aget-object` on an array whose type nothing gives.
    let x = b.op(e, TypeHint::Ref, |dst| Op::ArrayGet {
        dst,
        kind: ElemKind::Object,
        array: o,
        index: zero,
    });
    b.stmt(e, Op::MonitorEnter { obj: x });
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(m, vec![ids.class("Ljava/lang/Object;")], prim(Prim::Void));
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(x), &ids.class("Ljava/lang/Object;"));
    assert!(t.marks(x).contains(Marks::WIDENED));
    assert_eq!(t.counts().widened, 1);
}

#[test]
fn float_or_int_with_nothing_to_decide_stays_a_hole() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let o = b.param(TypeHint::Exact(ids.ty("Ljava/lang/Object;")));
    let zero = b.i32(e, 0);
    let x = b.op(e, TypeHint::Int32, |dst| Op::ArrayGet {
        dst,
        kind: ElemKind::Int,
        array: o,
        index: zero,
    });
    // A literal stored into the same array is as undecided, and counted as such.
    let five = b.i32(e, 5);
    let put = b.stmt(
        e,
        Op::ArrayPut {
            kind: ElemKind::Int,
            array: o,
            index: zero,
            value: five,
        },
    );
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(m, vec![ids.class("Ljava/lang/Object;")], prim(Prim::Void));
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(x), &Type::Hole(Candidates::I.union(Candidates::F)));
    assert!(t.marks(x).contains(Marks::HOLE));
    // x, and the literal's value, which takes the type its one use has.
    assert_eq!(t.counts().holes, 2);
    assert!(
        t.const_use(site(put, 2)).is_some_and(Type::is_hole),
        "{:?}",
        t.const_uses()
    );
    assert_eq!(t.counts().const_holes, 1, "{:?}", t.const_uses());
    assert!(!t.has_bottom());
}

#[test]
fn an_exhausted_budget_leaves_holes_and_empties_the_fuel() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let x = b.param(TypeHint::Exact(ids.ty("I")));
    let mut cur = x;
    for _ in 0..50 {
        let one = b.i32(e, 1);
        cur = b.op(e, TypeHint::Int32, |dst| Op::Binary {
            dst,
            op: BinOp::Add,
            kind: NumKind::Int,
            lhs: cur,
            rhs: one,
        });
    }
    b.term(e, Terminator::Return(Some(cur)));
    let ir = b.finish();
    let decl = declared(m, vec![prim(Prim::Int)], prim(Prim::Int));
    let sigs = UnitSignatures::new();
    let mut fuel = Fuel::new(40);
    let t = super::infer(&ir, &p, &decl, &sigs, &mut fuel);
    assert!(t.budget_exhausted());
    assert!(fuel.is_exhausted());
    assert!(t.values().iter().any(Type::is_hole));
    // The same budget stops at the same place.
    assert_eq!(super::infer(&ir, &p, &decl, &sigs, &mut Fuel::new(40)), t);
    // With enough fuel, everything is decided and the fuel keeps what is left.
    let mut fuel = Fuel::new(100_000);
    let t = super::infer(&ir, &p, &decl, &sigs, &mut fuel);
    assert!(!t.budget_exhausted());
    assert!(fuel.remaining() > 0 && fuel.remaining() < 100_000);
    assert!(t.values().iter().all(|v| !v.is_hole()));
}

#[test]
fn malformed_ir_neither_panics_nor_loops() {
    // A phi that reads itself, an operand of the wrong category, an unknown id: the
    // method gets Bottom where the constraints conflict and nothing panics.
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let f = b.param(TypeHint::Exact(ids.ty("F")));
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    let e = b.block();
    let head = b.block();
    let exit = b.block();
    b.goto(e, head);
    let (v, vi) = b.phi(head, TypeHint::Int32);
    let add = b.op(head, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Add,
        kind: NumKind::Int,
        lhs: v,
        rhs: f,
    });
    b.b.set_phi_args(vi, &[f, add]);
    b.term(
        head,
        Terminator::If {
            cond: Cond::Eq,
            lhs: z,
            rhs: None,
            then_: exit,
            else_: head,
        },
    );
    b.term(exit, Terminator::Return(Some(add)));
    let ir = b.b.finish().unwrap();
    let decl = declared(
        m,
        vec![prim(Prim::Float), prim(Prim::Boolean)],
        prim(Prim::Int),
    );
    let t = super::infer(
        &ir,
        &p,
        &decl,
        &UnitSignatures::new(),
        &mut Fuel::unlimited(),
    );
    assert!(t.has_bottom());
    assert!(t.counts().bottom >= 1);
    // An id the method does not hold answers Bottom.
    assert_eq!(t.value(ValueId(9999)), &Type::Bottom);
}

// ---- §3.2 and repair 1: erasure casts to a type variable a use requires ----

#[test]
fn a_cast_to_the_erasure_of_a_required_type_variable_is_printed_as_that_variable() {
    // `<T extends Comparable<T>> T first(Object o) { return (T) o; }`: javac casts to
    // Comparable, the erasure of T; the result must satisfy T, so the cast is retyped to
    // T and printed `(T) o` (repair 1).
    let p = program("java-generics.dex");
    let ids = Ids { p: &p };
    let m = ids.method("Lfx/java/generics/Generics;->max(Ljava/util/List;)Ljava/lang/Comparable;");
    let mut sb = UnitSignatures::builder(&p);
    sb.add_method(m);
    let sigs = sb.finish();
    let t_var = Type::TypeVar(crate::lattice::TypeVar {
        owner: crate::lattice::TypeVarOwner::Method(m),
        index: 0,
    });
    assert_eq!(
        sigs.erasure(&p, &t_var),
        ids.class("Ljava/lang/Comparable;"),
        "T erases to its bound"
    );
    let mut b = Build::new(m);
    let e = b.block();
    let o = b.param(TypeHint::Exact(ids.ty("Ljava/lang/Object;")));
    let cmp = ids.ty("Ljava/lang/Comparable;");
    let cast = b.op(e, TypeHint::Exact(cmp), |dst| Op::CheckCast {
        dst,
        obj: o,
        ty: cmp,
    });
    b.term(e, Terminator::Return(Some(cast)));
    let ir = b.finish();
    let decl = declared(m, vec![ids.class("Ljava/lang/Object;")], t_var.clone());
    let t = super::infer(&ir, &p, &decl, &sigs, &mut Fuel::new(100_000));
    assert_eq!(t.value(cast), &t_var);
    let ci = ir.value(cast).unwrap().def.inst().unwrap();
    let c = t.erasure_cast(ci).expect("an erasure cast");
    assert!(c.printed);
    assert_eq!(c.ty, t_var);
    let r = t.repair_at(site(ci, 0)).expect("repair 1");
    assert_eq!(r.kind, RepairKind::ErasureCast);
    assert_eq!(r.conversion, Conversion::Cast(t_var.clone()));
    // An Object returned where T is required without any cast gets an unchecked one.
    let mut b = Build::new(m);
    let e = b.block();
    let o = b.param(TypeHint::Exact(ids.ty("Ljava/lang/Object;")));
    b.term(e, Terminator::Return(Some(o)));
    let ir = b.finish();
    let t = super::infer(&ir, &p, &decl, &sigs, &mut Fuel::new(100_000));
    let r = t
        .repair_at(UseSite {
            at: UseAt::Term(BlockId(0)),
            slot: 0,
        })
        .expect("repair 2");
    assert_eq!(r.conversion, Conversion::Cast(t_var));
}

// ---- the reference order ----

#[test]
fn reference_joins_cover_arrays_and_unknown_hierarchies() {
    let p = program("java-arrays.dex");
    let ids = Ids { p: &p };
    let m = own_arrays(&ids);
    let mut b = Build::new(m);
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    let sa = b.param(TypeHint::Exact(ids.ty("[Ljava/lang/String;")));
    let oa = b.param(TypeHint::Exact(ids.ty("[Ljava/lang/Object;")));
    let ia = b.param(TypeHint::Exact(ids.ty("[I")));
    let s = b.param(TypeHint::Exact(ids.ty("Ljava/lang/String;")));
    let cls = b.param(TypeHint::Exact(ids.ty("Ljava/lang/Class;")));
    let (e, l, r, j) = diamond(&mut b);
    branch(&mut b, e, z, l, r);
    b.goto(l, j);
    b.goto(r, j);
    let (arrays, ai) = b.phi(j, TypeHint::Ref);
    let (mixed, mi) = b.phi(j, TypeHint::Ref);
    let (classes, ci) = b.phi(j, TypeHint::Ref);
    b.b.set_phi_args(ai, &[sa, oa]);
    b.b.set_phi_args(mi, &[ia, s]);
    b.b.set_phi_args(ci, &[s, cls]);
    b.term(j, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![
            prim(Prim::Boolean),
            Type::Array(Box::new(ids.class("Ljava/lang/String;"))),
            Type::Array(Box::new(ids.class("Ljava/lang/Object;"))),
            Type::Array(Box::new(prim(Prim::Int))),
            ids.class("Ljava/lang/String;"),
            ids.class("Ljava/lang/Class;"),
        ],
        prim(Prim::Void),
    );
    let t = infer(&p, &ir, &decl);
    // String[] ⊔ Object[] = Object[], exactly: arrays are covariant.
    assert_eq!(
        t.value(arrays),
        &Type::Array(Box::new(ids.class("Ljava/lang/Object;")))
    );
    assert!(!t.marks(arrays).contains(Marks::WIDENED));
    // int[] ⊔ String = Object: an array and a class meet at the root.
    assert_eq!(t.value(mixed), &ids.class("Ljava/lang/Object;"));
    assert!(!t.marks(mixed).contains(Marks::WIDENED));
    // String ⊔ Class without a framework set: the hierarchy is unknown, widened.
    assert_eq!(t.value(classes), &ids.class("Ljava/lang/Object;"));
    assert!(t.marks(classes).contains(Marks::WIDENED));
    // Erased subtyping answers through the same order.
    let sigs = UnitSignatures::new();
    let sub = |a: &Type, b: &Type| crate::sigs::erased_subtype(&p, &sigs, a, b);
    let obj = ids.class("Ljava/lang/Object;");
    let str_arr = Type::Array(Box::new(ids.class("Ljava/lang/String;")));
    let obj_arr = Type::Array(Box::new(obj.clone()));
    let int_arr = Type::Array(Box::new(prim(Prim::Int)));
    assert_eq!(sub(&str_arr, &obj_arr), dexrs_model::Subtype::Yes);
    assert_eq!(sub(&obj_arr, &str_arr), dexrs_model::Subtype::No);
    assert_eq!(sub(&int_arr, &obj), dexrs_model::Subtype::Yes);
    assert_eq!(sub(&int_arr, &obj_arr), dexrs_model::Subtype::No);
    assert_eq!(sub(&Type::Null, &str_arr), dexrs_model::Subtype::Yes);
    assert_eq!(
        sub(
            &ids.class("Ljava/lang/String;"),
            &ids.class("Ljava/lang/Class;")
        ),
        dexrs_model::Subtype::Unknown
    );
}

#[test]
fn filled_arrays_type_their_elements() {
    let p = program("java-arrays.dex");
    let ids = Ids { p: &p };
    let m = own_arrays(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let c = b.param(TypeHint::Exact(ids.ty("C")));
    let s = b.param(TypeHint::Exact(ids.ty("Ljava/lang/String;")));
    let seven = b.i32(e, 7);
    let null = b.i32(e, 0);
    let ints = b.args(&[c, seven]);
    let int_arr = ids.ty("[I");
    let fa = b.op(e, TypeHint::Exact(int_arr), |dst| Op::FilledNewArray {
        dst: Some(dst),
        ty: int_arr,
        elems: ints,
    });
    let strs = b.args(&[s, null]);
    let str_arr = ids.ty("[Ljava/lang/String;");
    let fs = b.op(e, TypeHint::Exact(str_arr), |dst| Op::FilledNewArray {
        dst: Some(dst),
        ty: str_arr,
        elems: strs,
    });
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![prim(Prim::Char), ids.class("Ljava/lang/String;")],
        prim(Prim::Void),
    );
    let t = infer(&p, &ir, &decl);
    let fai = ir.value(fa).unwrap().def.inst().unwrap();
    let fsi = ir.value(fs).unwrap().def.inst().unwrap();
    assert_eq!(t.const_use(site(fai, 1)), Some(&prim(Prim::Int)));
    assert_eq!(t.const_use(site(fsi, 1)), Some(&Type::Null));
    assert_eq!(t.value(fa), &Type::Array(Box::new(prim(Prim::Int))));
    assert_eq!(
        t.value(fs),
        &Type::Array(Box::new(ids.class("Ljava/lang/String;")))
    );
    assert!(t.repairs().is_empty());
}

#[test]
fn a_handler_entered_by_several_catch_types_catches_their_join() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let x = b.param(TypeHint::Exact(ids.ty("I")));
    let first = b.block();
    let second = b.block();
    let handler = b.block();
    let exit = b.block();
    let obj = ids.ty("Ljava/lang/Object;");
    let str_ty = ids.ty("Ljava/lang/String;");
    let thr = p.throwable_type();
    b.op(first, TypeHint::Exact(obj), |dst| Op::NewInstance {
        dst,
        ty: obj,
    });
    b.goto(first, second);
    b.op(second, TypeHint::Exact(obj), |dst| Op::NewInstance {
        dst,
        ty: obj,
    });
    b.goto(second, exit);
    b.b.add_catch(first, Some(thr), handler);
    b.b.add_catch(second, Some(str_ty), handler);
    let caught = b.op(handler, TypeHint::Ref, |dst| Op::Exception { dst });
    b.goto(handler, exit);
    b.term(exit, Terminator::Return(Some(x)));
    let ir = b.finish();
    let decl = declared(m, vec![prim(Prim::Int)], prim(Prim::Int));
    let t = infer(&p, &ir, &decl);
    // Throwable ⊔ String = Object here: the hierarchy of the platform is not loaded.
    assert!(t.value(caught).is_reference());
    assert_eq!(t.nullability(caught), crate::Nullability::NotNull);
    assert!(!t.has_bottom());
}

#[test]
fn chains_of_generic_calls_stay_bounded() {
    // `Class<Class<Class<...>>>` through a long chain cannot grow past the depth bound.
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let class = ids.ty("Ljava/lang/Class;");
    let mut deep = Type::class(class);
    for _ in 0..200 {
        deep = Type::Class {
            ty: class,
            args: vec![crate::lattice::TypeArg::Type(deep)].into(),
        };
    }
    let x = b.param(TypeHint::Exact(class));
    b.stmt(e, Op::MonitorEnter { obj: x });
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(m, vec![deep], prim(Prim::Void));
    let t = infer(&p, &ir, &decl);
    assert!(t.value(x).depth() <= 33, "{}", t.value(x).depth());
}

// ---- work bounded by fuel on large methods ----

/// Infers a large method with a generous budget and with a small one: the first must
/// finish without exhausting it, charging at least one unit per instruction, within a
/// time a linear pass needs many times over (a quadratic scan of these sizes takes
/// minutes in a debug build); the second must stop with the budget reported, as fast.
fn bounded_work(p: &Program<'_>, ir: &MethodIr, decl: &DeclaredTypes) -> TypeTable {
    let sigs = UnitSignatures::new();
    let start = std::time::Instant::now();
    let mut fuel = Fuel::new(100_000_000);
    let t = super::infer(ir, p, decl, &sigs, &mut fuel);
    let used = 100_000_000 - fuel.remaining();
    let elapsed = start.elapsed();
    assert!(!t.budget_exhausted(), "{used} units");
    assert!(used >= ir.insts.len() as u64, "{used} units");
    assert!(elapsed.as_secs() < 20, "{elapsed:?} for {used} units");
    let start = std::time::Instant::now();
    let mut small = Fuel::new(used / 3);
    let cut = super::infer(ir, p, decl, &sigs, &mut small);
    assert!(cut.budget_exhausted());
    assert!(small.is_exhausted());
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    t
}

#[test]
fn text_constants_and_extern_calls_are_typed_by_their_descriptor() {
    // `return "abc".concat(t).length();` with `concat` and `length` externs (no class set:
    // nothing resolves, so the descriptors type the calls, `docs/TYPES.md` §3).
    let p = program("java-strings.dex");
    let ids = Ids { p: &p };
    let m = ids.method("Lfx/java/strings/Strings;->codePoints(Ljava/lang/String;)I");
    let string = ids.ty("Ljava/lang/String;");
    let mut b = Build::new(m);
    let e = b.block();
    let t = b.param(TypeHint::Exact(string));
    let text = b.b.add_text("abc".encode_utf16().collect::<Vec<u16>>());
    let k = b.konst(e, ConstValue::Text(text), TypeHint::Exact(string));
    let concat = b.b.add_extern(dexrs_ir::ExternMethod {
        class: string,
        name: "concat".into(),
        descriptor: "(Ljava/lang/String;)Ljava/lang/String;".into(),
    });
    let length = b.b.add_extern(dexrs_ir::ExternMethod {
        class: string,
        name: "length".into(),
        descriptor: "()I".into(),
    });
    let args = b.args(&[k, t]);
    let joined = b.op(e, TypeHint::Exact(string), |dst| Op::Invoke {
        dst: Some(dst),
        kind: InvokeKind::Virtual,
        target: InvokeTarget::Extern(concat),
        args,
    });
    let args = b.args(&[joined]);
    let n = b.op(e, TypeHint::Int32, |dst| Op::Invoke {
        dst: Some(dst),
        kind: InvokeKind::Virtual,
        target: InvokeTarget::Extern(length),
        args,
    });
    b.term(e, Terminator::Return(Some(n)));
    let ir = b.finish();
    let decl = declared(m, vec![ids.class("Ljava/lang/String;")], prim(Prim::Int));
    let table = infer(&p, &ir, &decl);
    assert_eq!(table.value(k), &ids.class("Ljava/lang/String;"));
    assert_eq!(table.value(joined), &ids.class("Ljava/lang/String;"));
    assert_eq!(table.value(n), &prim(Prim::Int));
    for v in [k, joined, n] {
        assert!(table.marks(v).is_empty(), "{v}: {:?}", table.marks(v));
    }
    // Unresolved externs leave nothing under their key.
    let sigs = UnitSignatures::of_irs(&p, [&ir]);
    assert_eq!(sigs.externs().count(), 0);
}

#[test]
fn a_chain_of_casts_costs_work_proportional_to_its_length() {
    // `check-cast p0, String` and `check-cast p0, CharSequence`, alternating.
    const N: usize = 60_000;
    let p = program("java-strings.dex");
    let ids = Ids { p: &p };
    let m = ids.method("Lfx/java/strings/Strings;->codePoints(Ljava/lang/String;)I");
    let mut b = Build::sized(m, 8, 200_000);
    let e = b.block();
    let obj = ids.ty("Ljava/lang/Object;");
    let targets = [
        ids.ty("Ljava/lang/String;"),
        ids.ty("Ljava/lang/CharSequence;"),
    ];
    let mut cur = b.param(TypeHint::Exact(obj));
    for k in 0..N {
        let ty = targets[k % 2];
        cur = b.op(e, TypeHint::Exact(ty), |dst| Op::CheckCast {
            dst,
            obj: cur,
            ty,
        });
    }
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(m, vec![ids.class("Ljava/lang/Object;")], prim(Prim::Void));
    let t = bounded_work(&p, &ir, &decl);
    assert_eq!(
        t.value(cur),
        &ids.class(if N % 2 == 0 {
            "Ljava/lang/CharSequence;"
        } else {
            "Ljava/lang/String;"
        })
    );
}

#[test]
fn many_calls_on_one_receiver_cost_work_proportional_to_their_number() {
    // `invoke-virtual {p0}, StringBuilder.toString()` and `move-result-object`, N times.
    const N: usize = 80_000;
    let p = program("java-strings.dex");
    let ids = Ids { p: &p };
    let m = ids.method("Lfx/java/strings/Strings;->codePoints(Ljava/lang/String;)I");
    let mut b = Build::sized(m, 8, 200_000);
    let e = b.block();
    let sb = ids.ty("Ljava/lang/StringBuilder;");
    let string = ids.ty("Ljava/lang/String;");
    let to_string = ids.method("Ljava/lang/StringBuilder;->toString()Ljava/lang/String;");
    let recv = b.param(TypeHint::Exact(sb));
    let mut last = recv;
    for _ in 0..N {
        let args = b.args(&[recv]);
        last = b.op(e, TypeHint::Exact(string), |dst| Op::Invoke {
            dst: Some(dst),
            kind: InvokeKind::Virtual,
            target: InvokeTarget::Method(to_string),
            args,
        });
    }
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![ids.class("Ljava/lang/StringBuilder;")],
        prim(Prim::Void),
    );
    let t = bounded_work(&p, &ir, &decl);
    assert_eq!(t.value(last), &ids.class("Ljava/lang/String;"));
}

#[test]
fn many_reference_phis_cost_work_proportional_to_their_number() {
    // N times: `if-eqz p1, :L; v = p0.intern(); :L; String.valueOf(phi)`.
    const N: usize = 20_000;
    let p = program("java-strings.dex");
    let ids = Ids { p: &p };
    let m = ids.method("Lfx/java/strings/Strings;->codePoints(Ljava/lang/String;)I");
    let mut b = Build::sized(m, 8, 8 * (3 * N as u32 + 4));
    let string = ids.ty("Ljava/lang/String;");
    let intern = ids.method("Ljava/lang/String;->intern()Ljava/lang/String;");
    let value_of = ids.method("Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;");
    let s = b.param(TypeHint::Exact(string));
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    let mut head = b.block();
    let mut cur = s;
    let mut phis = Vec::new();
    for _ in 0..N {
        let side = b.block();
        let join = b.block();
        branch(&mut b, head, z, side, join);
        let args = b.args(&[s]);
        let v = b.op(side, TypeHint::Exact(string), |dst| Op::Invoke {
            dst: Some(dst),
            kind: InvokeKind::Virtual,
            target: InvokeTarget::Method(intern),
            args,
        });
        b.goto(side, join);
        let (phi, pi) = b.phi(join, TypeHint::Ref);
        // The join's predecessors: the head (the branch) first, then the side block.
        b.b.set_phi_args(pi, &[cur, v]);
        let args = b.args(&[phi]);
        b.op(join, TypeHint::Exact(string), |dst| Op::Invoke {
            dst: Some(dst),
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(value_of),
            args,
        });
        phis.push(phi);
        cur = phi;
        head = join;
    }
    b.term(head, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![ids.class("Ljava/lang/String;"), prim(Prim::Boolean)],
        prim(Prim::Void),
    );
    let t = bounded_work(&p, &ir, &decl);
    for phi in phis {
        assert_eq!(t.value(phi), &ids.class("Ljava/lang/String;"));
    }
}

#[test]
fn a_backward_chain_of_byte_phis_costs_work_proportional_to_its_length() {
    // `aget-byte v0`, then N blocks laid out consumer first: B0 returns v0, Bk tests p1
    // and either goes on to B(k-1) or sets v0 to 0 in Ck first. Each phi can be pinned
    // only after the one before it in flow, which comes after it in block order.
    const N: usize = 20_000;
    let p = program("java-arrays.dex");
    let ids = Ids { p: &p };
    let m = own_arrays(&ids);
    let mut b = Build::sized(m, 8, 8 * (2 * N as u32 + 4));
    let arr = b.param(TypeHint::Exact(ids.ty("[B")));
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    let entry = b.block();
    let bs: Vec<BlockId> = (0..=N).map(|_| b.block()).collect();
    // cs[k - 1] is Ck.
    let cs: Vec<BlockId> = (0..N).map(|_| b.block()).collect();
    let zero = b.i32(entry, 0);
    let read = b.op(entry, TypeHint::Int32, |dst| Op::ArrayGet {
        dst,
        kind: ElemKind::Byte,
        array: arr,
        index: zero,
    });
    b.goto(entry, bs[N]);
    // The phis of B0..B(N-1), each joining Bk+1's value and Ck+1's zero.
    let mut phis = vec![None; N];
    for k in 0..N {
        phis[k] = Some(b.phi(bs[k], TypeHint::Int32));
    }
    let value_in = |k: usize, phis: &[Option<(ValueId, InstId)>]| -> ValueId {
        if k == N { read } else { phis[k].unwrap().0 }
    };
    for k in (1..=N).rev() {
        branch(&mut b, bs[k], z, bs[k - 1], cs[k - 1]);
        let c = b.i32(cs[k - 1], 0);
        b.goto(cs[k - 1], bs[k - 1]);
        let (_, pi) = phis[k - 1].unwrap();
        b.b.set_phi_args(pi, &[value_in(k, &phis), c]);
    }
    b.term(bs[0], Terminator::Return(Some(value_in(0, &phis))));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![Type::Array(Box::new(prim(Prim::Byte))), prim(Prim::Boolean)],
        prim(Prim::Int),
    );
    let t = bounded_work(&p, &ir, &decl);
    assert_eq!(t.value(read), &prim(Prim::Byte));
    for phi in phis.iter().flatten() {
        assert_eq!(t.value(phi.0), &prim(Prim::Byte));
    }
}

// ---- hostile generic hierarchies, on the 2 MiB stack of std::thread and rayon ----

/// Runs `f` on a thread with a 2 MiB stack.
fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap()
}

/// Infers `v1 = v0.second` where `v0` is declared `A_N<String>` and the field is `T` of
/// `A0`, through a chain of described classes `Ak<T> extends A(k-1)<wrap(T)>`; the ids of
/// the fixture's types stand for the classes. Returns the field read's type and the fuel
/// used.
fn infer_through_chain(wrap: fn(Type, TypeId) -> Type) -> (Type, u64, bool) {
    use crate::lattice::{TypeArg, TypeVar, TypeVarOwner};
    use crate::sigs::{ClassGeneric, FieldGeneric, TypeParam};
    let p = program("java-generics.dex");
    let ids = Ids { p: &p };
    let s = p.symbols();
    let object = ids.ty("Ljava/lang/Object;");
    let string = ids.ty("Ljava/lang/String;");
    let pair = ids.ty("Lfx/java/generics/Generics$Pair;");
    let chain: Vec<TypeId> = (0..u32::MAX)
        .map(TypeId)
        .take_while(|&t| s.get_type_string(t).is_some())
        .filter(|&t| ![object, string, pair].contains(&t))
        .take(201)
        .collect();
    assert!(chain.len() > 40, "{}", chain.len());
    let param = |_| TypeParam {
        name: "T".into(),
        bounds: Box::default(),
    };
    let var = |c: TypeId| {
        Type::TypeVar(TypeVar {
            owner: TypeVarOwner::Class(c),
            index: 0,
        })
    };
    let mut classes = Vec::new();
    for (k, &c) in chain.iter().enumerate() {
        let superclass = (k > 0).then(|| Type::Class {
            ty: chain[k - 1],
            args: vec![TypeArg::Type(wrap(var(c), pair))].into(),
        });
        classes.push(ClassGeneric {
            ty: c,
            type_params: vec![param(c)].into(),
            superclass,
            interfaces: Box::default(),
            outer: None,
            from_signature: true,
        });
    }
    let field = ids.field("Lfx/java/generics/Generics$Pair;->second:Ljava/lang/Object;");
    let fields = vec![FieldGeneric {
        field,
        declaring: chain[0],
        ty: var(chain[0]),
        from_signature: true,
    }];
    let sigs = UnitSignatures::for_tests(object, classes, Vec::new(), fields);
    let m = ids.method("Lfx/java/generics/Generics;->size(Ljava/util/List;)I");
    let mut b = Build::new(m);
    let e = b.block();
    let recv = b.param(TypeHint::Ref);
    let read = b.op(e, TypeHint::Exact(object), |dst| Op::InstanceGet {
        dst,
        kind: ElemKind::Object,
        obj: recv,
        field,
    });
    b.stmt(e, Op::MonitorEnter { obj: read });
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let top = Type::Class {
        ty: *chain.last().unwrap(),
        args: vec![TypeArg::Type(Type::class(string))].into(),
    };
    let decl = declared(m, vec![top], prim(Prim::Void));
    let mut fuel = Fuel::new(2_000_000);
    let t = super::infer(&ir, &p, &decl, &sigs, &mut fuel);
    (
        t.value(read).clone(),
        2_000_000 - fuel.remaining(),
        t.budget_exhausted(),
    )
}

#[test]
fn a_supertype_chain_that_doubles_its_argument_neither_blows_up_nor_hangs() {
    // `Ak<T> extends A(k-1)<Pair<T, T>>`: the argument seen at A0 would have 2^200 nodes.
    let start = std::time::Instant::now();
    let (t, used, exhausted) = on_small_stack(|| {
        infer_through_chain(|t, pair| Type::Class {
            ty: pair,
            args: vec![
                crate::lattice::TypeArg::Type(t.clone()),
                crate::lattice::TypeArg::Type(t),
            ]
            .into(),
        })
    });
    assert!(!exhausted);
    assert!(used < 200_000, "{used} units");
    // Past the bounds the field is used by its erasure, the hint's Object.
    let p = program("java-generics.dex");
    assert_eq!(t, Ids { p: &p }.class("Ljava/lang/Object;"));
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

#[test]
fn a_supertype_chain_that_wraps_its_argument_in_arrays_does_not_overflow_the_stack() {
    // `Ak<T> extends A(k-1)<T[]...[]>` with 255 dimensions: 51,000 levels at A0.
    let (t, used, exhausted) = on_small_stack(|| {
        infer_through_chain(|mut t, _| {
            for _ in 0..255 {
                t = Type::Array(Box::new(t));
            }
            t
        })
    });
    assert!(!exhausted);
    assert!(used < 200_000, "{used} units");
    assert!(!t.deeper_than(crate::lattice::MAX_TYPE_DEPTH));
}

// ---- generic arguments that do not conform (repair 2, JLS §4.10.2) ----

#[test]
fn a_value_whose_arguments_do_not_fit_its_slot_is_cast_through_the_raw_type() {
    use crate::lattice::TypeArg;
    use crate::sigs::MethodGeneric;
    let p = program("java-generics.dex");
    let ids = Ids { p: &p };
    let list = ids.ty("Ljava/util/List;");
    let of = |t: &str| Type::Class {
        ty: list,
        args: vec![TypeArg::Type(ids.class(t))].into(),
    };
    // `static int size(List<String>)`, described by hand.
    let size = ids.method("Lfx/java/generics/Generics;->size(Ljava/util/List;)I");
    let sigs = UnitSignatures::for_tests(
        ids.ty("Ljava/lang/Object;"),
        Vec::new(),
        vec![MethodGeneric {
            method: size,
            declaring: ids.ty("Lfx/java/generics/Generics;"),
            type_params: Box::default(),
            params: vec![of("Ljava/lang/String;")].into(),
            ret: prim(Prim::Int),
            throws: Box::default(),
            from_signature: true,
        }],
        Vec::new(),
    );
    let mut b = Build::new(size);
    let e = b.block();
    let ints = b.param(TypeHint::Exact(list));
    let strings = b.param(TypeHint::Exact(list));
    let raw = b.param(TypeHint::Exact(list));
    let mut calls = Vec::new();
    for v in [ints, strings, raw] {
        let args = b.args(&[v]);
        let c = b.op(e, TypeHint::Exact(ids.ty("I")), |dst| Op::Invoke {
            dst: Some(dst),
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(size),
            args,
        });
        calls.push(c);
    }
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(
        size,
        vec![
            of("Ljava/lang/Integer;"),
            of("Ljava/lang/String;"),
            Type::class(list),
        ],
        prim(Prim::Void),
    );
    let t = super::infer(&ir, &p, &decl, &sigs, &mut Fuel::new(1_000_000));
    let at = |v: ValueId| {
        let i = ir.value(v).unwrap().def.inst().unwrap();
        t.repair_at(site(i, 0)).cloned()
    };
    // List<Integer> where List<String> is required: `(List) ints`, unchecked.
    let r = at(calls[0]).expect("a cast through the raw type");
    assert_eq!(r.kind, RepairKind::RefCast);
    assert_eq!(r.conversion, Conversion::Cast(Type::class(list)));
    assert!(at(calls[1]).is_none(), "the arguments fit");
    assert!(at(calls[2]).is_none(), "a raw value converts unchecked");
}

// ---- a boolean in a narrow slot (repairs 3 and 5 together) ----

#[test]
fn a_boolean_in_a_narrow_slot_is_converted_and_narrowed() {
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    // `return z` from a byte method.
    let mut b = Build::new(m);
    let e = b.block();
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    b.term(e, Terminator::Return(Some(z)));
    let ir = b.finish();
    let decl = declared(m, vec![prim(Prim::Boolean)], prim(Prim::Byte));
    let t = infer(&p, &ir, &decl);
    let r = t
        .repair_at(UseSite {
            at: UseAt::Term(BlockId(0)),
            slot: 0,
        })
        .expect("a repair at the return");
    assert_eq!(r.kind, RepairKind::Boolean);
    assert_eq!(r.conversion, Conversion::BoolToNarrow(Prim::Byte));
    // `aput-byte` of a boolean.
    let p = program("java-arrays.dex");
    let ids = Ids { p: &p };
    let m = own_arrays(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    let arr = b.param(TypeHint::Exact(ids.ty("[B")));
    let zero = b.i32(e, 0);
    let put = b.stmt(
        e,
        Op::ArrayPut {
            kind: ElemKind::Byte,
            array: arr,
            index: zero,
            value: z,
        },
    );
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![prim(Prim::Boolean), Type::Array(Box::new(prim(Prim::Byte)))],
        prim(Prim::Void),
    );
    let t = infer(&p, &ir, &decl);
    let r = t.repair_at(site(put, 2)).expect("a repair at the store");
    assert_eq!(r.conversion, Conversion::BoolToNarrow(Prim::Byte));
    // A phi of a byte and a boolean returned as a short: the boolean operand is split.
    let mut b = Build::new(m);
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    let x = b.param(TypeHint::Exact(ids.ty("B")));
    let (e, l, r, j) = diamond(&mut b);
    branch(&mut b, e, z, l, r);
    b.goto(l, j);
    b.goto(r, j);
    let (phi, pi) = b.phi(j, TypeHint::Int32);
    b.b.set_phi_args(pi, &[x, z]);
    b.term(j, Terminator::Return(Some(phi)));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![prim(Prim::Boolean), prim(Prim::Byte)],
        prim(Prim::Short),
    );
    let t = infer(&p, &ir, &decl);
    assert!(matches!(t.value(phi), Type::Prim(Prim::Byte | Prim::Short)));
    let r = t.repair_at(site(pi, 1)).expect("a split at the merge");
    assert_eq!(r.kind, RepairKind::PhiSplit);
    assert!(
        matches!(
            r.conversion,
            Conversion::BoolToNarrow(Prim::Byte | Prim::Short)
        ),
        "{:?}",
        r.conversion
    );
    assert!(!t.has_bottom());
}

// ---- operand positions past 65,535 ----

#[test]
fn a_phi_with_more_than_65535_operands_types_every_one() {
    const N: usize = 70_000;
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let mut b = Build::sized(m, 4, 4 * (N as u32 + 4));
    let z = b.param(TypeHint::Exact(ids.ty("Z")));
    let blocks: Vec<BlockId> = (0..N).map(|_| b.block()).collect();
    let join = b.block();
    let mut consts = Vec::with_capacity(N);
    for (k, &blk) in blocks.iter().enumerate() {
        consts.push(b.i32(blk, k as i32));
        match blocks.get(k + 1) {
            Some(&next) => branch(&mut b, blk, z, next, join),
            None => b.goto(blk, join),
        }
    }
    let (phi, pi) = b.phi(join, TypeHint::Int32);
    b.b.set_phi_args(pi, &consts);
    b.term(join, Terminator::Return(Some(phi)));
    let ir = b.finish();
    let decl = declared(m, vec![prim(Prim::Boolean)], prim(Prim::Int));
    let t = super::infer(
        &ir,
        &p,
        &decl,
        &UnitSignatures::new(),
        &mut Fuel::new(50_000_000),
    );
    assert!(!t.budget_exhausted());
    let at_phi: Vec<&(UseSite, Type)> = t
        .const_uses()
        .iter()
        .filter(|(s, _)| s.at == UseAt::Inst(pi))
        .collect();
    assert_eq!(at_phi.len(), N, "one entry per operand position");
    assert_eq!(at_phi.last().unwrap().0.slot, N as u32 - 1);
    assert!(at_phi.iter().all(|(_, ty)| *ty == prim(Prim::Int)));
    assert_eq!(t.counts().const_holes, 0);
    assert_eq!(t.value(phi), &prim(Prim::Int));
}

#[test]
fn aget_boolean_in_int_or_converts_without_bottom() {
    // `(acc << 1) | arr[i]` compiled by d8/R8 to `aget-boolean` fed directly into `or-int`.
    // `Con::Logic` runs after `gen_arrays` pins `aget-boolean` to `Z`, so the boolean operand
    // keeps `Z` and receives a `BoolToInt` repair rather than hitting `Bottom`.
    let p = program("java-arrays.dex");
    let ids = Ids { p: &p };
    let m = own_arrays(&ids);
    let mut b = Build::new(m);
    let e = b.block();
    let arr = b.param(TypeHint::Exact(ids.ty("[Z")));
    let acc = b.param(TypeHint::Exact(ids.ty("I")));
    let one = b.i32(e, 1);
    let zero = b.i32(e, 0);
    let shifted = b.op(e, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Shl,
        kind: NumKind::Int,
        lhs: acc,
        rhs: one,
    });
    let bit = b.op(e, TypeHint::Int32, |dst| Op::ArrayGet {
        dst,
        kind: ElemKind::Boolean,
        array: arr,
        index: zero,
    });
    let combined = b.op(e, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Or,
        kind: NumKind::Int,
        lhs: shifted,
        rhs: bit,
    });
    b.term(e, Terminator::Return(Some(combined)));
    let ir = b.finish();
    let or_inst = ir.value(combined).unwrap().def.inst().unwrap();
    let decl = declared(
        m,
        vec![Type::Array(Box::new(prim(Prim::Boolean))), prim(Prim::Int)],
        prim(Prim::Int),
    );
    let t = infer(&p, &ir, &decl);
    assert!(
        !t.has_bottom(),
        "aget-boolean in or-int must not yield Bottom"
    );
    assert_eq!(t.value(bit), &prim(Prim::Boolean));
    assert_eq!(t.value(combined), &prim(Prim::Int));
    let r = t
        .repair_at(site(or_inst, 1))
        .expect("boolean operand of or-int gets BoolToInt repair");
    assert_eq!(r.kind, RepairKind::Boolean);
    assert_eq!(r.conversion, Conversion::BoolToInt);
}

#[test]
fn stale_parameter_range_gives_way_to_external_class_with_unknown_subtyping() {
    // d8 --release / R8 leaves only parameter debug ranges spanning the whole method; when an
    // external class (whose hierarchy against the parameter class is Unknown because neither
    // is defined in the program) reuses a parameter's register, the bytecode's own type wins
    // and Marks::DECLARED_CONFLICT is set.
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let str_ty = ids.ty("Ljava/lang/String;");
    let cs_ty = ids.ty("Ljava/lang/CharSequence;");
    assert_eq!(p.is_subtype(cs_ty, str_ty), dexrs_model::Subtype::Unknown);
    let mut b = Build::new(m);
    let e = b.block();
    let p0 = b.param(TypeHint::Exact(str_ty));
    let cast = b.op(e, TypeHint::Exact(cs_ty), |dst| Op::CheckCast {
        dst,
        obj: p0,
        ty: cs_ty,
    });
    b.term(e, Terminator::Return(None));
    let ir = b.finish();
    let mut decl = declared(m, vec![Type::class(str_ty)], prim(Prim::Void));
    decl.locals = vec![Some(Type::class(str_ty))];
    decl.bindings = bind_l0(&[(p0, 0), (cast, 2)]);
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(cast), &Type::class(cs_ty));
    assert!(t.marks(cast).contains(Marks::DECLARED_CONFLICT));
}

#[test]
fn stale_parameter_range_at_loop_header_phi_gives_way_to_exception() {
    // Tail-recursive loop back to code unit 0: parameter `l0: Object` binds the loop-header
    // phi `v1` at @0000 rather than `v0 = param 0`. A later `Throwable` reusing `l0`'s
    // register must still keep `Throwable` rather than widening to `Object`.
    let p = program("java-types.dex");
    let ids = Ids { p: &p };
    let m = own(&ids);
    let obj_ty = ids.ty("Ljava/lang/Object;");
    let throwable_ty = ids.ty("Ljava/lang/Throwable;");
    let mut b = Build::new(m);
    let entry = b.block();
    let header = b.block();
    let handler = b.block();
    let p0 = b.param(TypeHint::Exact(obj_ty));
    b.goto(entry, header);
    let (loop_v, loop_phi) = b.phi(header, TypeHint::Ref);
    b.b.set_phi_args(loop_phi, &[p0, loop_v]);
    b.b.add_catch(header, None, handler);
    b.goto(header, header);
    let ex = b.op(handler, TypeHint::Exact(throwable_ty), |dst| {
        Op::Exception { dst }
    });
    b.term(handler, Terminator::Throw(ex));
    let ir = b.finish();
    let mut decl = declared(m, vec![Type::class(obj_ty)], prim(Prim::Void));
    decl.locals = vec![Some(Type::class(obj_ty))];
    decl.bindings = vec![
        LocalBinding {
            local: LocalRangeId(0),
            value: loop_v,
            at: CodeUnit(0),
        },
        LocalBinding {
            local: LocalRangeId(0),
            value: ex,
            at: CodeUnit(4),
        },
    ];
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(ex), &Type::class(throwable_ty));
}

#[test]
fn chained_phi_of_interfaces_specialises_to_common_return_interface() {
    // `phi1 = phi(Plus, IntOp$1)` (no direct use other than `phi2`, both implementing `IntOp`)
    // feeding `phi2 = phi(phi1, IntOp)` returned as `IntOp`: both phis specialise to `IntOp`
    // instead of widening to `Object`.
    let raw = read("java-interfaces.dex");
    let mut p = Program::new();
    p.add_dex(
        "java-interfaces.dex",
        Dex::open(&raw).unwrap(),
        Role::Primary,
    )
    .unwrap();
    p.finish().unwrap();
    let m = p
        .classes()
        .find_map(|c| c.methods.first().map(|md| md.id))
        .unwrap();
    let s = p.symbols();
    let iface = s
        .lookup_type("Lfx/java/interfaces/Interfaces$IntOp;")
        .unwrap();
    let impl1 = s
        .lookup_type("Lfx/java/interfaces/Interfaces$Plus;")
        .unwrap();
    let impl2 = s
        .lookup_type("Lfx/java/interfaces/Interfaces$IntOp$1;")
        .unwrap();
    let z_ty = s.lookup_type("Z").unwrap();
    let mut b = Build::new(m);
    let z = b.param(TypeHint::Exact(z_ty));
    let a = b.param(TypeHint::Exact(impl1));
    let bb = b.param(TypeHint::Exact(impl2));
    let c = b.param(TypeHint::Exact(iface));
    let e = b.block();
    let b1 = b.block();
    let b2 = b.block();
    let j1 = b.block();
    let b3 = b.block();
    let j2 = b.block();
    branch(&mut b, e, z, b1, b3);
    branch(&mut b, b1, z, b2, j1);
    b.goto(b2, j1);
    let (phi1, p1) = b.phi(j1, TypeHint::Ref);
    b.b.set_phi_args(p1, &[a, bb]);
    b.goto(j1, j2);
    b.goto(b3, j2);
    let (phi2, p2) = b.phi(j2, TypeHint::Ref);
    b.b.set_phi_args(p2, &[phi1, c]);
    b.term(j2, Terminator::Return(Some(phi2)));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![
            prim(Prim::Boolean),
            Type::class(impl1),
            Type::class(impl2),
            Type::class(iface),
        ],
        Type::class(iface),
    );
    let t = infer(&p, &ir, &decl);
    assert_eq!(t.value(phi1), &Type::class(iface));
    assert_eq!(t.value(phi2), &Type::class(iface));
}

// ---- docs/KOTLIN.md §2.3: the nullability dataflow of a Kotlin method ----

mod nullness;
