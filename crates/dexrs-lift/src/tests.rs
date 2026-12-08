//! Unit tests with hand-assembled code: the SSA rules of `docs/IR.md` §2 and §3, the
//! block splitting, the hints and the error policy.

#![allow(
    clippy::many_single_char_names,
    reason = "every case names its file builder c, its assembler a and its method m"
)]

use dexrs_format::{Dex, MethodIdx};
use dexrs_insn::{CodeUnit, Opcode as O};
use dexrs_ir::{
    BlockId, ConstValue, Def, EdgeKind, ElemKind, Fuel, InvokeKind, InvokeTarget, MethodIr, Op,
    Terminator, TypeHint, ValueId, VarName,
};
use dexrs_model::{DexId, Prim, Program, Role};

use crate::testdex::{Asm, Builder, ClassItem, CodeItem, Handler, MethodItem, Value};
use crate::{Error, lift_method};
use dexrs_format::bytes::encode_uleb128;

const PUBLIC: u32 = 0x1;
const STATIC: u32 = 0x8;

/// One class `LT;` whose methods the test assembles.
struct Case {
    d: Builder,
    class: u32,
    direct: Vec<MethodItem>,
    virtuals: Vec<MethodItem>,
}

impl Case {
    fn new() -> Self {
        let mut d = Builder::new();
        let class = d.type_("LT;");
        for t in [
            "Ljava/lang/Object;",
            "Ljava/lang/Throwable;",
            "Ljava/lang/String;",
            "Ljava/lang/Class;",
        ] {
            d.type_(t);
        }
        Self {
            d,
            class,
            direct: Vec::new(),
            virtuals: Vec::new(),
        }
    }

    /// A method `LT;->name` declared but not defined: a callee.
    fn callee(&mut self, name: &str, ret: &str, params: &[&str]) -> u32 {
        self.d.method("LT;", name, ret, params)
    }

    fn static_method(&mut self, name: &str, ret: &str, params: &[&str], code: CodeItem) -> u32 {
        let m = self.d.method("LT;", name, ret, params);
        self.direct.push(MethodItem {
            method: m,
            access: PUBLIC | STATIC,
            code: Some(code),
        });
        m
    }

    fn instance_method(&mut self, name: &str, ret: &str, params: &[&str], code: CodeItem) -> u32 {
        let m = self.d.method("LT;", name, ret, params);
        self.virtuals.push(MethodItem {
            method: m,
            access: PUBLIC,
            code: Some(code),
        });
        m
    }

    fn build(mut self) -> Vec<u8> {
        self.direct.sort_by_key(|m| m.method);
        self.virtuals.sort_by_key(|m| m.method);
        let superclass = Some(self.d.type_("Ljava/lang/Object;"));
        self.d.classes.push(ClassItem {
            class: self.class,
            access: PUBLIC,
            superclass,
            direct: self.direct,
            virtuals: self.virtuals,
        });
        self.d.build()
    }
}

fn code(registers: u16, ins: u16, a: &Asm) -> CodeItem {
    CodeItem {
        registers,
        ins,
        outs: 5,
        insns: a.finish(),
        ..CodeItem::default()
    }
}

/// Lifts method `m` of `c`; a lifted method must pass both verifiers.
fn lift(c: Case, m: u32) -> Result<(MethodIr, String), Error> {
    let bytes = c.build();
    let dex = Dex::open(&bytes).expect("the builder writes a readable file");
    let mut program = Program::new();
    program.add_dex("t.dex", dex, Role::Primary).unwrap();
    program.finish().unwrap();
    let id = program
        .dex_map(DexId(0))
        .unwrap()
        .method(MethodIdx(m))
        .unwrap();
    let ir = lift_method(&program, id, &mut Fuel::unlimited())?;
    let text = dexrs_ir::print(&ir, program.symbols());
    if let Err(e) = dexrs_ir::verify_with(&ir, program.symbols()) {
        panic!("{e}\n{text}");
    }
    Ok((ir, text))
}

fn lift_ok(c: Case, m: u32) -> (MethodIr, String) {
    lift(c, m).unwrap_or_else(|e| panic!("lift failed: {e}"))
}

fn lift_err(c: Case, m: u32) -> Error {
    match lift(c, m) {
        Ok((_, text)) => panic!("lifted malformed code:\n{text}"),
        Err(e) => e,
    }
}

/// The real block starting at code unit `at` (the last one, after any synthetic block).
fn block_at(ir: &MethodIr, at: u32) -> BlockId {
    ir.block_ids()
        .rev()
        .find(|&b| ir.blocks[b.index()].start == CodeUnit(at))
        .unwrap_or_else(|| panic!("no block at {at:04x}"))
}

/// The phis of block `b` with their arguments.
fn phis(ir: &MethodIr, b: BlockId) -> Vec<(ValueId, Vec<ValueId>)> {
    ir.insts_of(b)
        .filter_map(|(_, inst)| match inst.op {
            Op::Phi { dst, args } => Some((dst, ir.operands_of(args).to_vec())),
            _ => None,
        })
        .collect()
}

fn all_phis(ir: &MethodIr) -> usize {
    ir.insts.iter().filter(|i| i.op.is_phi()).count()
}

/// The constant that defines `v`, if a `Const` does.
fn konst(ir: &MethodIr, v: ValueId) -> Option<ConstValue> {
    let i = ir.values[v.index()].def.inst()?;
    match ir.insts[i.index()].op {
        Op::Const { value, .. } => Some(value),
        _ => None,
    }
}

fn i32_of(ir: &MethodIr, v: ValueId) -> Option<i32> {
    match konst(ir, v)? {
        ConstValue::I32(x) => Some(x),
        _ => None,
    }
}

fn hint(ir: &MethodIr, v: ValueId) -> TypeHint {
    ir.values[v.index()].hint
}

fn returned(ir: &MethodIr, b: BlockId) -> ValueId {
    match ir.blocks[b.index()].term {
        Terminator::Return(Some(v)) => v,
        other => panic!("{other:?} is no return of a value"),
    }
}

fn may_throw(c: &mut Case) -> u32 {
    c.callee("may", "V", &[])
}

// ---- SSA rules ----

#[test]
fn a_diamond_joins_with_a_phi_in_predecessor_order() {
    let mut c = Case::new();
    let mut a = Asm::new();
    a.ifz(O::IfEqz, 1, "else")
        .i11n(O::Const4, 0, 1)
        .goto("join")
        .label("else")
        .i11n(O::Const4, 0, 2)
        .label("join")
        .i11x(O::Return, 0);
    let m = c.static_method("f", "I", &["I"], code(2, 1, &a));
    let (ir, text) = lift_ok(c, m);
    assert_eq!(ir.blocks.len(), 4, "{text}");
    let join = block_at(&ir, a.at("join"));
    let ps = phis(&ir, join);
    assert_eq!(ps.len(), 1, "{text}");
    let (phi, args) = &ps[0];
    let preds: Vec<_> = ir.blocks[join.index()]
        .preds
        .iter()
        .map(|p| p.edge)
        .collect();
    assert_eq!(preds, [EdgeKind::Jump, EdgeKind::Fallthrough], "{text}");
    let consts: Vec<_> = args.iter().map(|&v| i32_of(&ir, v)).collect();
    assert_eq!(consts, [Some(1), Some(2)], "{text}");
    assert_eq!(returned(&ir, join), *phi);
    assert_eq!(hint(&ir, *phi), TypeHint::Int32);
    match ir.blocks[0].term {
        Terminator::If { rhs: None, lhs, .. } => assert_eq!(lhs, ir.params[0]),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_loop_header_gets_phis_for_what_the_loop_changes_only() {
    let mut c = Case::new();
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 0)
        .i11n(O::Const4, 1, 0)
        .label("loop")
        .if_(O::IfGe, 1, 2, "end")
        .i12x(O::AddInt2addr, 0, 1)
        .i22b(O::AddIntLit8, 1, 1, 1)
        .goto("loop")
        .label("end")
        .i11x(O::Return, 0);
    let m = c.static_method("sum", "I", &["I"], code(3, 1, &a));
    let (ir, text) = lift_ok(c, m);
    let header = block_at(&ir, a.at("loop"));
    let ps = phis(&ir, header);
    // s and i change in the loop; n (the parameter) does not, so its phi was trivial.
    assert_eq!(ps.len(), 2, "{text}");
    assert_eq!(all_phis(&ir), 2, "{text}");
    for (_, args) in &ps {
        assert_eq!(args.len(), 2, "{text}");
        assert_eq!(
            i32_of(&ir, args[0]),
            Some(0),
            "the entry edge brings 0\n{text}"
        );
        assert!(
            i32_of(&ir, args[1]).is_none(),
            "the back edge brings the sum\n{text}"
        );
    }
    match ir.blocks[header.index()].term {
        Terminator::If { rhs: Some(r), .. } => assert_eq!(r, ir.params[0], "{text}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn trivial_phis_are_removed_through_chains() {
    // Two nested loops that never write v0: every phi of v0 is trivial, including the
    // inner header's, which uses the outer one.
    let mut c = Case::new();
    let mut a = Asm::new();
    a.label("outer")
        .label("inner")
        .ifz(O::IfEqz, 1, "next")
        .goto("inner")
        .label("next")
        .ifz(O::IfNez, 1, "outer")
        .i11x(O::Return, 0);
    let m = c.static_method("f", "I", &["I", "I"], code(2, 2, &a));
    let (ir, text) = lift_ok(c, m);
    assert_eq!(all_phis(&ir), 0, "{text}");
    let ret = ir
        .block_ids()
        .find(|&b| matches!(ir.blocks[b.index()].term, Terminator::Return(_)))
        .unwrap();
    assert_eq!(returned(&ir, ret), ir.params[0], "{text}");
}

#[test]
fn an_exception_edge_carries_the_state_before_the_throwing_instruction() {
    let mut c = Case::new();
    let may = may_throw(&mut c);
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 1)
        .label("try")
        .i11n(O::Const4, 0, 2)
        .i35c(O::InvokeStatic, &[], may)
        .i11n(O::Const4, 0, 3)
        .i35c(O::InvokeStatic, &[], may)
        .i11n(O::Const4, 0, 4)
        .label("end")
        .i11x(O::Return, 0)
        .label("handler")
        .i11x(O::MoveException, 1)
        .i11x(O::Return, 0);
    let mut item = code(2, 0, &a);
    item.tries = vec![(a.at("try"), (a.at("end") - a.at("try")) as u16, 0)];
    item.handlers = vec![Handler {
        catches: vec![],
        catch_all: Some(a.at("handler")),
    }];
    let m = c.static_method("f", "I", &[], item);
    let (ir, text) = lift_ok(c, m);
    let handler = block_at(&ir, a.at("handler"));
    let preds = &ir.blocks[handler.index()].preds;
    assert_eq!(preds.len(), 2, "{text}");
    assert!(
        preds.iter().all(|p| p.edge == EdgeKind::Catch(None)),
        "{text}"
    );
    let ps = phis(&ir, handler);
    assert_eq!(ps.len(), 1, "{text}");
    let consts: Vec<_> = ps[0].1.iter().map(|&v| i32_of(&ir, v)).collect();
    // Each invoke starts its block, and its own block's later write (3, 4) is not seen.
    assert_eq!(consts, [Some(2), Some(3)], "{text}");
    assert_eq!(returned(&ir, handler), ps[0].0, "{text}");
    // The handler's Exception is a catch-all: Throwable.
    let exc = ir
        .insts_of(handler)
        .find_map(|(_, i)| match i.op {
            Op::Exception { dst } => Some(dst),
            _ => None,
        })
        .unwrap();
    assert!(matches!(ir.values[exc.index()].def, Def::Exception(_)));
    assert!(matches!(hint(&ir, exc), TypeHint::Exact(_)), "{text}");
}

#[test]
fn a_write_to_either_register_of_a_pair_kills_it() {
    let mut c = Case::new();
    let mut a = Asm::new();
    a.i21s(O::ConstWide16, 0, 5)
        .i11n(O::Const4, 1, 7)
        .i11x(O::ReturnWide, 0);
    let m = c.static_method("high", "J", &[], code(2, 0, &a));
    assert_eq!(
        lift_err(c, m),
        Error::WidthMismatch {
            at: CodeUnit(3),
            reg: 0,
            wide: true
        }
    );

    let mut c = Case::new();
    let mut a = Asm::new();
    a.i21s(O::ConstWide16, 0, 5)
        .i11n(O::Const4, 0, 7)
        .i11x(O::ReturnWide, 0);
    let m = c.static_method("low", "J", &[], code(2, 0, &a));
    assert!(matches!(
        lift_err(c, m),
        Error::WidthMismatch {
            reg: 0,
            wide: true,
            ..
        }
    ));

    // A pair written over the high half of another kills the first and lives itself.
    let mut c = Case::new();
    let mut a = Asm::new();
    a.i21s(O::ConstWide16, 0, 5)
        .i21s(O::ConstWide16, 1, 6)
        .i11x(O::ReturnWide, 1);
    let m = c.static_method("over", "J", &[], code(3, 0, &a));
    let (ir, text) = lift_ok(c, m);
    let ret = returned(&ir, BlockId(0));
    assert_eq!(konst(&ir, ret), Some(ConstValue::I64(6)), "{text}");
    assert_eq!(hint(&ir, ret), TypeHint::Wide);

    let mut c = Case::new();
    let mut a = Asm::new();
    a.i21s(O::ConstWide16, 0, 5)
        .i21s(O::ConstWide16, 1, 6)
        .i11x(O::ReturnWide, 0);
    let m = c.static_method("killed", "J", &[], code(3, 0, &a));
    assert!(matches!(
        lift_err(c, m),
        Error::WidthMismatch {
            reg: 0,
            wide: true,
            ..
        }
    ));

    // A narrow read of half a pair is an error too.
    let mut c = Case::new();
    let mut a = Asm::new();
    a.i21s(O::ConstWide16, 0, 5).i11x(O::Return, 1);
    let m = c.static_method("half", "I", &[], code(2, 0, &a));
    assert_eq!(
        lift_err(c, m),
        Error::WidthMismatch {
            at: CodeUnit(2),
            reg: 1,
            wide: false
        }
    );
}

#[test]
fn wide_values_flow_through_phis_as_pairs() {
    let mut c = Case::new();
    let mut a = Asm::new();
    a.ifz(O::IfEqz, 2, "else")
        .i21s(O::ConstWide16, 0, 1)
        .goto("join")
        .label("else")
        .i21s(O::ConstWide16, 0, 2)
        .label("join")
        .i11x(O::ReturnWide, 0);
    let m = c.static_method("f", "J", &["I"], code(3, 1, &a));
    let (ir, text) = lift_ok(c, m);
    let join = block_at(&ir, a.at("join"));
    let ps = phis(&ir, join);
    assert_eq!(ps.len(), 1, "one phi for the pair\n{text}");
    assert_eq!(hint(&ir, ps[0].0), TypeHint::Wide, "{text}");
}

#[test]
fn move_chains_resolve_to_the_original_value() {
    let mut c = Case::new();
    let mut a = Asm::new();
    a.i12x(O::Move, 0, 3)
        .i22x(O::MoveFrom16, 1, 0)
        .i32x(O::Move16, 2, 1)
        .i12x(O::MoveObject, 0, 2)
        .i11x(O::Return, 0);
    let m = c.static_method("f", "I", &["I"], code(4, 1, &a));
    let (ir, text) = lift_ok(c, m);
    assert!(ir.insts.is_empty(), "moves leave no instruction\n{text}");
    assert_eq!(returned(&ir, BlockId(0)), ir.params[0], "{text}");
}

#[test]
fn move_result_folds_into_the_invoke() {
    let mut c = Case::new();
    let id = c.callee("id", "I", &["I"]);
    let v = c.callee("v", "V", &[]);
    let mut a = Asm::new();
    a.i35c(O::InvokeStatic, &[1], id)
        .i11x(O::MoveResult, 0)
        .i35c(O::InvokeStatic, &[], v)
        .i11x(O::Return, 0);
    let m = c.static_method("f", "I", &["I"], code(2, 1, &a));
    let (ir, text) = lift_ok(c, m);
    let invokes: Vec<_> = ir
        .insts
        .iter()
        .filter_map(|i| match i.op {
            Op::Invoke {
                dst, kind, args, ..
            } => Some((dst, kind, ir.operands_of(args).to_vec())),
            _ => None,
        })
        .collect();
    assert_eq!(invokes.len(), 2, "{text}");
    let (dst, kind, args) = &invokes[0];
    assert_eq!(*kind, InvokeKind::Static);
    assert_eq!(args, &[ir.params[0]]);
    let dst = dst.expect("move-result gives the invoke a result");
    assert_eq!(returned(&ir, BlockId(0)), dst, "{text}");
    assert!(matches!(hint(&ir, dst), TypeHint::Exact(_)), "{text}");
    assert_eq!(invokes[1].0, None, "no move-result, no result\n{text}");
}

#[test]
fn filled_new_array_takes_its_move_result_object() {
    let mut c = Case::new();
    let arr = c.d.type_("[I");
    let mut a = Asm::new();
    a.i35c(O::FilledNewArray, &[1, 1], arr)
        .i11x(O::MoveResultObject, 0)
        .i11x(O::ReturnObject, 0);
    let m = c.static_method("f", "[I", &["I"], code(2, 1, &a));
    let (ir, text) = lift_ok(c, m);
    let Op::FilledNewArray {
        dst: Some(dst),
        elems,
        ..
    } = ir.insts[0].op
    else {
        panic!("{text}");
    };
    assert_eq!(ir.operands_of(elems), [ir.params[0], ir.params[0]]);
    assert_eq!(returned(&ir, BlockId(0)), dst);
}

#[test]
fn unreachable_code_is_not_lifted() {
    let mut c = Case::new();
    let may = may_throw(&mut c);
    let mut a = Asm::new();
    a.i10x(O::ReturnVoid)
        .label("dead")
        .i11n(O::Const4, 0, 1)
        .i35c(O::InvokeStatic, &[], may)
        .i10x(O::ReturnVoid)
        .label("handler")
        .i10x(O::ReturnVoid)
        // Junk after the last instruction: an undefined opcode.
        .raw(&[0x003e]);
    let mut item = code(1, 0, &a);
    // The try range covers only unreachable code, so its handler is not lifted.
    item.tries = vec![(a.at("dead"), 4, 0)];
    item.handlers = vec![Handler {
        catches: vec![],
        catch_all: Some(a.at("handler")),
    }];
    let m = c.static_method("f", "V", &[], item);
    let (ir, text) = lift_ok(c, m);
    assert_eq!(ir.blocks.len(), 1, "{text}");
    assert!(ir.insts.is_empty(), "{text}");
    assert_eq!(ir.meta.tries.len(), 1, "the meta keeps every try range");
}

#[test]
fn a_handler_shared_by_two_try_ranges_has_one_edge_from_each() {
    let mut c = Case::new();
    let may = may_throw(&mut c);
    let mut a = Asm::new();
    a.label("t1")
        .i35c(O::InvokeStatic, &[], may)
        .label("gap")
        .i10x(O::Nop)
        .label("t2")
        .i35c(O::InvokeStatic, &[], may)
        .label("end")
        .i10x(O::ReturnVoid)
        .label("handler")
        .i11x(O::MoveException, 0)
        .i11x(O::Throw, 0);
    let mut item = code(1, 0, &a);
    item.tries = vec![(a.at("t1"), 3, 0), (a.at("t2"), 3, 0)];
    let ex = c.d.type_("Ljava/lang/Exception;");
    item.handlers = vec![Handler {
        catches: vec![(ex, a.at("handler"))],
        catch_all: None,
    }];
    let m = c.static_method("f", "V", &[], item);
    let (ir, text) = lift_ok(c, m);
    let handler = block_at(&ir, a.at("handler"));
    let preds: Vec<_> = ir.blocks[handler.index()]
        .preds
        .iter()
        .map(|p| (ir.blocks[p.block.index()].start.0, p.edge))
        .collect();
    assert_eq!(preds.len(), 2, "{text}");
    assert_eq!(preds[0].0, a.at("t1"), "{text}");
    assert_eq!(preds[1].0, a.at("t2"), "{text}");
    assert!(
        preds
            .iter()
            .all(|p| matches!(p.1, EdgeKind::Catch(Some(_)))),
        "{text}"
    );
    // The nop between the ranges is its own block, without catches.
    let gap = block_at(&ir, a.at("gap"));
    assert!(ir.blocks[gap.index()].catches.is_empty(), "{text}");
    assert_eq!(ir.meta.tries.len(), 2);
}

#[test]
fn typed_catches_keep_their_order_and_the_catch_all_comes_last() {
    let mut c = Case::new();
    let may = may_throw(&mut c);
    let io = c.d.type_("Ljava/io/IOException;");
    let rt = c.d.type_("Ljava/lang/RuntimeException;");
    let mut a = Asm::new();
    a.label("try")
        .i35c(O::InvokeStatic, &[], may)
        .label("end")
        .i10x(O::ReturnVoid)
        .label("h_io")
        .i11x(O::MoveException, 0)
        .i10x(O::ReturnVoid)
        .label("h_rt")
        .i11x(O::MoveException, 0)
        .i10x(O::ReturnVoid)
        .label("h_dup")
        .i11x(O::MoveException, 0)
        .i10x(O::ReturnVoid)
        .label("h_any")
        .i11x(O::MoveException, 0)
        .i10x(O::ReturnVoid);
    let mut item = code(1, 0, &a);
    item.tries = vec![(a.at("try"), 3, 0)];
    item.handlers = vec![Handler {
        // A second handler for IOException is never entered.
        catches: vec![(io, a.at("h_io")), (rt, a.at("h_rt")), (io, a.at("h_dup"))],
        catch_all: Some(a.at("h_any")),
    }];
    let m = c.static_method("f", "V", &[], item);
    let (ir, text) = lift_ok(c, m);
    let thrower = &ir.blocks[0];
    let handlers: Vec<_> = thrower
        .catches
        .iter()
        .map(|c| ir.blocks[c.handler.index()].start.0)
        .collect();
    assert_eq!(
        handlers,
        [a.at("h_io"), a.at("h_rt"), a.at("h_any")],
        "{text}"
    );
    assert!(thrower.catches[0].ty.is_some() && thrower.catches[2].ty.is_none());
    let edges: Vec<_> = thrower.succs.iter().map(|s| s.edge).collect();
    assert!(
        matches!(
            edges[..],
            [
                EdgeKind::Fallthrough,
                EdgeKind::Catch(Some(_)),
                EdgeKind::Catch(Some(_)),
                EdgeKind::Catch(None)
            ]
        ),
        "{text}"
    );
    assert!(
        ir.blocks.iter().all(|b| b.start.0 != a.at("h_dup")),
        "the shadowed handler is unreachable\n{text}"
    );
    // The meta keeps all four handlers in the file's order.
    assert_eq!(ir.meta.tries[0].handlers.len(), 4);
    // Each handler's exception has its catch type.
    let exc_hint = |at| {
        let b = block_at(&ir, at);
        ir.insts_of(b)
            .find_map(|(_, i)| match i.op {
                Op::Exception { dst } => Some(hint(&ir, dst)),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(
        exc_hint(a.at("h_io")),
        TypeHint::Exact(thrower.catches[0].ty.unwrap())
    );
    assert_eq!(
        exc_hint(a.at("h_rt")),
        TypeHint::Exact(thrower.catches[1].ty.unwrap())
    );
    assert!(matches!(exc_hint(a.at("h_any")), TypeHint::Exact(_)));
}

#[test]
fn a_handler_entered_through_different_types_has_a_ref_exception() {
    let mut c = Case::new();
    let may = may_throw(&mut c);
    let io = c.d.type_("Ljava/io/IOException;");
    let mut a = Asm::new();
    a.label("t1")
        .i35c(O::InvokeStatic, &[], may)
        .label("t2")
        .i35c(O::InvokeStatic, &[], may)
        .i10x(O::ReturnVoid)
        .label("h")
        .i11x(O::MoveException, 0)
        .i11x(O::Throw, 0);
    let mut item = code(1, 0, &a);
    item.tries = vec![(a.at("t1"), 3, 0), (a.at("t2"), 3, 1)];
    item.handlers = vec![
        Handler {
            catches: vec![(io, a.at("h"))],
            catch_all: None,
        },
        Handler {
            catches: vec![],
            catch_all: Some(a.at("h")),
        },
    ];
    let m = c.static_method("f", "V", &[], item);
    let (ir, text) = lift_ok(c, m);
    let h = block_at(&ir, a.at("h"));
    let exc = ir
        .insts_of(h)
        .find_map(|(_, i)| match i.op {
            Op::Exception { dst } => Some(dst),
            _ => None,
        })
        .unwrap();
    assert_eq!(hint(&ir, exc), TypeHint::Ref, "{text}");
    match ir.blocks[h.index()].term {
        Terminator::Throw(v) => assert_eq!(v, exc),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_switch_with_duplicate_targets_gives_one_edge_and_one_phi_argument_per_case() {
    let mut c = Case::new();
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 1)
        .label("switch")
        .i31t(O::PackedSwitch, 1, "payload")
        .i11n(O::Const4, 0, 5)
        .label("join")
        .i11x(O::Return, 0)
        .align()
        .label("payload")
        .packed_payload("switch", 10, &["join", "join"]);
    let m = c.static_method("f", "I", &["I"], code(2, 1, &a));
    let (ir, text) = lift_ok(c, m);
    // The switch shares block 0 with the const before it.
    let Terminator::Switch { table, .. } = ir.blocks[0].term else {
        panic!("{text}");
    };
    let keys: Vec<_> = ir.switch_tables[table.index()]
        .cases
        .iter()
        .map(|c| c.key)
        .collect();
    assert_eq!(keys, [10, 11], "{text}");
    let join = block_at(&ir, a.at("join"));
    let preds: Vec<_> = ir.blocks[join.index()]
        .preds
        .iter()
        .map(|p| p.edge)
        .collect();
    assert_eq!(
        preds,
        [
            EdgeKind::Switch(10),
            EdgeKind::Switch(11),
            EdgeKind::Fallthrough
        ],
        "{text}"
    );
    let ps = phis(&ir, join);
    assert_eq!(ps.len(), 1, "{text}");
    let consts: Vec<_> = ps[0].1.iter().map(|&v| i32_of(&ir, v)).collect();
    assert_eq!(consts, [Some(1), Some(1), Some(5)], "{text}");
}

#[test]
fn sparse_switches_keep_their_ascending_keys_and_reject_unsorted_ones() {
    let mut c = Case::new();
    let mut a = Asm::new();
    a.label("switch")
        .i31t(O::SparseSwitch, 0, "payload")
        .i10x(O::ReturnVoid)
        .label("a")
        .i10x(O::ReturnVoid)
        .label("b")
        .i10x(O::ReturnVoid)
        .align()
        .label("payload")
        .sparse_payload("switch", &[(-5, "a"), (100, "b")]);
    let m = c.static_method("f", "V", &["I"], code(1, 1, &a));
    let (ir, text) = lift_ok(c, m);
    let keys: Vec<_> = ir.switch_tables[0].cases.iter().map(|c| c.key).collect();
    assert_eq!(keys, [-5, 100], "{text}");

    let mut c = Case::new();
    let mut a = Asm::new();
    a.label("switch")
        .i31t(O::SparseSwitch, 0, "payload")
        .i10x(O::ReturnVoid)
        .label("a")
        .i10x(O::ReturnVoid)
        .align()
        .label("payload")
        .sparse_payload("switch", &[(7, "a"), (7, "a")]);
    let m = c.static_method("f", "V", &["I"], code(1, 1, &a));
    assert!(matches!(
        lift_err(c, m),
        Error::Malformed {
            at: CodeUnit(0),
            ..
        }
    ));
}

#[test]
fn a_branch_to_the_first_instruction_gets_an_empty_entry_block() {
    let mut c = Case::new();
    let mut a = Asm::new();
    a.label("top")
        .i22b(O::AddIntLit8, 0, 0, 1)
        .ifz(O::IfNez, 0, "top")
        .i11x(O::Return, 0);
    let m = c.static_method("f", "I", &["I"], code(1, 1, &a));
    let (ir, text) = lift_ok(c, m);
    assert_eq!(ir.entry, BlockId(0));
    let entry = &ir.blocks[0];
    assert!(entry.insts.is_empty() && entry.term_at.is_none(), "{text}");
    assert_eq!(entry.term, Terminator::Goto(BlockId(1)));
    let top = &ir.blocks[1];
    assert_eq!(top.start, CodeUnit(0));
    let preds: Vec<_> = top.preds.iter().map(|p| (p.block, p.edge)).collect();
    assert_eq!(
        preds,
        [
            (BlockId(0), EdgeKind::Fallthrough),
            (BlockId(1), EdgeKind::IfTrue)
        ],
        "{text}"
    );
    assert_eq!(phis(&ir, BlockId(1)).len(), 1, "{text}");
}

#[test]
fn a_handler_also_reached_normally_gets_its_own_exception_block() {
    let mut c = Case::new();
    let may = may_throw(&mut c);
    let mut a = Asm::new();
    a.label("try")
        .i35c(O::InvokeStatic, &[], may)
        .label("end")
        .label("handler")
        .i10x(O::ReturnVoid);
    let mut item = code(1, 0, &a);
    item.tries = vec![(a.at("try"), 3, 0)];
    item.handlers = vec![Handler {
        catches: vec![],
        catch_all: Some(a.at("handler")),
    }];
    let m = c.static_method("f", "V", &[], item);
    let (ir, text) = lift_ok(c, m);
    // B0 throws; B1 (synthetic) catches and falls through into B2, the return.
    assert_eq!(ir.blocks.len(), 3, "{text}");
    let synthetic = &ir.blocks[1];
    assert_eq!(synthetic.start.0, a.at("handler"));
    assert!(synthetic.preds.iter().all(|p| p.edge.is_catch()), "{text}");
    assert!(matches!(
        ir.insts[synthetic.insts[0].index()].op,
        Op::Exception { .. }
    ));
    assert_eq!(synthetic.term, Terminator::Goto(BlockId(2)));
    let preds: Vec<_> = ir.blocks[2]
        .preds
        .iter()
        .map(|p| (p.block, p.edge))
        .collect();
    assert_eq!(
        preds,
        [
            (BlockId(0), EdgeKind::Fallthrough),
            (BlockId(1), EdgeKind::Fallthrough)
        ],
        "{text}"
    );
}

#[test]
fn move_exception_reached_without_a_throw_is_rejected() {
    let mut c = Case::new();
    let may = may_throw(&mut c);
    let mut a = Asm::new();
    a.label("try")
        .i35c(O::InvokeStatic, &[], may)
        .label("handler")
        .i11x(O::MoveException, 0)
        .i10x(O::ReturnVoid);
    let mut item = code(1, 0, &a);
    item.tries = vec![(a.at("try"), 3, 0)];
    item.handlers = vec![Handler {
        catches: vec![],
        catch_all: Some(a.at("handler")),
    }];
    let m = c.static_method("f", "V", &[], item);
    assert_eq!(
        lift_err(c, m),
        Error::Malformed {
            at: CodeUnit(3),
            what: "move-exception is reachable other than by a thrown exception"
        }
    );
}

#[test]
fn every_throwing_instruction_in_a_try_starts_a_block() {
    let mut c = Case::new();
    let field = c.d.field("LT;", "x", "I");
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 0)
        .label("try")
        .i11n(O::Const4, 1, 1)
        .i23x(O::DivInt, 1, 1, 2)
        .i22c(O::Iget, 2, 3, field)
        .i23x(O::AddInt, 1, 1, 2)
        .label("end")
        .i23x(O::DivInt, 1, 1, 2)
        .i11x(O::Return, 1)
        .label("handler")
        .i11x(O::Return, 0);
    let mut item = code(4, 2, &a);
    item.tries = vec![(a.at("try"), (a.at("end") - a.at("try")) as u16, 0)];
    item.handlers = vec![Handler {
        catches: vec![],
        catch_all: Some(a.at("handler")),
    }];
    let m = c.instance_method("f", "I", &["I"], item);
    let (ir, text) = lift_ok(c, m);
    let starts: Vec<_> = ir
        .blocks
        .iter()
        .map(|b| (b.start.0, b.catches.len()))
        .collect();
    // 0: const (outside); 1: const (try start, no throw); 2: div; 4: iget + add; 8: div
    // outside the range, in the block of the range's end; 0xb: the handler.
    assert_eq!(
        starts,
        [(0, 0), (1, 0), (2, 1), (4, 1), (8, 0), (11, 0)],
        "{text}"
    );
}

#[test]
fn a_handler_inside_a_try_range_throws_to_the_outer_handler() {
    let mut c = Case::new();
    let may = may_throw(&mut c);
    let mut a = Asm::new();
    a.label("try")
        .i35c(O::InvokeStatic, &[], may)
        .i10x(O::ReturnVoid)
        .label("inner")
        .i11x(O::MoveException, 0)
        .i35c(O::InvokeStatic, &[], may)
        .i10x(O::ReturnVoid)
        .label("outer")
        .i11x(O::MoveException, 0)
        .i11x(O::Throw, 0);
    let mut item = code(1, 0, &a);
    item.tries = vec![
        (a.at("try"), 3, 0),
        (
            a.at("inner"),
            a.at("outer") as u16 - a.at("inner") as u16,
            1,
        ),
    ];
    item.handlers = vec![
        Handler {
            catches: vec![],
            catch_all: Some(a.at("inner")),
        },
        Handler {
            catches: vec![],
            catch_all: Some(a.at("outer")),
        },
    ];
    let m = c.static_method("f", "V", &[], item);
    let (ir, text) = lift_ok(c, m);
    let inner_invoke = block_at(&ir, a.at("inner") + 1);
    let outer = block_at(&ir, a.at("outer"));
    assert_eq!(
        ir.blocks[inner_invoke.index()].catches[0].handler,
        outer,
        "{text}"
    );
}

#[test]
fn a_catch_all_that_covers_its_own_handler_loops_back_through_catch_edges() {
    // The shape javac and d8 give a synchronized block.
    let mut c = Case::new();
    let may = may_throw(&mut c);
    let mut a = Asm::new();
    a.i11x(O::MonitorEnter, 1)
        .label("try")
        .i35c(O::InvokeStatic, &[], may)
        .i11x(O::MonitorExit, 1)
        .label("end")
        .i10x(O::ReturnVoid)
        .label("handler")
        .i11x(O::MoveException, 0)
        .i11x(O::MonitorExit, 1)
        .i11x(O::Throw, 0)
        .label("handler_end");
    let mut item = code(2, 1, &a);
    item.tries = vec![
        (a.at("try"), (a.at("end") - a.at("try")) as u16, 0),
        (
            a.at("handler") + 1,
            (a.at("handler_end") - a.at("handler") - 1) as u16,
            0,
        ),
    ];
    item.handlers = vec![Handler {
        catches: vec![],
        catch_all: Some(a.at("handler")),
    }];
    let m = c.static_method("f", "V", &["Ljava/lang/Object;"], item);
    let (ir, text) = lift_ok(c, m);
    let handler = block_at(&ir, a.at("handler"));
    let catch_preds = ir.blocks[handler.index()]
        .preds
        .iter()
        .filter(|p| p.edge.is_catch())
        .count();
    // invoke, monitor-exit, and in the handler monitor-exit and throw.
    assert_eq!(catch_preds, 4, "{text}");
    // The monitor object is the parameter everywhere: every phi of it was trivial.
    for inst in &ir.insts {
        if let Op::MonitorEnter { obj } | Op::MonitorExit { obj } = inst.op {
            assert_eq!(obj, ir.params[0], "{text}");
        }
    }
}

#[test]
fn a_try_range_ending_between_an_invoke_and_its_move_result_does_not_split_them() {
    let mut c = Case::new();
    let get = c.callee("get", "I", &[]);
    let mut a = Asm::new();
    a.label("try")
        .i35c(O::InvokeStatic, &[], get)
        .label("end")
        .i11x(O::MoveResult, 0)
        .i23x(O::DivInt, 0, 0, 0)
        .i11x(O::Return, 0)
        .label("handler")
        .i11n(O::Const4, 0, 0)
        .i11x(O::Return, 0);
    let mut item = code(1, 0, &a);
    item.tries = vec![(a.at("try"), 3, 0)];
    item.handlers = vec![Handler {
        catches: vec![],
        catch_all: Some(a.at("handler")),
    }];
    let m = c.static_method("f", "I", &[], item);
    let (ir, text) = lift_ok(c, m);
    let b0 = &ir.blocks[0];
    assert_eq!(b0.catches.len(), 1, "{text}");
    let Op::Invoke {
        dst: Some(result), ..
    } = ir.insts[b0.insts[0].index()].op
    else {
        panic!("{text}");
    };
    // The div after the move-result is outside the range: the next block, no catches.
    let b1 = block_at(&ir, a.at("end") + 1);
    assert!(ir.blocks[b1.index()].catches.is_empty(), "{text}");
    let Op::Binary { lhs, .. } = ir.insts[ir.blocks[b1.index()].insts[0].index()].op else {
        panic!("{text}");
    };
    assert_eq!(lhs, result, "{text}");
}

#[test]
fn an_if_whose_targets_coincide_gives_two_edges_to_one_block() {
    let mut c = Case::new();
    let mut a = Asm::new();
    a.ifz(O::IfEqz, 0, "next").label("next").i11x(O::Return, 0);
    let m = c.static_method("f", "I", &["I"], code(1, 1, &a));
    let (ir, text) = lift_ok(c, m);
    let preds: Vec<_> = ir.blocks[1].preds.iter().map(|p| p.edge).collect();
    assert_eq!(preds, [EdgeKind::IfTrue, EdgeKind::IfFalse], "{text}");
    assert_eq!(all_phis(&ir), 0, "{text}");
}

#[test]
fn a_block_may_jump_to_itself() {
    let mut c = Case::new();
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 0).label("spin").goto32("spin");
    let m = c.static_method("f", "V", &[], code(1, 0, &a));
    let (ir, text) = lift_ok(c, m);
    let spin = block_at(&ir, 1);
    assert_eq!(
        ir.blocks[spin.index()].term,
        Terminator::Goto(spin),
        "{text}"
    );
}

// ---- hints and operations ----

#[test]
fn hints_record_what_the_bytecode_proves() {
    let mut c = Case::new();
    let field = c.d.field("LT;", "s", "Ljava/lang/String;");
    let string = c.d.string("hello");
    let list = c.d.type_("Ljava/util/List;");
    let mut a = Asm::new();
    a.i12x(O::IntToLong, 0, 7) // v0:v1 = (long) p0
        .i12x(O::LongToFloat, 2, 0) // v2 = (float) v0:v1
        .i23x(O::CmpLong, 3, 0, 0)
        .i22c(O::InstanceOf, 4, 8, list) // v8 = p1 (Object)
        .i12x(O::ArrayLength, 5, 9) // v9 = p2 (int[])
        .i21c(O::ConstString, 6, string)
        .i21c(O::SputObject, 6, field)
        .i21c(O::CheckCast, 8, list)
        .i12x(O::NegInt, 6, 7)
        .i11x(O::ReturnObject, 8);
    let m = c.static_method(
        "f",
        "Ljava/util/List;",
        &["I", "Ljava/lang/Object;", "[I"],
        code(10, 3, &a),
    );
    let (ir, text) = lift_ok(c, m);
    let mut seen = Vec::new();
    for inst in &ir.insts {
        if let Some(dst) = inst.op.dst() {
            seen.push((inst.op.name(), hint(&ir, dst)));
        }
    }
    let names: Vec<_> = seen.iter().map(|s| s.0).collect();
    assert_eq!(
        names,
        [
            "unary",
            "unary",
            "compare",
            "instance-of",
            "array-length",
            "const",
            "check-cast",
            "unary"
        ],
        "{text}"
    );
    assert_eq!(seen[0].1, TypeHint::Prim(Prim::Long));
    assert_eq!(seen[1].1, TypeHint::Prim(Prim::Float));
    assert_eq!(seen[2].1, TypeHint::Prim(Prim::Int));
    assert_eq!(seen[3].1, TypeHint::Prim(Prim::Boolean));
    assert_eq!(seen[4].1, TypeHint::Prim(Prim::Int));
    assert!(
        matches!(seen[5].1, TypeHint::Exact(_)),
        "const-string is a String"
    );
    assert!(matches!(seen[6].1, TypeHint::Exact(_)));
    assert_eq!(seen[7].1, TypeHint::Int32, "negation is no conversion");
    for &p in &ir.params {
        assert!(matches!(hint(&ir, p), TypeHint::Exact(_)));
    }
}

#[test]
fn constants_keep_their_bit_patterns() {
    let mut c = Case::new();
    let mut a = Asm::new();
    a.i31i(O::Const, 0, -123_456_789)
        .i21s(O::ConstHigh16, 1, 0x7f80)
        .i51l(O::ConstWide, 2, 0x0123_4567_89ab_cdef)
        .i21s(O::ConstWideHigh16, 4, -0x4000)
        .i31i(O::ConstWide32, 6, -2)
        .i10x(O::ReturnVoid);
    let m = c.static_method("f", "V", &[], code(8, 0, &a));
    let (ir, text) = lift_ok(c, m);
    let consts: Vec<_> = ir
        .insts
        .iter()
        .map(|i| match i.op {
            Op::Const { value, .. } => value,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        consts,
        [
            ConstValue::I32(-123_456_789),
            ConstValue::I32(0x7f80_0000),
            ConstValue::I64(0x0123_4567_89ab_cdef),
            ConstValue::I64(-0x4000 << 48),
            ConstValue::I64(-2)
        ],
        "{text}"
    );
}

#[test]
fn a_zero_used_as_a_reference_is_null() {
    let mut c = Case::new();
    let take = c.callee("take", "V", &["Ljava/lang/Object;", "I"]);
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 0)
        .i11n(O::Const4, 1, 0)
        .i35c(O::InvokeStatic, &[0, 1], take)
        .i10x(O::ReturnVoid);
    let m = c.static_method("f", "V", &[], code(2, 0, &a));
    let (ir, text) = lift_ok(c, m);
    let Op::Invoke { args, .. } = ir.insts[2].op else {
        panic!("{text}");
    };
    let args = ir.operands_of(args);
    assert_eq!(hint(&ir, args[0]), TypeHint::Null, "{text}");
    assert_eq!(hint(&ir, args[1]), TypeHint::Int32, "{text}");
}

#[test]
fn every_arithmetic_form_lifts_with_its_operands() {
    let mut c = Case::new();
    let mut a = Asm::new();
    a.i23x(O::AddInt, 0, 4, 4)
        .i12x(O::SubInt2addr, 0, 4)
        .i22s(O::RsubInt, 1, 0, 100)
        .i22b(O::ShlIntLit8, 1, 1, 3)
        .i23x(O::ShlLong, 2, 5, 0) // v2:v3 = p1:p2 << v0
        .i12x(O::AddLong2addr, 2, 5)
        .i23x(O::AddDouble, 2, 2, 2)
        .i11x(O::ReturnWide, 2);
    let m = c.static_method("f", "D", &["I", "J"], code(7, 3, &a));
    // The return type is double but the value came from long arithmetic: widths agree,
    // which is all the lifter checks.
    let (ir, text) = lift_ok(c, m);
    let ops: Vec<_> = ir
        .insts
        .iter()
        .map(|i| match i.op {
            Op::Binary { op, kind, .. } => format!("{}.{}", op.name(), kind.name()),
            other => other.name().to_owned(),
        })
        .collect();
    assert_eq!(
        ops,
        [
            "add.int",
            "sub.int",
            "const",
            "sub.int",
            "const",
            "shl.int",
            "shl.long",
            "add.long",
            "add.double"
        ],
        "{text}"
    );
    // rsub-int puts the literal on the left.
    let Op::Binary { lhs, rhs, .. } = ir.insts[3].op else {
        panic!()
    };
    assert_eq!(i32_of(&ir, lhs), Some(100), "{text}");
    assert!(i32_of(&ir, rhs).is_none());
}

#[test]
fn array_and_field_accesses_keep_their_width() {
    let mut c = Case::new();
    let fj = c.d.field("LT;", "j", "J");
    let fb = c.d.field("LT;", "b", "Z");
    let mut a = Asm::new();
    a.i23x(O::AgetWide, 0, 4, 5) // v0:v1 = p0[p1]
        .i22c(O::IputWide, 0, 3, fj) // this.j = v0:v1
        .i22c(O::IgetBoolean, 2, 3, fb)
        .i21c(O::SputBoolean, 2, fb)
        .i23x(O::AputWide, 0, 4, 5)
        .i10x(O::ReturnVoid);
    let m = c.instance_method("f", "V", &["[J", "I"], code(6, 3, &a));
    let (ir, text) = lift_ok(c, m);
    let kinds: Vec<_> = ir
        .insts
        .iter()
        .filter_map(|i| match i.op {
            Op::ArrayGet { kind, .. }
            | Op::ArrayPut { kind, .. }
            | Op::InstanceGet { kind, .. }
            | Op::InstancePut { kind, .. }
            | Op::StaticGet { kind, .. }
            | Op::StaticPut { kind, .. } => Some(kind),
            _ => None,
        })
        .collect();
    assert_eq!(
        kinds,
        [
            ElemKind::Wide,
            ElemKind::Wide,
            ElemKind::Boolean,
            ElemKind::Boolean,
            ElemKind::Wide
        ],
        "{text}"
    );

    // A field read whose width does not fit the field is rejected.
    let mut c = Case::new();
    let fj = c.d.field("LT;", "j", "J");
    let mut a = Asm::new();
    a.i21c(O::Sget, 0, fj).i10x(O::ReturnVoid);
    let m = c.static_method("g", "V", &[], code(1, 0, &a));
    assert!(matches!(
        lift_err(c, m),
        Error::Malformed {
            at: CodeUnit(0),
            ..
        }
    ));
}

#[test]
fn invoke_arguments_follow_the_prototype() {
    let mut c = Case::new();
    let take = c.callee("take", "V", &["J", "I"]);
    let virt = c.d.method("Ljava/lang/Object;", "hashCode", "I", &[]);
    let mut a = Asm::new();
    a.i21s(O::ConstWide16, 0, 7)
        .i11n(O::Const4, 2, 1)
        .i35c(O::InvokeStatic, &[0, 1, 2], take)
        .i3rc(O::InvokeStaticRange, 0, 3, take)
        .i35c(O::InvokeVirtual, &[3], virt)
        .i11x(O::MoveResult, 2)
        .i11x(O::Return, 2);
    let m = c.instance_method("f", "I", &[], code(4, 1, &a));
    let (ir, text) = lift_ok(c, m);
    let invokes: Vec<_> = ir
        .insts
        .iter()
        .filter_map(|i| match i.op {
            Op::Invoke { kind, args, .. } => Some((kind, ir.operands_of(args).len())),
            _ => None,
        })
        .collect();
    assert_eq!(
        invokes,
        [
            (InvokeKind::Static, 2),
            (InvokeKind::Static, 2),
            (InvokeKind::Virtual, 1)
        ],
        "{text}"
    );

    // A wide argument must sit in a register pair.
    let mut c = Case::new();
    let take = c.callee("take", "V", &["J", "I"]);
    let mut a = Asm::new();
    a.i21s(O::ConstWide16, 0, 7)
        .i11n(O::Const4, 2, 1)
        .i35c(O::InvokeStatic, &[0, 2, 1], take)
        .i10x(O::ReturnVoid);
    let m = c.static_method("g", "V", &[], code(3, 0, &a));
    assert!(matches!(
        lift_err(c, m),
        Error::Malformed {
            at: CodeUnit(3),
            ..
        }
    ));

    // And the registers must fill the prototype exactly.
    let mut c = Case::new();
    let take = c.callee("take", "V", &["I"]);
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 1)
        .i35c(O::InvokeStatic, &[0, 0], take)
        .i10x(O::ReturnVoid);
    let m = c.static_method("h", "V", &[], code(1, 0, &a));
    assert!(matches!(
        lift_err(c, m),
        Error::Malformed {
            at: CodeUnit(1),
            ..
        }
    ));
}

#[test]
fn polymorphic_and_custom_invokes_name_their_prototype_and_call_site() {
    let mut c = Case::new();
    let invoke = c.d.method(
        "Ljava/lang/invoke/MethodHandle;",
        "invoke",
        "Ljava/lang/Object;",
        &["[Ljava/lang/Object;"],
    );
    let call_proto = c.d.proto("I", &["I"]);
    let boot = c.d.method("LT;", "boot", "Ljava/lang/Object;", &[]);
    let handle = c.d.method_handle(4, boot as u16);
    let name = c.d.string("apply");
    let site = c.d.call_site(vec![
        Value::MethodHandle(handle),
        Value::String(name),
        Value::MethodType(call_proto),
    ]);
    c.d.type_("Ljava/lang/invoke/MethodHandle;");
    c.d.type_("Ljava/lang/invoke/MethodType;");
    let mut a = Asm::new();
    a.i45cc(O::InvokePolymorphic, &[2, 3], invoke, call_proto)
        .i11x(O::MoveResult, 0)
        .i35c(O::InvokeCustom, &[0], site)
        .i11x(O::MoveResult, 0)
        .i21c(O::ConstMethodHandle, 1, handle)
        .i21c(O::ConstMethodType, 1, call_proto)
        .i11x(O::Return, 0);
    let m = c.static_method(
        "f",
        "I",
        &["Ljava/lang/invoke/MethodHandle;", "I"],
        code(4, 2, &a),
    );
    let (ir, text) = lift_ok(c, m);
    let targets: Vec<_> = ir
        .insts
        .iter()
        .filter_map(|i| match i.op {
            Op::Invoke { kind, target, .. } => Some((kind, target)),
            _ => None,
        })
        .collect();
    assert!(
        matches!(
            targets[..],
            [
                (InvokeKind::Polymorphic, InvokeTarget::Polymorphic { .. }),
                (InvokeKind::Custom, InvokeTarget::CallSite(_))
            ]
        ),
        "{text}"
    );
    let consts: Vec<_> = ir
        .insts
        .iter()
        .filter_map(|i| match i.op {
            Op::Const { dst, value } => Some((value, hint(&ir, dst))),
            _ => None,
        })
        .collect();
    assert!(
        matches!(
            consts[..],
            [
                (ConstValue::MethodHandle(_), TypeHint::Exact(_)),
                (ConstValue::MethodType(_), TypeHint::Exact(_))
            ]
        ),
        "{text}"
    );
}

#[test]
fn array_payloads_are_copied_and_checked_against_the_array_type() {
    let mut c = Case::new();
    let ints = c.d.type_("[I");
    let mut a = Asm::new();
    a.i11n(O::Const4, 1, 2)
        .i22c(O::NewArray, 0, 1, ints)
        .i31t(O::FillArrayData, 0, "data")
        .i11x(O::ReturnObject, 0)
        .align()
        .label("data")
        .array_payload(4, 2, &[1, 0, 0, 0, 0xff, 0xff, 0xff, 0x7f]);
    let m = c.static_method("f", "[I", &[], code(2, 0, &a));
    let (ir, text) = lift_ok(c, m);
    assert_eq!(ir.array_data.len(), 1, "{text}");
    assert_eq!(ir.array_data[0].element_width, 4);
    assert_eq!(ir.array_data[0].value(1), Some(0x7fff_ffff));

    let mut c = Case::new();
    let bytes = c.d.type_("[B");
    let mut a = Asm::new();
    a.i11n(O::Const4, 1, 2)
        .i22c(O::NewArray, 0, 1, bytes)
        .i31t(O::FillArrayData, 0, "data")
        .i11x(O::ReturnObject, 0)
        .align()
        .label("data")
        .array_payload(4, 1, &[1, 0, 0, 0]);
    let m = c.static_method("g", "[B", &[], code(2, 0, &a));
    assert!(matches!(
        lift_err(c, m),
        Error::Malformed {
            at: CodeUnit(3),
            ..
        }
    ));
}

#[test]
fn debug_info_gives_the_line_table_and_the_locals() {
    let mut c = Case::new();
    let name = c.d.string("x");
    let local = c.d.string("y");
    let int = c.d.type_("I");
    // line_start 10, one parameter named "x"; at address 0 a position (line 10), at
    // address 1 a local y in v0 and a position (line 11).
    let mut debug = vec![10, 1, (name + 1) as u8];
    debug.extend([0x0e]); // special: address +0, line +0
    debug.extend([0x01, 1]); // advance pc 1
    debug.extend([0x03, 0, (local + 1) as u8, (int + 1) as u8]); // start local v0 y:I
    debug.extend([0x0f]); // special: address +0, line +1
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 3)
        .i23x(O::AddInt, 0, 0, 1)
        .i11x(O::Return, 0);
    let mut item = code(2, 1, &a);
    item.debug = Some(debug);
    let m = c.static_method("f", "I", &["I"], item);
    let (ir, text) = lift_ok(c, m);
    let lines: Vec<_> = ir.meta.lines.iter().map(|l| (l.at.0, l.line)).collect();
    assert_eq!(lines, [(0, 10), (1, 11)], "{text}");
    let locals: Vec<_> = ir
        .meta
        .locals
        .iter()
        .map(|l| {
            (
                l.reg,
                l.start.0,
                l.end.0,
                matches!(l.name, VarName::Named(_)),
            )
        })
        .collect();
    // Ranges still open at the end close in register order.
    assert_eq!(locals, [(0, 1, 4, true), (1, 0, 4, true)], "{text}");
}

#[test]
fn debug_info_that_does_not_decode_leaves_the_tables_empty() {
    let mut c = Case::new();
    // Two parameter names for a method with one parameter: ART refuses the locals.
    let mut a = Asm::new();
    a.i11x(O::Return, 0);
    let mut item = code(1, 1, &a);
    item.debug = Some(vec![1, 2, 0, 0, 0x0a]);
    let m = c.static_method("f", "I", &["I"], item);
    let (ir, _) = lift_ok(c, m);
    assert!(ir.meta.locals.is_empty());
    assert_eq!(ir.meta.lines.len(), 1, "the line table decodes on its own");
}

// ---- errors ----

#[test]
fn malformed_control_flow_is_an_error_at_its_offset() {
    let check = |a: &Asm, registers: u16, expect: &dyn Fn(&Error) -> bool| {
        let mut c = Case::new();
        let m = c.static_method("f", "V", &[], code(registers, 0, a));
        let e = lift_err(c, m);
        assert!(expect(&e), "unexpected {e:?}");
    };
    // A branch past the end.
    let mut a = Asm::new();
    a.raw(&[0x0428, 0x000e]); // goto +4, return-void
    check(&a, 1, &|e| {
        matches!(
            e,
            Error::TargetOutOfCode {
                at: CodeUnit(0),
                target: Some(CodeUnit(4))
            }
        )
    });
    // A branch into the middle of an instruction: if-eqz -1 into the const/16.
    let mut a = Asm::new();
    a.i21s(O::Const16, 0, 0x28)
        .raw(&[0x0038, 0xffff])
        .i10x(O::ReturnVoid);
    check(&a, 1, &|e| {
        *e == Error::TargetInsideInstruction {
            at: CodeUnit(2),
            target: CodeUnit(1),
        }
    });
    // Execution running off the end.
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 1);
    check(&a, 1, &|e| *e == Error::FallsOffEnd { at: CodeUnit(0) });
    // An undefined opcode.
    let mut a = Asm::new();
    a.raw(&[0x003e]);
    check(&a, 1, &|e| {
        matches!(
            e,
            Error::Malformed {
                at: CodeUnit(0),
                ..
            }
        )
    });
    // A register outside the frame.
    let mut a = Asm::new();
    a.i11n(O::Const4, 5, 1).i10x(O::ReturnVoid);
    check(&a, 2, &|e| {
        *e == Error::RegisterOutOfRange {
            at: CodeUnit(0),
            reg: 5,
            registers: 2,
        }
    });
    // A read of a register nothing wrote.
    let mut a = Asm::new();
    a.i11x(O::Throw, 0);
    check(&a, 1, &|e| {
        *e == Error::UndefinedRegister {
            at: CodeUnit(0),
            reg: 0,
            copy: false,
        } && e.verifier_rejects()
    });
    // A copy of it: ART lets `move` copy a conflict, so the verifier's rule is not claimed.
    let mut a = Asm::new();
    a.i12x(O::Move, 1, 0).i10x(O::ReturnVoid);
    check(&a, 2, &|e| {
        *e == Error::UndefinedRegister {
            at: CodeUnit(0),
            reg: 0,
            copy: true,
        } && !e.verifier_rejects()
    });
    // A payload at an odd position.
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 0)
        .label("switch")
        .i31t(O::PackedSwitch, 0, "payload")
        .i10x(O::ReturnVoid)
        .label("payload")
        .packed_payload("switch", 0, &[]);
    check(&a, 1, &|e| {
        matches!(
            e,
            Error::Payload {
                at: CodeUnit(1),
                ..
            }
        )
    });
    // Execution reaching a payload.
    let mut a = Asm::new();
    a.align().raw(&[0x0100, 0, 0, 0]);
    check(&a, 1, &|e| {
        matches!(
            e,
            Error::Malformed {
                at: CodeUnit(0),
                ..
            }
        )
    });
    // A move-result that follows nothing with a result.
    let mut a = Asm::new();
    a.i11x(O::MoveResult, 0).i10x(O::ReturnVoid);
    check(&a, 1, &|e| {
        matches!(
            e,
            Error::Malformed {
                at: CodeUnit(0),
                ..
            }
        )
    });
    // An empty try range.
    let mut c = Case::new();
    let mut a = Asm::new();
    a.i10x(O::ReturnVoid);
    let mut item = code(1, 0, &a);
    item.tries = vec![(0, 0, 0)];
    item.handlers = vec![Handler {
        catches: vec![],
        catch_all: Some(0),
    }];
    let m = c.static_method("t", "V", &[], item);
    assert!(matches!(lift_err(c, m), Error::BadTry { index: 0, .. }));
}

#[test]
fn a_frame_that_does_not_fit_the_prototype_is_an_error() {
    let mut c = Case::new();
    let mut a = Asm::new();
    a.i10x(O::ReturnVoid);
    let m = c.static_method("f", "V", &["J"], code(2, 1, &a));
    assert_eq!(
        lift_err(c, m),
        Error::BadFrame {
            registers: 2,
            ins: 1,
            param_words: 2
        }
    );
    let mut c = Case::new();
    let m = c.static_method("g", "V", &[], code(0, 0, &Asm::new()));
    assert_eq!(lift_err(c, m), Error::EmptyCode);
}

#[test]
fn a_return_that_does_not_fit_the_method_is_an_error() {
    let mut c = Case::new();
    let mut a = Asm::new();
    a.i10x(O::ReturnVoid);
    let m = c.static_method("f", "I", &[], code(1, 0, &a));
    assert!(matches!(
        lift_err(c, m),
        Error::Malformed {
            at: CodeUnit(0),
            ..
        }
    ));
    let mut c = Case::new();
    let get = c.callee("get", "J", &[]);
    let mut a = Asm::new();
    a.i35c(O::InvokeStatic, &[], get)
        .i11x(O::MoveResult, 0)
        .i10x(O::ReturnVoid);
    let m = c.static_method("g", "V", &[], code(2, 0, &a));
    assert!(matches!(
        lift_err(c, m),
        Error::Malformed {
            at: CodeUnit(3),
            ..
        }
    ));
}

#[test]
fn lift_method_reports_methods_without_code() {
    let mut c = Case::new();
    let abs = c.d.method("LT;", "abs", "V", &[]);
    c.virtuals.push(MethodItem {
        method: abs,
        access: PUBLIC | 0x400,
        code: None,
    });
    let bytes = c.build();
    let dex = Dex::open(&bytes).unwrap();
    let mut program = Program::new();
    program.add_dex("t.dex", dex, Role::Primary).unwrap();
    program.finish().unwrap();
    let id = program
        .dex_map(DexId(0))
        .unwrap()
        .method(MethodIdx(abs))
        .unwrap();
    assert_eq!(
        lift_method(&program, id, &mut Fuel::unlimited()),
        Err(Error::NoCode { method: id })
    );
    let foreign = dexrs_model::MethodId(9_999);
    assert_eq!(
        lift_method(&program, foreign, &mut Fuel::unlimited()),
        Err(Error::NotDefined { method: foreign })
    );
}

#[test]
fn lift_takes_the_method_entry_from_its_definition() {
    // Two methods with code; the definition is read in O(1) through its per-file index,
    // and a definition whose index names another method is not one of this entry.
    let mut c = Case::new();
    let mut a = Asm::new();
    a.i10x(O::ReturnVoid);
    let f = c.static_method("f", "V", &[], code(1, 0, &a));
    let g = c.static_method("g", "V", &[], code(1, 0, &a));
    let bytes = c.build();
    let mut program = Program::new();
    program
        .add_dex("t.dex", Dex::open(&bytes).unwrap(), Role::Primary)
        .unwrap();
    program.finish().unwrap();
    let map = program.dex_map(DexId(0)).unwrap();
    let id = map.method(MethodIdx(f)).unwrap();
    let (class, index) = program.method_def(id).unwrap();
    let def = class.methods[index];
    assert_eq!(def.encoded().method_idx, MethodIdx(f));
    let code = program.dex(class.dex).code(def.code.unwrap()).unwrap();
    assert!(
        crate::lift(
            &program,
            class.dex,
            class,
            &def,
            &code,
            &mut Fuel::unlimited()
        )
        .is_ok()
    );
    let wrong = dexrs_model::MethodDef {
        idx: MethodIdx(g),
        ..def
    };
    assert_eq!(
        crate::lift(
            &program,
            class.dex,
            class,
            &wrong,
            &code,
            &mut Fuel::unlimited()
        ),
        Err(Error::NotDefined { method: id })
    );
}

#[test]
fn errors_name_their_offset_and_kind() {
    let e = Error::WidthMismatch {
        at: CodeUnit(0x12),
        reg: 3,
        wide: true,
    };
    assert_eq!(e.at(), Some(CodeUnit(0x12)));
    assert_eq!(e.kind(), "width-mismatch");
    assert_eq!(
        e.to_string(),
        "0012: wide read of v3, which holds no wide value"
    );
    assert_eq!(Error::EmptyCode.at(), None);
}

// ---- width conflicts ----

/// A static method `(I)V` (or `(I)I`) with five registers, p0 in v4, that reaches
/// `join` with a long in v0:v1 from one branch and an int in each of v0 and v1 from
/// the other, then runs `body`.
fn conflict(ret: &str, body: impl FnOnce(&mut Asm)) -> (Case, u32, Asm) {
    let mut c = Case::new();
    let mut a = Asm::new();
    a.ifz(O::IfEqz, 4, "else")
        .i12x(O::IntToLong, 0, 4)
        .goto("join")
        .label("else")
        .i12x(O::NegInt, 0, 4)
        .i12x(O::NegInt, 1, 4)
        .label("join");
    body(&mut a);
    let m = c.static_method("f", ret, &["I"], code(5, 1, &a));
    (c, m, a)
}

#[test]
fn moves_may_copy_a_width_conflict_as_art_allows() {
    // The review's shapes: the low half against an int, and the high half against one.
    for (src, op) in [
        (0, O::Move),
        (1, O::Move),
        (0, O::MoveObject),
        (1, O::MoveObject),
    ] {
        let (c, m, _) = conflict("V", |a| {
            a.i12x(op, 2, src).i10x(O::ReturnVoid);
        });
        let (ir, text) = lift_ok(c, m);
        assert_eq!(all_phis(&ir), 0, "a conflict leaves nothing\n{text}");
    }
    // Copies of copies, across the 16-bit forms.
    let (c, m, _) = conflict("V", |a| {
        a.i32x(O::Move16, 2, 0)
            .i22x(O::MoveObjectFrom16, 3, 2)
            .i12x(O::Move, 2, 3)
            .i10x(O::ReturnVoid);
    });
    lift_ok(c, m);
    // A copy that is overwritten before anything reads it.
    let (c, m, a) = conflict("I", |a| {
        a.i12x(O::Move, 2, 1)
            .i11n(O::Const4, 2, 3)
            .i11x(O::Return, 2);
    });
    let (ir, text) = lift_ok(c, m);
    let join = block_at(&ir, a.at("join"));
    assert_eq!(i32_of(&ir, returned(&ir, join)), Some(3), "{text}");
}

#[test]
fn any_other_read_of_a_width_conflict_is_an_error() {
    // Read directly by an instruction.
    let (c, m, a) = conflict("V", |a| {
        a.label("use").i23x(O::AddInt, 2, 0, 4).i10x(O::ReturnVoid);
    });
    let at = CodeUnit(a.at("use"));
    assert_eq!(
        lift_err(c, m),
        Error::WidthMismatch {
            at,
            reg: 0,
            wide: false
        }
    );
    // Copied, then returned.
    let (c, m, a) = conflict("I", |a| {
        a.i12x(O::Move, 2, 0)
            .i12x(O::Move, 3, 2)
            .label("use")
            .i11x(O::Return, 3);
    });
    let at = CodeUnit(a.at("use"));
    assert_eq!(
        lift_err(c, m),
        Error::WidthMismatch {
            at,
            reg: 3,
            wide: false
        }
    );
    // move-wide has no exemption: ART's wide copy needs a pair on every path.
    let (c, m, a) = conflict("V", |a| {
        a.label("use").i12x(O::MoveWide, 2, 0).i10x(O::ReturnVoid);
    });
    let at = CodeUnit(a.at("use"));
    assert_eq!(
        lift_err(c, m),
        Error::WidthMismatch {
            at,
            reg: 0,
            wide: true
        }
    );
}

#[test]
fn a_copy_of_the_same_half_on_every_path_is_an_error() {
    // Both branches leave a long in v0:v1, so v0 is a low half and v1 a high half at
    // the join, not a conflict: ART rejects a one-register copy of either.
    for src in [0, 1] {
        let mut c = Case::new();
        let mut a = Asm::new();
        a.ifz(O::IfEqz, 4, "else")
            .i12x(O::IntToLong, 0, 4)
            .goto("join")
            .label("else")
            .i21s(O::ConstWide16, 0, 7)
            .label("join")
            .i12x(O::Move, 2, src)
            .i10x(O::ReturnVoid);
        let m = c.static_method("f", "V", &["I"], code(5, 1, &a));
        assert_eq!(
            lift_err(c, m),
            Error::WidthMismatch {
                at: CodeUnit(a.at("join")),
                reg: src,
                wide: false
            }
        );
    }
    // Without a join.
    let mut c = Case::new();
    let mut a = Asm::new();
    a.i21s(O::ConstWide16, 0, 5)
        .i12x(O::Move, 2, 1)
        .i10x(O::ReturnVoid);
    let m = c.static_method("g", "V", &[], code(3, 0, &a));
    assert_eq!(
        lift_err(c, m),
        Error::WidthMismatch {
            at: CodeUnit(2),
            reg: 1,
            wide: false
        }
    );
}

#[test]
fn what_a_join_holds_flows_through_the_joins_before_it() {
    // j1 joins two branches, j2 joins j1 with a third that writes a long; v0 is copied
    // at j2. When j1 holds a long on both of its paths, v0 is a low half on every path
    // into j2 and the copy is an error; when one path into j1 holds an int, v0 is a
    // conflict at j2 and may be copied.
    for (second, ok) in [(O::ConstWide16, false), (O::Const16, true)] {
        let mut c = Case::new();
        let mut a = Asm::new();
        a.ifz(O::IfEqz, 4, "b")
            .i21s(O::ConstWide16, 0, 1)
            .goto("j1")
            .label("b")
            .i21s(second, 0, 2)
            .label("j1")
            .ifz(O::IfEqz, 5, "j2")
            .i21s(O::ConstWide16, 0, 3)
            .label("j2")
            .i12x(O::Move, 2, 0)
            .i10x(O::ReturnVoid);
        let m = c.static_method("f", "V", &["I", "I"], code(6, 2, &a));
        if ok {
            lift_ok(c, m);
        } else {
            assert_eq!(
                lift_err(c, m),
                Error::WidthMismatch {
                    at: CodeUnit(a.at("j2")),
                    reg: 0,
                    wide: false
                }
            );
        }
    }
}

#[test]
fn a_conflict_at_a_loop_header_is_found_when_the_loop_is_complete() {
    // v0:v1 holds a long on entry and v0 an int on the back edge, so v0 is a conflict at
    // the header, whose phi is incomplete when the header is lifted.
    let header = |use_copy: bool| {
        let mut c = Case::new();
        let mut a = Asm::new();
        a.i21s(O::ConstWide16, 0, 1)
            .label("head")
            .i12x(O::Move, 2, 0)
            .label("test")
            .ifz(O::IfEqz, if use_copy { 2 } else { 3 }, "exit")
            .i11n(O::Const4, 0, 0)
            .goto("head")
            .label("exit")
            .i10x(O::ReturnVoid);
        let m = c.static_method("f", "V", &["I"], code(4, 1, &a));
        (c, m, a)
    };
    let (c, m, _) = header(false);
    let (ir, text) = lift_ok(c, m);
    assert_eq!(all_phis(&ir), 0, "{text}");
    // The copy tested by the if: an error at the if, naming the register of the conflict.
    let (c, m, a) = header(true);
    assert_eq!(
        lift_err(c, m),
        Error::WidthMismatch {
            at: CodeUnit(a.at("test")),
            reg: 0,
            wide: false
        }
    );
}

#[test]
fn a_conflict_at_a_handler_entry_may_be_copied_too() {
    // The first invoke throws with a long in v0:v1, the second with an int in v0.
    let handler = |use_it: bool| {
        let mut c = Case::new();
        let may = may_throw(&mut c);
        let mut a = Asm::new();
        a.i21s(O::ConstWide16, 0, 1)
            .label("try")
            .i35c(O::InvokeStatic, &[], may)
            .i11n(O::Const4, 0, 0)
            .i35c(O::InvokeStatic, &[], may)
            .label("end")
            .i10x(O::ReturnVoid)
            .label("handler");
        if use_it {
            a.i22b(O::AddIntLit8, 2, 0, 1);
        } else {
            a.i12x(O::Move, 2, 0);
        }
        a.i10x(O::ReturnVoid);
        let (start, end, h) = (a.at("try"), a.at("end"), a.at("handler"));
        let mut item = code(4, 1, &a);
        item.tries = vec![(start, (end - start) as u16, 0)];
        item.handlers = vec![Handler {
            catches: Vec::new(),
            catch_all: Some(h),
        }];
        let m = c.static_method("f", "V", &["I"], item);
        (c, m, h)
    };
    let (c, m, _) = handler(false);
    lift_ok(c, m);
    let (c, m, h) = handler(true);
    assert_eq!(
        lift_err(c, m),
        Error::WidthMismatch {
            at: CodeUnit(h),
            reg: 0,
            wide: false
        }
    );
}

// ---- hostile-input limits ----

/// Lifts method `m` of `c` with `budget` steps of SSA construction and checks it with
/// `verify` only: for inputs too large to print.
fn lift_quiet(c: Case, m: u32, budget: u64) -> Result<MethodIr, Error> {
    let bytes = c.build();
    let dex = Dex::open(&bytes).expect("the builder writes a readable file");
    let mut program = Program::new();
    program.add_dex("t.dex", dex, Role::Primary).unwrap();
    program.finish().unwrap();
    let id = program
        .dex_map(DexId(0))
        .unwrap()
        .method(MethodIdx(m))
        .unwrap();
    let (class, index) = program.method_def(id).unwrap();
    let def = &class.methods[index];
    let code = program.dex(class.dex).code(def.code.unwrap()).unwrap();
    let mut fuel = Fuel::unlimited();
    let ir = crate::lift_with(&program, class.dex, class, def, &code, &mut fuel, budget)?;
    dexrs_ir::verify(&ir).unwrap();
    Ok(ir)
}

#[test]
fn ssa_construction_stops_at_its_step_budget() {
    let diamond = || {
        let mut c = Case::new();
        let mut a = Asm::new();
        a.ifz(O::IfEqz, 1, "else")
            .i11n(O::Const4, 0, 1)
            .goto("join")
            .label("else")
            .i11n(O::Const4, 0, 2)
            .label("join")
            .i11x(O::Return, 0);
        let m = c.static_method("f", "I", &["I"], code(2, 1, &a));
        (c, m)
    };
    let need = (0..100)
        .find(|&budget| {
            let (c, m) = diamond();
            lift_quiet(c, m, budget).is_ok()
        })
        .expect("a diamond takes a few steps");
    assert!(need >= 4, "two reads and a phi with two operands: {need}");
    let (c, m) = diamond();
    assert_eq!(
        lift_quiet(c, m, need - 1).unwrap_err(),
        Error::Malformed {
            at: CodeUnit(5),
            what: "the method is too large to lift"
        }
    );
}

#[test]
fn a_switch_whose_cases_share_a_join_lifts_in_linear_steps() {
    // The review's shape: the loop header `h` is sealed last, so each of the K case edges
    // into `m` reads h's incomplete phis. When they turn out trivial, m's phi for v1 is
    // examined once, not once per case, which would take K^2 / 2 steps. The lift takes
    // about 7 steps per case; the budget allows 16.
    const K: u16 = 32_768;
    let mut c = Case::new();
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 0)
        .i21s(O::Const16, 1, 1)
        .label("h")
        .ifz(O::IfNez, 0, "l")
        .label("s")
        .i31t(O::PackedSwitch, 0, "p")
        .i21s(O::Const16, 1, 2)
        .label("m")
        .i23x(O::AddInt, 0, 0, 1)
        .i11x(O::Return, 0)
        .label("l")
        .goto32("h")
        .align()
        .label("p")
        .raw(&[0x0100, K, 0, 0]);
    let rel = a.at("m") - a.at("s");
    for _ in 0..K {
        a.raw(&[rel as u16, 0]);
    }
    let m = c.static_method("f", "I", &[], code(2, 0, &a));
    let ir = lift_quiet(c, m, 16 * u64::from(K)).unwrap();
    let ps = phis(&ir, block_at(&ir, a.at("m")));
    assert_eq!(ps.len(), 1, "v0's phi is trivial");
    assert_eq!(ps[0].1.len(), usize::from(K) + 1);
}

#[test]
fn payloads_may_be_shared_but_never_overlap() {
    // The review's case: the payload at 6 starts inside the data of the one at 2, and its
    // count and data are the reachable move/from16 and nop. ART requires every payload at
    // an instruction boundary of its linear sweep.
    let mut c = Case::new();
    let mut a = Asm::new();
    a.goto("code")
        .i10x(O::Nop)
        .label("p2")
        .raw(&[0x0300, 1, 4, 0])
        .label("p6")
        .raw(&[0x0300, 0x0001])
        .label("code")
        .i22x(O::MoveFrom16, 0, 0)
        .i10x(O::Nop)
        .i31t(O::FillArrayData, 1, "p2")
        .label("second")
        .i31t(O::FillArrayData, 1, "p6")
        .i10x(O::ReturnVoid);
    let m = c.static_method("f", "V", &["[B", "[B"], code(2, 2, &a));
    assert_eq!(
        lift_err(c, m),
        Error::Malformed {
            at: CodeUnit(a.at("second")),
            what: "the payload starts inside another payload"
        }
    );

    // `b` at 8 holds `a`'s header in the last unit pair of its data: whichever is marked
    // second overlaps the first.
    for (first, second, what) in [
        ("a", "b", "the payload overlaps another payload"),
        ("b", "a", "the payload starts inside another payload"),
        ("b", "b", ""),
    ] {
        let mut c = Case::new();
        let mut a = Asm::new();
        a.i31t(O::FillArrayData, 1, first)
            .i31t(O::FillArrayData, 1, second)
            .i10x(O::ReturnVoid)
            .i10x(O::Nop)
            .label("b")
            .raw(&[0x0300, 1, 8, 0, 0, 0])
            .label("a")
            .raw(&[0x0300, 1])
            .raw(&[2, 0, 0]);
        assert_eq!((a.at("b"), a.at("a")), (8, 14));
        let m = c.static_method("f", "V", &["[B", "[B"], code(2, 2, &a));
        if what.is_empty() {
            let (ir, _) = lift_ok(c, m);
            assert_eq!(ir.array_data.len(), 2, "a shared payload is copied per use");
        } else {
            assert_eq!(
                lift_err(c, m),
                Error::Malformed {
                    at: CodeUnit(3),
                    what
                }
            );
        }
    }
}

#[test]
fn switches_may_share_a_payload_within_four_cases_per_code_unit() {
    // `const/4 v0, 0`, `n` packed-switches on one payload of `k` cases that each go to
    // the next instruction (+3 from every switch), `nops` nops, `return-void`, payload:
    // 1 + 3n + nops + 1 code units, aligned, then 4 + 2k.
    fn case(n: usize, k: u16, nops: usize) -> Result<MethodIr, Error> {
        let mut c = Case::new();
        let mut a = Asm::new();
        a.i11n(O::Const4, 0, 0);
        for _ in 0..n {
            a.i31t(O::PackedSwitch, 0, "p");
        }
        for _ in 0..nops {
            a.i10x(O::Nop);
        }
        a.i10x(O::ReturnVoid)
            .align()
            .label("p")
            .raw(&[0x0100, k, 0, 0]);
        for _ in 0..k {
            a.raw(&[3, 0]);
        }
        let m = c.static_method("f", "V", &[], code(1, 0, &a));
        lift_quiet(c, m, crate::lower::SSA_BUDGET)
    }
    // The review's shapes: 45 cases in 40 code units and 72 in 48.
    assert!(case(5, 9, 0).is_ok());
    assert!(case(8, 9, 0).is_ok());
    // Ten switches on 100 cases: 1,000 cases fit 250 code units, not 248.
    let ir = case(10, 100, 14).unwrap();
    assert_eq!(ir.switch_tables.len(), 10);
    assert_eq!(
        case(10, 100, 12).unwrap_err(),
        Error::Malformed {
            at: CodeUnit(1 + 3 * 9),
            what: "the switches that share payloads have more cases than the method can hold"
        }
    );
}

#[test]
fn shared_array_payloads_are_copied_within_four_bytes_per_code_unit() {
    // Three fill-array-data of one 200-byte payload into p0, `nops` nops, return-void,
    // payload: 9 + nops + 1 code units, aligned, then 104.
    fn case(nops: usize) -> Result<MethodIr, Error> {
        let mut c = Case::new();
        let mut a = Asm::new();
        for _ in 0..3 {
            a.i31t(O::FillArrayData, 0, "d");
        }
        for _ in 0..nops {
            a.i10x(O::Nop);
        }
        a.i10x(O::ReturnVoid)
            .align()
            .label("d")
            .array_payload(1, 200, &[7; 200]);
        let m = c.static_method("f", "V", &["[B"], code(1, 1, &a));
        lift_quiet(c, m, crate::lower::SSA_BUDGET)
    }
    // 600 bytes fit 150 code units, not 148.
    assert_eq!(case(36).unwrap().array_data.len(), 3);
    assert_eq!(
        case(34).unwrap_err(),
        Error::Malformed {
            at: CodeUnit(6),
            what: "the fill-array-data payloads are shared beyond the size of the code"
        }
    );
}

#[test]
fn try_ranges_list_at_most_two_to_the_twenty_handler_entries() {
    // `ranges` one-unit try ranges over nops, each pointing at one handler of 65,536
    // catches (the most a handler may list): 16 of them list exactly 2^20.
    fn case(ranges: u32) -> Result<MethodIr, Error> {
        let mut c = Case::new();
        let throwable = c.d.type_("Ljava/lang/Throwable;");
        let mut a = Asm::new();
        for _ in 0..ranges {
            a.i10x(O::Nop);
        }
        a.label("h").i10x(O::ReturnVoid);
        let h = a.at("h");
        let mut item = code(1, 0, &a);
        item.handlers = vec![Handler {
            catches: vec![(throwable, h); 65_536],
            catch_all: None,
        }];
        item.tries = (0..ranges).map(|i| (i, 1, 0)).collect();
        let m = c.static_method("f", "V", &[], item);
        lift_quiet(c, m, crate::lower::SSA_BUDGET)
    }
    let ir = case(16).unwrap();
    let entries: usize = ir.meta.tries.iter().map(|t| t.handlers.len()).sum();
    assert_eq!(entries, 1 << 20);
    assert_eq!(
        case(17).unwrap_err(),
        Error::Malformed {
            at: CodeUnit(16),
            what: "the try ranges list more catch handlers than a method can hold"
        }
    );
}

#[test]
fn a_method_has_at_most_two_to_the_twenty_two_catch_edges() {
    // 1,025 invokes in one try range whose handler catches 4,096 distinct classes: the
    // 1,025th takes the method past 2^22 catch edges. (`cfg` tests the edge itself.)
    let mut c = Case::new();
    let may = may_throw(&mut c);
    let types: Vec<u32> = (0..4096).map(|i| c.d.type_(&format!("LE{i};"))).collect();
    let mut a = Asm::new();
    for _ in 0..1025 {
        a.i35c(O::InvokeStatic, &[], may);
    }
    a.label("h").i10x(O::ReturnVoid);
    let h = a.at("h");
    let mut item = code(1, 0, &a);
    item.handlers = vec![Handler {
        catches: types.iter().map(|&t| (t, h)).collect(),
        catch_all: None,
    }];
    item.tries = vec![(0, h as u16, 0)];
    let m = c.static_method("f", "V", &[], item);
    assert_eq!(
        lift_quiet(c, m, crate::lower::SSA_BUDGET).unwrap_err(),
        Error::Malformed {
            at: CodeUnit(3 * 1024),
            what: "the method has more catch edges than can be lifted"
        }
    );
}

#[test]
fn constant_classes_are_exact_when_the_program_interns_them() {
    // `Case` interns String and Class: the constants are hinted with them.
    let mut c = Case::new();
    let s = c.d.string("hello");
    let t = c.class;
    let mut a = Asm::new();
    a.i21c(O::ConstString, 0, s)
        .i21c(O::ConstClass, 1, t)
        .i10x(O::ReturnVoid);
    let m = c.static_method("f", "V", &[], code(2, 0, &a));
    let (_, text) = lift_ok(c, m);
    assert!(
        text.contains("const string \"hello\"") && text.contains("; Ljava/lang/String;"),
        "{text}"
    );
    assert!(text.contains("; Ljava/lang/Class;"), "{text}");

    // A file that names neither: `ref`, since the hint needs an interned type.
    let mut d = Builder::new();
    let class = d.type_("LU;");
    let object = d.type_("Ljava/lang/Object;");
    let s = d.string("hello");
    let mut a = Asm::new();
    a.i21c(O::ConstString, 0, s)
        .i21c(O::ConstClass, 1, class)
        .i10x(O::ReturnVoid);
    let m = d.method("LU;", "f", "V", &[]);
    d.classes.push(ClassItem {
        class,
        access: PUBLIC,
        superclass: Some(object),
        direct: vec![MethodItem {
            method: m,
            access: PUBLIC | STATIC,
            code: Some(code(2, 0, &a)),
        }],
        virtuals: Vec::new(),
    });
    let bytes = d.build();
    let mut program = Program::new();
    program
        .add_dex("u.dex", Dex::open(&bytes).unwrap(), Role::Primary)
        .unwrap();
    program.finish().unwrap();
    assert!(
        program
            .symbols()
            .lookup_type("Ljava/lang/String;")
            .is_none()
    );
    let id = program
        .dex_map(DexId(0))
        .unwrap()
        .method(MethodIdx(m))
        .unwrap();
    let ir = lift_method(&program, id, &mut Fuel::unlimited()).unwrap();
    let hints: Vec<TypeHint> = ir
        .insts
        .iter()
        .filter_map(|i| i.op.dst())
        .map(|v| hint(&ir, v))
        .collect();
    assert_eq!(hints, [TypeHint::Ref, TypeHint::Ref]);
}

// ---- random programs ----

/// One instruction of a random method, with its branch target as an instruction index.
#[derive(Clone, Copy, Debug)]
enum Gen {
    Const4(u16, i8),
    Const16(u16, i16),
    ConstWide(u16, i16),
    Move(u16, u16),
    MoveWide(u16, u16),
    AddInt(u16, u16, u16),
    AddLong(u16, u16, u16),
    IntToLong(u16, u16),
    LongToInt(u16, u16),
    DivInt(u16, u16, u16),
    Ifz(u16, usize),
    IfLt(u16, u16, usize),
    Goto(usize),
    Invoke(u16, Option<u16>),
    MoveException(u16),
    Return(u16),
}

impl Gen {
    fn units(self) -> u32 {
        match self {
            Self::Const4(..)
            | Self::Move(..)
            | Self::MoveWide(..)
            | Self::IntToLong(..)
            | Self::LongToInt(..)
            | Self::MoveException(_)
            | Self::Return(_) => 1,
            Self::Invoke(_, Some(_)) => 4,
            Self::Invoke(_, None) => 3,
            _ => 2,
        }
    }
}

/// A random body for `static int f(int)` with six registers (the parameter in v5):
/// narrow and wide arithmetic over random registers, branches to random instructions,
/// an invoke whose result is moved or not, and an optional try range with a catch-all
/// or typed handler at a random instruction. Most such bodies are malformed somewhere,
/// which is the point.
fn random_code(rng: &mut dexrs_testkit::XorShift64, callee: u32, exception: u32) -> CodeItem {
    let n = 2 + rng.below(30);
    let reg = |rng: &mut dexrs_testkit::XorShift64| rng.below(6) as u16;
    let pair = |rng: &mut dexrs_testkit::XorShift64| rng.below(5) as u16;
    let mut gens = Vec::with_capacity(n + 6);
    // A prelude that writes v0..v4, narrow or as pairs, so that most bodies get as far
    // as building SSA.
    let mut r = 0;
    while r < 5 {
        if r < 4 && rng.below(3) == 0 {
            gens.push(Gen::ConstWide(r, rng.next_u32() as i16));
            r += 2;
        } else {
            gens.push(Gen::Const4(r, (rng.below(16) as i8) - 8));
            r += 1;
        }
    }
    let n = n + gens.len();
    while gens.len() < n {
        let g = match rng.below(17) {
            0 | 1 => Gen::Const4(reg(rng), (rng.below(16) as i8) - 8),
            2 => Gen::Const16(reg(rng), rng.next_u32() as i16),
            3 => Gen::ConstWide(pair(rng), rng.next_u32() as i16),
            4 => Gen::Move(reg(rng), reg(rng)),
            5 => Gen::MoveWide(pair(rng), pair(rng)),
            6 => Gen::AddInt(reg(rng), reg(rng), reg(rng)),
            7 => Gen::AddLong(pair(rng), pair(rng), pair(rng)),
            8 => Gen::IntToLong(pair(rng), reg(rng)),
            9 => Gen::LongToInt(reg(rng), pair(rng)),
            10 => Gen::DivInt(reg(rng), reg(rng), reg(rng)),
            11 => Gen::Ifz(reg(rng), rng.below(n + 1)),
            12 => Gen::IfLt(reg(rng), reg(rng), rng.below(n + 1)),
            13 => Gen::Goto(rng.below(n + 1)),
            14 => Gen::Invoke(reg(rng), (rng.below(2) == 0).then(|| reg(rng))),
            15 => Gen::MoveException(reg(rng)),
            _ => Gen::Return(reg(rng)),
        };
        gens.push(g);
    }
    gens.push(Gen::Return(5));
    let mut pos = Vec::with_capacity(gens.len() + 1);
    let mut at = 0u32;
    for g in &gens {
        pos.push(at);
        at += g.units();
    }
    pos.push(at);
    let mut a = Asm::new();
    for (i, g) in gens.iter().enumerate() {
        let rel = |t: usize| (i64::from(pos[t]) - i64::from(pos[i])) as i16 as u16;
        match *g {
            Gen::Const4(r, lit) => {
                a.i11n(O::Const4, r, lit);
            }
            Gen::Const16(r, lit) => {
                a.i21s(O::Const16, r, lit);
            }
            Gen::ConstWide(r, lit) => {
                a.i21s(O::ConstWide16, r, lit);
            }
            Gen::Move(d, s) => {
                a.i12x(O::Move, d, s);
            }
            Gen::MoveWide(d, s) => {
                a.i12x(O::MoveWide, d, s);
            }
            Gen::AddInt(d, x, y) => {
                a.i23x(O::AddInt, d, x, y);
            }
            Gen::AddLong(d, x, y) => {
                a.i23x(O::AddLong, d, x, y);
            }
            Gen::IntToLong(d, s) => {
                a.i12x(O::IntToLong, d, s);
            }
            Gen::LongToInt(d, s) => {
                a.i12x(O::LongToInt, d, s);
            }
            Gen::DivInt(d, x, y) => {
                a.i23x(O::DivInt, d, x, y);
            }
            Gen::Ifz(r, t) => {
                a.raw(&[u16::from(O::IfEqz.byte()) | r << 8, rel(t)]);
            }
            Gen::IfLt(x, y, t) => {
                a.raw(&[u16::from(O::IfLt.byte()) | x << 8 | y << 12, rel(t)]);
            }
            Gen::Goto(t) => {
                a.raw(&[u16::from(O::Goto16.byte()), rel(t)]);
            }
            Gen::Invoke(arg, result) => {
                a.i35c(O::InvokeStatic, &[arg], callee);
                if let Some(r) = result {
                    a.i11x(O::MoveResult, r);
                }
            }
            Gen::MoveException(r) => {
                a.i11x(O::MoveException, r);
            }
            Gen::Return(r) => {
                a.i11x(O::Return, r);
            }
        }
    }
    let mut item = code(6, 1, &a);
    if rng.below(2) == 0 {
        let i = rng.below(gens.len());
        let j = i + 1 + rng.below(gens.len() - i);
        let k = rng.below(gens.len());
        item.tries = vec![(pos[i], (pos[j] - pos[i]) as u16, 0)];
        item.handlers = vec![if rng.below(2) == 0 {
            Handler {
                catches: vec![],
                catch_all: Some(pos[k]),
            }
        } else {
            Handler {
                catches: vec![(exception, pos[k])],
                catch_all: None,
            }
        }];
    }
    item
}

#[test]
fn random_programs_lift_and_verify_or_fail_cleanly() {
    let mut c = Case::new();
    let callee = c.callee("id", "I", &["I"]);
    let exception = c.d.type_("Ljava/lang/Exception;");
    let mut a = Asm::new();
    a.i11x(O::Return, 5);
    let m = c.static_method("f", "I", &["I"], code(6, 1, &a));
    let bytes = c.build();
    let dex = Dex::open(&bytes).unwrap();
    let mut program = Program::new();
    program.add_dex("t.dex", dex, Role::Primary).unwrap();
    program.finish().unwrap();
    let id = program
        .dex_map(DexId(0))
        .unwrap()
        .method(MethodIdx(m))
        .unwrap();
    let (class, index) = program.method_def(id).unwrap();
    let def = &class.methods[index];
    let mut rng = dexrs_testkit::XorShift64::new(0x5eed);
    let mut lifted = 0usize;
    let mut errors = std::collections::BTreeMap::new();
    for seed in 0..20_000u32 {
        let item = random_code(&mut rng, callee, exception);
        let raw = Builder::code_item_bytes(&item);
        let parsed = dexrs_format::Code::parse(&raw, dexrs_format::Offset(0)).unwrap();
        let first = crate::lift(
            &program,
            class.dex,
            class,
            def,
            &parsed,
            &mut Fuel::unlimited(),
        );
        let again = crate::lift(
            &program,
            class.dex,
            class,
            def,
            &parsed,
            &mut Fuel::unlimited(),
        );
        assert_eq!(first, again, "seed {seed}: lifting is deterministic");
        match first {
            Ok(ir) => {
                let text = dexrs_ir::print(&ir, program.symbols());
                if let Err(e) = dexrs_ir::verify_with(&ir, program.symbols()) {
                    panic!("seed {seed}: {e}\n{text}\n{:04x?}", item.insns);
                }
                lifted += 1;
            }
            Err(e) => {
                assert!(!e.is_bug(), "seed {seed}: {e}\n{:04x?}", item.insns);
                *errors.entry(e.kind()).or_insert(0usize) += 1;
            }
        }
    }
    // The generator must exercise both outcomes.
    assert!(
        lifted > 2_000,
        "only {lifted} random bodies lifted: {errors:?}"
    );
    assert!(
        errors.contains_key("width-mismatch") && errors.contains_key("malformed"),
        "{errors:?}"
    );
}

#[test]
fn a_long_chain_of_joins_needs_no_stack() {
    // 30,000 blocks, each entered twice by the `if-eqz` before it; the parameter is read
    // only at the end, so the read walks the whole chain with one phi frame per block.
    const N: usize = 30_000;
    let mut c = Case::new();
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 0);
    for _ in 0..N {
        a.raw(&[u16::from(O::IfEqz.byte()), 2]);
    }
    a.i11x(O::Return, 1);
    let m = c.static_method("chain", "I", &["I"], code(2, 1, &a));
    let lifted = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || {
            let (ir, _) = lift_ok(c, m);
            // The const shares block 0 with the first if-eqz; the return is block N.
            (
                ir.blocks.len(),
                all_phis(&ir),
                returned(&ir, BlockId(N as u32)) == ir.params[0],
            )
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(lifted, (N + 1, 0, true));
}

// ---- local bindings (docs/IR.md §6) ----

/// A `debug_info_item` without its end: line 1, the given parameter names (string
/// indices, `None` for an unnamed parameter), then local events in address order.
struct Dbg {
    bytes: Vec<u8>,
    pc: u32,
}

impl Dbg {
    fn new(params: &[Option<u32>]) -> Self {
        let mut bytes = Vec::new();
        encode_uleb128(1, &mut bytes);
        encode_uleb128(params.len() as u32, &mut bytes);
        for p in params {
            encode_uleb128(p.map_or(0, |s| s + 1), &mut bytes);
        }
        Self { bytes, pc: 0 }
    }

    fn advance(&mut self, at: u32) {
        assert!(at >= self.pc, "events go in address order");
        if at > self.pc {
            self.bytes.push(0x01);
            encode_uleb128(at - self.pc, &mut self.bytes);
            self.pc = at;
        }
    }

    /// `DBG_START_LOCAL` of `reg` named `name` with type `ty` (`None`: no type) at `at`.
    fn start(&mut self, at: u32, reg: u16, name: u32, ty: Option<u32>) -> &mut Self {
        self.advance(at);
        self.bytes.push(0x03);
        encode_uleb128(u32::from(reg), &mut self.bytes);
        encode_uleb128(name + 1, &mut self.bytes);
        encode_uleb128(ty.map_or(0, |t| t + 1), &mut self.bytes);
        self
    }

    /// `DBG_END_LOCAL` of `reg` at `at`.
    fn end(&mut self, at: u32, reg: u16) -> &mut Self {
        self.advance(at);
        self.bytes.push(0x05);
        encode_uleb128(u32::from(reg), &mut self.bytes);
        self
    }

    /// `DBG_ADVANCE_PC` by `delta`, which wraps the address as ART's `uint32_t` address
    /// does.
    fn advance_by(&mut self, delta: u32) -> &mut Self {
        self.bytes.push(0x01);
        encode_uleb128(delta, &mut self.bytes);
        self.pc = self.pc.wrapping_add(delta);
        self
    }

    fn finish(&self) -> Vec<u8> {
        self.bytes.clone()
    }
}

/// Lifts method `m` of `c` with `fuel` and checks a lifted method with both verifiers,
/// printing nothing: for inputs too large to print.
fn lift_fueled(c: Case, m: u32, fuel: &mut Fuel) -> Result<MethodIr, Error> {
    let bytes = c.build();
    let dex = Dex::open(&bytes).expect("the builder writes a readable file");
    let mut program = Program::new();
    program.add_dex("t.dex", dex, Role::Primary).unwrap();
    program.finish().unwrap();
    let id = program
        .dex_map(DexId(0))
        .unwrap()
        .method(MethodIdx(m))
        .unwrap();
    let ir = lift_method(&program, id, fuel)?;
    dexrs_ir::verify_with(&ir, program.symbols()).unwrap();
    Ok(ir)
}

/// [`lift_fueled`] with an unlimited budget: the IR and the fuel the lift took.
fn lift_counted(c: Case, m: u32) -> (MethodIr, u64) {
    let mut fuel = Fuel::unlimited();
    let ir = lift_fueled(c, m, &mut fuel).unwrap_or_else(|e| panic!("lift failed: {e}"));
    (ir, u64::MAX - fuel.remaining())
}

/// The bindings of `ir` as `(register, start of the range, value, at)`, in the IR's
/// order.
fn binds(ir: &MethodIr) -> Vec<(u16, u32, ValueId, u32)> {
    ir.local_bindings
        .iter()
        .map(|b| {
            let l = ir.local(b.local).unwrap();
            (l.reg, l.start.0, b.value, b.at.0)
        })
        .collect()
}

/// The bindings of the range of `reg` that starts at `start`, as `(value, at)`.
fn binds_of(ir: &MethodIr, reg: u16, start: u32) -> Vec<(ValueId, u32)> {
    binds(ir)
        .into_iter()
        .filter(|&(r, s, _, _)| r == reg && s == start)
        .map(|(_, _, v, at)| (v, at))
        .collect()
}

/// The value the last instruction at code unit `at` that defines one defines (the
/// operation, not the literal of a `/lit` form).
fn defined_at(ir: &MethodIr, at: u32) -> ValueId {
    ir.insts
        .iter()
        .rev()
        .filter(|i| i.at.0 == at && !i.op.is_phi())
        .find_map(|i| i.op.dst())
        .unwrap_or_else(|| panic!("nothing is defined at {at:04x}"))
}

/// The phi of block `b` (the only one, or the first).
fn phi_in(ir: &MethodIr, b: BlockId) -> ValueId {
    phis(ir, b).first().map(|p| p.0).expect("a phi")
}

#[test]
fn a_local_binds_its_start_value_and_the_writes_inside_its_range() {
    let mut c = Case::new();
    let x = c.d.string("x");
    let s = c.d.string("s");
    let int = c.d.type_("I");
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 1) // 0
        .i22b(O::AddIntLit8, 0, 0, 2) // 1..3
        .i21c(O::ConstString, 0, s) // 3..5: a String in the int's register
        .i11n(O::Const4, 0, 3) // 5..6
        .i11x(O::Return, 0); // 6
    let mut item = code(1, 0, &a);
    item.debug = Some(Dbg::new(&[]).start(1, 0, x, Some(int)).finish());
    let m = c.static_method("f", "I", &[], item);
    let (ir, text) = lift_ok(c, m);
    assert_eq!(
        binds_of(&ir, 0, 1),
        [(defined_at(&ir, 0), 1), (defined_at(&ir, 1), 3)],
        "{text}"
    );
    assert_eq!(
        ir.locals_ended, 1,
        "the String ends the int's range\n{text}"
    );
}

#[test]
fn a_move_binds_the_moved_value_to_both_locals() {
    let mut c = Case::new();
    let n = c.d.string("n");
    let copy = c.d.string("copy");
    let int = c.d.type_("I");
    let mut a = Asm::new();
    a.i12x(O::Move, 0, 1) // 0..1
        .i22b(O::AddIntLit8, 1, 0, 1) // 1..3: n = copy + 1
        .i11x(O::Return, 1); // 3
    let mut item = code(2, 1, &a);
    item.debug = Some(Dbg::new(&[Some(n)]).start(1, 0, copy, Some(int)).finish());
    let m = c.static_method("f", "I", &["I"], item);
    let (ir, text) = lift_ok(c, m);
    let param = ir.params[0];
    assert_eq!(
        binds_of(&ir, 1, 0),
        [(param, 0), (defined_at(&ir, 1), 3)],
        "{text}"
    );
    assert_eq!(binds_of(&ir, 0, 1), [(param, 1)], "{text}");
    assert_eq!(ir.locals_ended, 0);
}

#[test]
fn phis_inside_a_range_are_bound_at_their_block_start() {
    let mut c = Case::new();
    let n = c.d.string("n");
    let s = c.d.string("s");
    let int = c.d.type_("I");
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 0) // 0: s = 0
        .label("loop")
        .ifz(O::IfLez, 1, "done") // 1..3
        .i12x(O::AddInt2addr, 0, 1) // 3..4: s += n
        .i22b(O::AddIntLit8, 1, 1, -1) // 4..6: n -= 1
        .goto("loop") // 6
        .label("done")
        .i11x(O::Return, 0); // 7
    let mut item = code(2, 1, &a);
    item.debug = Some(Dbg::new(&[Some(n)]).start(1, 0, s, Some(int)).finish());
    let m = c.static_method("f", "I", &["I"], item);
    let (ir, text) = lift_ok(c, m);
    let header = block_at(&ir, 1);
    let phi_of = |reg: u16| {
        // The header's phi whose loop operand is the add of `reg`'s loop write.
        let at = if reg == 0 { 3 } else { 4 };
        let add = defined_at(&ir, at);
        phis(&ir, header)
            .into_iter()
            .find(|(_, args)| args.contains(&add))
            .map(|p| p.0)
            .unwrap()
    };
    // s: the phi at its start, then the add inside the loop.
    assert_eq!(
        binds_of(&ir, 0, 1),
        [(phi_of(0), 1), (defined_at(&ir, 3), 4)],
        "{text}"
    );
    // n: the parameter at 0, the loop phi at the header, then the decrement.
    assert_eq!(
        binds_of(&ir, 1, 0),
        [(ir.params[0], 0), (phi_of(1), 1), (defined_at(&ir, 4), 6)],
        "{text}"
    );
    assert_eq!(ir.locals_ended, 0);
}

#[test]
fn wide_locals_bind_whole_pairs_and_end_when_a_half_is_written() {
    let mut c = Case::new();
    let w = c.d.string("w");
    let hi = c.d.string("hi");
    let bad = c.d.string("bad");
    let long = c.d.type_("J");
    let int = c.d.type_("I");
    let mut a = Asm::new();
    a.i21s(O::ConstWide16, 0, 5) // 0..2: w = 5
        .i21s(O::ConstWide16, 0, 7) // 2..4: w = 7
        .i11n(O::Const4, 1, 0) // 4..5: the high half of w's pair
        .i21s(O::ConstWide16, 0, 9) // 5..7: a pair over hi's register
        .i11x(O::ReturnWide, 0); // 7
    let mut item = code(3, 0, &a);
    item.debug = Some(
        Dbg::new(&[])
            .start(2, 0, w, Some(long))
            .start(2, 2, bad, Some(int))
            .end(3, 2)
            .start(5, 1, hi, Some(int))
            .finish(),
    );
    let m = c.static_method("f", "J", &[], item);
    let (ir, text) = lift_ok(c, m);
    assert_eq!(
        binds_of(&ir, 0, 2),
        [(defined_at(&ir, 0), 2), (defined_at(&ir, 2), 4)],
        "a whole pair is bound; the write to its high half ends it\n{text}"
    );
    assert_eq!(
        binds_of(&ir, 1, 5),
        [(defined_at(&ir, 4), 5)],
        "the narrow local starts with the int, and the pair written over it ends it\n{text}"
    );
    assert!(binds_of(&ir, 2, 2).is_empty(), "nothing writes r2\n{text}");
    assert_eq!(ir.locals_ended, 2, "{text}");
}

#[test]
fn a_local_starting_on_half_a_pair_is_not_bound_and_a_pair_write_ends_it() {
    let mut c = Case::new();
    let x = c.d.string("x");
    let int = c.d.type_("I");
    let mut a = Asm::new();
    a.i21s(O::ConstWide16, 0, 5) // 0..2: r1 holds the high half
        .i21s(O::ConstWide16, 0, 6) // 2..4: overlaps x
        .i11x(O::ReturnWide, 0); // 4
    let mut item = code(2, 0, &a);
    item.debug = Some(Dbg::new(&[]).start(2, 1, x, Some(int)).finish());
    let m = c.static_method("f", "J", &[], item);
    let (ir, text) = lift_ok(c, m);
    assert!(ir.local_bindings.is_empty(), "{text}");
    assert_eq!(ir.locals_ended, 1, "{text}");
}

#[test]
fn reference_locals_take_null_constants_and_subtypes_but_not_other_ints() {
    let mut c = Case::new();
    let o = c.d.string("o");
    let p = c.d.string("p");
    let s = c.d.string("s");
    let object = c.d.type_("Ljava/lang/Object;");
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 0) // 0..1: o = null
        .i11n(O::Const4, 1, 1) // 1..2: an int where p is declared
        .i21c(O::ConstString, 0, s) // 2..4: o = "s"
        .i11x(O::ReturnObject, 0); // 4
    let mut item = code(2, 0, &a);
    item.debug = Some(
        Dbg::new(&[])
            .start(1, 0, o, Some(object))
            .start(2, 1, p, Some(object))
            .finish(),
    );
    let m = c.static_method("f", "Ljava/lang/Object;", &[], item);
    let (ir, text) = lift_ok(c, m);
    assert_eq!(hint(&ir, defined_at(&ir, 0)), TypeHint::Int32, "{text}");
    assert_eq!(
        binds_of(&ir, 0, 1),
        [(defined_at(&ir, 0), 1), (defined_at(&ir, 2), 4)],
        "{text}"
    );
    assert!(
        binds_of(&ir, 1, 2).is_empty(),
        "an int 1 is no reference\n{text}"
    );
    assert_eq!(
        ir.locals_ended, 0,
        "a start value that does not fit ends nothing"
    );
}

#[test]
fn primitive_kinds_must_match_exactly_and_widening_kinds_are_passed_over() {
    let mut c = Case::new();
    let x = c.d.string("x");
    let z = c.d.string("z");
    let int = c.d.type_("I");
    let boolean = c.d.type_("Z");
    let string = c.d.type_("Ljava/lang/String;");
    let char_of = c.callee("ch", "C", &[]);
    let mut a = Asm::new();
    a.i35c(O::InvokeStatic, &[], char_of) // 0..3
        .i11x(O::MoveResult, 0) // 3..4: a char where x:int is declared
        .i22c(O::InstanceOf, 1, 2, string) // 4..6: z = p instanceof String
        .i35c(O::InvokeStatic, &[], char_of) // 6..9
        .i11x(O::MoveResult, 0) // 9..10: another char inside x's range
        .i22b(O::AddIntLit8, 0, 0, 1) // 10..12: an int inside x's range
        .i11x(O::Return, 1); // 12
    let mut item = code(3, 1, &a);
    item.debug = Some(
        Dbg::new(&[None])
            .start(4, 0, x, Some(int))
            .start(6, 1, z, Some(boolean))
            .finish(),
    );
    let m = c.static_method("f", "Z", &["Ljava/lang/String;"], item);
    let (ir, text) = lift_ok(c, m);
    // A char is no int, so neither char is bound; Java widens a char into an int
    // without a conversion, so neither ends x either, and the int after them binds.
    assert_eq!(binds_of(&ir, 0, 4), [(defined_at(&ir, 10), 12)], "{text}");
    assert_eq!(binds_of(&ir, 1, 6), [(defined_at(&ir, 4), 6)], "{text}");
    assert_eq!(ir.locals_ended, 0, "a widening write ends nothing\n{text}");
}

#[test]
fn only_widening_without_a_conversion_is_passed_over() {
    // byte into short and int, short and char into int widen; an int into a char
    // (narrowing) and a boolean into an int contradict and end the range.
    let lifted = |ret: &'static str, local: &'static str| {
        let mut c = Case::new();
        let x = c.d.string("x");
        let ty = c.d.type_(local);
        let value_of = c.callee("v", ret, &[]);
        let mut a = Asm::new();
        a.i11n(O::Const4, 0, 0) // 0..1: x = 0
            .i35c(O::InvokeStatic, &[], value_of) // 1..4
            .i11x(O::MoveResult, 0) // 4..5: x = v()
            .i11n(O::Const4, 0, 1) // 5..6: x = 1
            .i11x(O::Return, 0); // 6
        let mut item = code(1, 0, &a);
        item.debug = Some(Dbg::new(&[]).start(1, 0, x, Some(ty)).finish());
        let m = c.static_method("f", local, &[], item);
        lift_ok(c, m)
    };
    for (ret, local) in [("B", "S"), ("B", "I"), ("S", "I"), ("C", "I")] {
        let (ir, text) = lifted(ret, local);
        assert_eq!(
            binds_of(&ir, 0, 1),
            [(defined_at(&ir, 0), 1), (defined_at(&ir, 5), 6)],
            "{ret} into {local}\n{text}"
        );
        assert_eq!(ir.locals_ended, 0, "{ret} into {local}\n{text}");
    }
    for (ret, local) in [("I", "C"), ("Z", "I"), ("C", "S"), ("S", "B")] {
        let (ir, text) = lifted(ret, local);
        assert_eq!(
            binds_of(&ir, 0, 1),
            [(defined_at(&ir, 0), 1)],
            "{ret} into {local}\n{text}"
        );
        assert_eq!(ir.locals_ended, 1, "{ret} into {local}\n{text}");
    }
}

#[test]
fn a_widening_start_value_is_left_unbound_and_the_range_stays_open() {
    // `int c = s.charAt(0); c += 1;` and a loop whose exit phi joins a char and an
    // int: the char is not bound, ends nothing, and the values after it are bound.
    let mut c = Case::new();
    let name = c.d.string("c");
    let int = c.d.type_("I");
    let char_of = c.callee("ch", "C", &[]);
    let mut a = Asm::new();
    a.i35c(O::InvokeStatic, &[], char_of) // 0..3
        .i11x(O::MoveResult, 0) // 3..4: c = ch()
        .i22b(O::AddIntLit8, 0, 0, 1) // 4..6: c += 1
        .label("loop")
        .ifz(O::IfEqz, 1, "done") // 6..8
        .i35c(O::InvokeStatic, &[], char_of) // 8..11
        .i11x(O::MoveResult, 0) // 11..12: c = ch()
        .goto("loop") // 12
        .label("done")
        .i11x(O::Return, 0); // 13
    let mut item = code(2, 1, &a);
    item.debug = Some(Dbg::new(&[None]).start(4, 0, name, Some(int)).finish());
    let m = c.static_method("f", "I", &["I"], item);
    let (ir, text) = lift_ok(c, m);
    let header = block_at(&ir, 6);
    let phi = phi_in(&ir, header);
    // The start value is the char: not bound. `c += 1` and the loop phi joining it with
    // the second char (an int32) are bound; the second char inside the loop ends nothing.
    assert_eq!(hint(&ir, phi), TypeHint::Int32, "{text}");
    assert_eq!(
        binds_of(&ir, 0, 4),
        [(defined_at(&ir, 4), 6), (phi, 6)],
        "{text}"
    );
    assert_eq!(ir.locals_ended, 0, "{text}");
}

#[test]
fn a_class_unrelated_to_the_declared_one_is_not_bound() {
    let mut c = Case::new();
    let b = c.d.string("b");
    let o = c.d.string("o");
    let object = c.d.type_("Ljava/lang/Object;");
    let class_a = c.d.type_("LA;");
    let class_b = c.d.type_("LB;");
    for class in [class_a, class_b] {
        c.d.classes.push(ClassItem {
            class,
            access: PUBLIC,
            superclass: Some(object),
            direct: Vec::new(),
            virtuals: Vec::new(),
        });
    }
    let mut a = Asm::new();
    a.i21c(O::NewInstance, 0, class_a) // 0..2: an A where b:B is declared
        .i21c(O::NewInstance, 1, class_a) // 2..4: an A where o:Object is declared
        .i10x(O::ReturnVoid); // 4
    let mut item = code(2, 0, &a);
    item.debug = Some(
        Dbg::new(&[])
            .start(2, 0, b, Some(class_b))
            .start(4, 1, o, Some(object))
            .finish(),
    );
    let m = c.static_method("f", "V", &[], item);
    let (ir, text) = lift_ok(c, m);
    assert!(binds_of(&ir, 0, 2).is_empty(), "{text}");
    assert_eq!(binds_of(&ir, 1, 4), [(defined_at(&ir, 2), 4)], "{text}");
}

#[test]
fn the_write_that_ends_a_range_belongs_to_the_range_that_opens_there() {
    let mut c = Case::new();
    let x = c.d.string("x");
    let y = c.d.string("y");
    let int = c.d.type_("I");
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 1) // 0..1
        .i22b(O::AddIntLit8, 0, 0, 2) // 1..3
        .i11x(O::Return, 0); // 3
    let mut item = code(1, 0, &a);
    item.debug = Some(
        Dbg::new(&[])
            .start(1, 0, x, Some(int))
            .end(3, 0)
            .start(3, 0, y, Some(int))
            .finish(),
    );
    let m = c.static_method("f", "I", &[], item);
    let (ir, text) = lift_ok(c, m);
    assert_eq!(binds_of(&ir, 0, 1), [(defined_at(&ir, 0), 1)], "{text}");
    assert_eq!(binds_of(&ir, 0, 3), [(defined_at(&ir, 1), 3)], "{text}");
    assert_eq!(ir.locals_ended, 0);
}

#[test]
fn a_local_without_a_declared_type_is_not_bound() {
    let mut c = Case::new();
    let x = c.d.string("x");
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 1).i11x(O::Return, 0);
    let mut item = code(1, 0, &a);
    item.debug = Some(Dbg::new(&[]).start(1, 0, x, None).finish());
    let m = c.static_method("f", "I", &[], item);
    let (ir, text) = lift_ok(c, m);
    assert_eq!(ir.meta.locals.len(), 1, "{text}");
    assert!(ir.local_bindings.is_empty(), "{text}");
}

#[test]
fn a_join_nothing_reads_binds_the_value_every_path_brings() {
    // r0 is 5 on both paths into the join, and nothing reads it there: no phi exists,
    // and the local still binds the 5.
    let lifted = |second: Option<i8>| {
        let mut c = Case::new();
        let k = c.d.string("k");
        let int = c.d.type_("I");
        let mut a = Asm::new();
        a.i11n(O::Const4, 0, 5) // 0
            .ifz(O::IfEqz, 1, "other") // 1..3
            .goto("join") // 3
            .label("other");
        match second {
            Some(v) => a.i11n(O::Const4, 0, v), // 4
            None => a.i10x(O::Nop),
        };
        a.label("join").i11x(O::Return, 1); // 5
        let mut item = code(2, 1, &a);
        item.debug = Some(Dbg::new(&[None]).start(5, 0, k, Some(int)).finish());
        let m = c.static_method("f", "I", &["I"], item);
        lift_ok(c, m)
    };
    let (ir, text) = lifted(None);
    assert_eq!(all_phis(&ir), 0, "{text}");
    assert_eq!(binds_of(&ir, 0, 5), [(defined_at(&ir, 0), 5)], "{text}");
    // With a 6 on one path a phi would be needed, and there is none to bind.
    let (ir, text) = lifted(Some(6));
    assert_eq!(all_phis(&ir), 0, "{text}");
    assert!(binds_of(&ir, 0, 5).is_empty(), "{text}");
}

#[test]
fn a_copy_of_a_pruned_phi_is_passed_over() {
    // The loop phi of r1 is only copied into r0, which nothing reads: construction prunes
    // it, so the copy has no value of the IR to bind, and it ends nothing either.
    let mut c = Case::new();
    let k = c.d.string("k");
    let int = c.d.type_("I");
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 0) // 0..1: k = 0
        .i11n(O::Const4, 1, 1) // 1..2
        .label("loop")
        .i12x(O::Move, 0, 1) // 2..3: k = r1 (a phi of the loop)
        .i11n(O::Const4, 1, 2) // 3..4
        .ifz(O::IfEqz, 2, "loop") // 4..6
        .i11x(O::Return, 2); // 6
    let mut item = code(3, 1, &a);
    item.debug = Some(Dbg::new(&[None]).start(1, 0, k, Some(int)).finish());
    let m = c.static_method("f", "I", &["I"], item);
    let (ir, text) = lift_ok(c, m);
    assert_eq!(all_phis(&ir), 0, "{text}");
    assert_eq!(binds_of(&ir, 0, 1), [(defined_at(&ir, 0), 1)], "{text}");
    assert_eq!(ir.locals_ended, 0, "{text}");
}

#[test]
fn lifting_charges_fuel_and_fails_with_budget_when_it_runs_out() {
    let mut c = Case::new();
    let n = c.d.string("n");
    let s = c.d.string("s");
    let int = c.d.type_("I");
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 0)
        .label("loop")
        .ifz(O::IfLez, 1, "done")
        .i12x(O::AddInt2addr, 0, 1)
        .i22b(O::AddIntLit8, 1, 1, -1)
        .goto("loop")
        .label("done")
        .i11x(O::Return, 0);
    let mut item = code(2, 1, &a);
    item.debug = Some(Dbg::new(&[Some(n)]).start(1, 0, s, Some(int)).finish());
    let m = c.static_method("f", "I", &["I"], item);
    let bytes = c.build();
    let dex = Dex::open(&bytes).unwrap();
    let mut program = Program::new();
    program.add_dex("t.dex", dex, Role::Primary).unwrap();
    program.finish().unwrap();
    let id = program
        .dex_map(DexId(0))
        .unwrap()
        .method(MethodIdx(m))
        .unwrap();
    let plenty = 1_000_000;
    let mut fuel = Fuel::new(plenty);
    let ir = lift_method(&program, id, &mut fuel).unwrap();
    let used = plenty - fuel.remaining();
    assert!(used > 20, "every stage charges: {used}");
    assert!(!ir.local_bindings.is_empty());
    // The same input costs the same, and exactly that much is enough.
    let mut again = Fuel::new(plenty);
    assert_eq!(lift_method(&program, id, &mut again), Ok(ir.clone()));
    assert_eq!(plenty - again.remaining(), used);
    let mut exact = Fuel::new(used);
    assert_eq!(lift_method(&program, id, &mut exact), Ok(ir));
    assert!(exact.is_exhausted());
    // Any less fails with the budget reason, wherever it runs out, and leaves none.
    for budget in 0..used {
        let mut short = Fuel::new(budget);
        let e = lift_method(&program, id, &mut short).unwrap_err();
        assert_eq!(e, Error::Budget, "with {budget} of {used}");
        assert_eq!(e.kind(), "budget");
        assert!(!e.is_bug() && e.at().is_none());
        assert!(short.is_exhausted());
    }
}

#[test]
fn the_start_value_reaches_through_a_catch_edge_as_the_state_before_the_throw() {
    // r0 is 7 before the throwing invoke; the try block then writes 8 or nothing. The
    // handler's code is also reached normally, so a synthetic handler block leads into
    // it, and nothing reads r0 there. Through the catch edge r0 is the 7 the throwing
    // block started with; through the fallthrough it is the try block's last write.
    let lifted = |write_8: bool| {
        let mut c = Case::new();
        let k = c.d.string("k");
        let int = c.d.type_("I");
        let may = may_throw(&mut c);
        let mut a = Asm::new();
        a.i11n(O::Const4, 0, 7) // 0
            .label("try")
            .i35c(O::InvokeStatic, &[], may); // 1..4
        if write_8 {
            a.i11n(O::Const4, 0, 8); // 4..5
        } else {
            a.i10x(O::Nop);
        }
        a.label("handler").i11x(O::Return, 1); // 5
        let mut item = code(2, 1, &a);
        item.tries = vec![(a.at("try"), 4, 0)];
        item.handlers = vec![Handler {
            catches: vec![],
            catch_all: Some(a.at("handler")),
        }];
        item.debug = Some(Dbg::new(&[None]).start(5, 0, k, Some(int)).finish());
        let m = c.static_method("f", "I", &["I"], item);
        lift_ok(c, m)
    };
    let (ir, text) = lifted(false);
    let synthetic = ir.blocks.iter().filter(|b| b.start.0 == 5).count();
    assert_eq!(
        synthetic, 2,
        "a synthetic handler block and the code\n{text}"
    );
    assert_eq!(binds_of(&ir, 0, 5), [(defined_at(&ir, 0), 5)], "{text}");
    // With the 8, the catch edge still brings the 7: the paths disagree and no phi
    // exists to bind.
    let (ir, text) = lifted(true);
    assert_eq!(all_phis(&ir), 0, "{text}");
    assert!(binds_of(&ir, 0, 5).is_empty(), "{text}");
}

#[test]
fn a_phi_of_nulls_is_no_const_and_ends_a_reference_local() {
    // Both paths assign a `const 0` that is never used as a reference directly, so the
    // join's phi is hinted int32. Only a `Const` 0 may be bound to a reference local
    // with that hint (docs/IR.md §6), so the phi ends the range.
    let mut c = Case::new();
    let o = c.d.string("o");
    let object = c.d.type_("Ljava/lang/Object;");
    let mut a = Asm::new();
    a.i11n(O::Const4, 0, 0) // 0..1: o = null
        .ifz(O::IfEqz, 1, "join") // 1..3
        .i11n(O::Const4, 0, 0) // 3..4: o = null
        .label("join")
        .ifz(O::IfEqz, 0, "out") // 4..6: reads o
        .label("out")
        .i10x(O::ReturnVoid); // 6
    let mut item = code(2, 1, &a);
    item.debug = Some(Dbg::new(&[None]).start(1, 0, o, Some(object)).finish());
    let m = c.static_method("f", "V", &["I"], item);
    let (ir, text) = lift_ok(c, m);
    let join = block_at(&ir, 4);
    assert_eq!(hint(&ir, phi_in(&ir, join)), TypeHint::Int32, "{text}");
    assert_eq!(
        binds_of(&ir, 0, 1),
        [(defined_at(&ir, 0), 1), (defined_at(&ir, 3), 4)],
        "{text}"
    );
    assert_eq!(ir.locals_ended, 1, "{text}");
}

#[test]
fn a_value_of_a_proper_supertype_is_not_bound() {
    // B extends A. An A where b:B is declared is no B (Java would need a cast): it is not
    // bound at b's start, and as a later write it ends b. A B where a:A is declared
    // binds. java.lang.Object is a subtype of nothing else, defined or not, so an Object
    // where s:String is declared is not bound either.
    let mut c = Case::new();
    let a_name = c.d.string("a");
    let b_name = c.d.string("b");
    let s_name = c.d.string("s");
    let object = c.d.type_("Ljava/lang/Object;");
    let string = c.d.type_("Ljava/lang/String;");
    let class_a = c.d.type_("LA;");
    let class_b = c.d.type_("LB;");
    for (class, superclass) in [(class_a, object), (class_b, class_a)] {
        c.d.classes.push(ClassItem {
            class,
            access: PUBLIC,
            superclass: Some(superclass),
            direct: Vec::new(),
            virtuals: Vec::new(),
        });
    }
    let object_of = c.callee("o", "Ljava/lang/Object;", &[]);
    let mut a = Asm::new();
    a.i21c(O::NewInstance, 0, class_a) // 0..2: an A where b:B starts
        .i21c(O::NewInstance, 1, class_b) // 2..4: a B where a:A starts
        .i21c(O::NewInstance, 0, class_b) // 4..6: a B inside b's range
        .i21c(O::NewInstance, 0, class_a) // 6..8: an A inside b's range
        .i35c(O::InvokeStatic, &[], object_of) // 8..11
        .i11x(O::MoveResultObject, 2) // 11..12: an Object where s:String starts
        .i10x(O::ReturnVoid); // 12
    let mut item = code(3, 0, &a);
    item.debug = Some(
        Dbg::new(&[])
            .start(2, 0, b_name, Some(class_b))
            .start(4, 1, a_name, Some(class_a))
            .start(12, 2, s_name, Some(string))
            .finish(),
    );
    let m = c.static_method("f", "V", &[], item);
    let (ir, text) = lift_ok(c, m);
    assert_eq!(binds_of(&ir, 0, 2), [(defined_at(&ir, 4), 6)], "{text}");
    assert_eq!(binds_of(&ir, 1, 4), [(defined_at(&ir, 2), 4)], "{text}");
    assert!(binds_of(&ir, 2, 12).is_empty(), "{text}");
    assert_eq!(ir.locals_ended, 1, "the A at 0008 ends b\n{text}");
}

#[test]
fn a_reference_cast_in_place_is_passed_over_for_the_cast() {
    // `p = (P) o()`: the invoke's Object lands in p's register and check-cast narrows it
    // in place. The Object is no P, but the cast that follows decides, and binds. A cast
    // to a class that is no P ends the range at the cast; an Object that something
    // other than a cast of it replaces ends the range itself.
    let lifted = |cast_to: &'static str, intervene: bool| {
        let mut c = Case::new();
        let p_name = c.d.string("p");
        let object = c.d.type_("Ljava/lang/Object;");
        let class_p = c.d.type_("LP;");
        let class_q = c.d.type_("LQ;");
        for class in [class_p, class_q] {
            c.d.classes.push(ClassItem {
                class,
                access: PUBLIC,
                superclass: Some(object),
                direct: Vec::new(),
                virtuals: Vec::new(),
            });
        }
        let target = c.d.type_(cast_to);
        let object_of = c.callee("o", "Ljava/lang/Object;", &[]);
        let mut a = Asm::new();
        a.i21c(O::NewInstance, 0, class_p) // 0..2: p = new P
            .i35c(O::InvokeStatic, &[], object_of) // 2..5
            .i11x(O::MoveResultObject, 0); // 5..6: the Object in p's register
        if intervene {
            a.i12x(O::MoveObject, 0, 1); // 6..7: p = the parameter
        }
        a.i21c(O::CheckCast, 0, target) // the cast in place
            .i10x(O::ReturnVoid);
        let mut item = code(2, 1, &a);
        item.debug = Some(
            Dbg::new(&[None])
                .start(2, 0, p_name, Some(class_p))
                .finish(),
        );
        let m = c.static_method("f", "V", &["LP;"], item);
        lift_ok(c, m)
    };
    let (ir, text) = lifted("LP;", false);
    assert_eq!(
        binds_of(&ir, 0, 2),
        [(defined_at(&ir, 0), 2), (defined_at(&ir, 6), 8)],
        "{text}"
    );
    assert_eq!(ir.locals_ended, 0, "{text}");
    let (ir, text) = lifted("LQ;", false);
    assert_eq!(binds_of(&ir, 0, 2), [(defined_at(&ir, 0), 2)], "{text}");
    assert_eq!(ir.locals_ended, 1, "a Q is no P\n{text}");
    let (ir, text) = lifted("LP;", true);
    assert_eq!(
        binds_of(&ir, 0, 2),
        [(defined_at(&ir, 0), 2)],
        "the Object ends p before the move\n{text}"
    );
    assert_eq!(ir.locals_ended, 1, "{text}");
}

#[test]
fn a_dead_copy_over_a_local_ends_nothing_whatever_registers_it_writes() {
    // The review's shape: the wide phi of v2 at the join is only copied over v0 and v1 by
    // a move-wide whose value the next write discards, so pruning removes it. The copy
    // overlaps n in v1, but it is no value of the IR and nothing assigns it: it ends
    // nothing. When a later instruction reads the copy, the phi survives and the copy,
    // a pair over n's register, ends n.
    let lifted = |read_copy: bool| {
        let mut c = Case::new();
        let n = c.d.string("n");
        let int = c.d.type_("I");
        let mut a = Asm::new();
        a.ifz(O::IfEqz, 4, "b") // 0..2
            .i12x(O::MoveWide, 2, 5) // 2..3
            .goto("join") // 3
            .label("b")
            .i12x(O::MoveWide, 2, 7) // 4..5
            .label("join")
            .i11n(O::Const4, 1, 7) // 5..6
            .i12x(O::MoveWide, 0, 2); // 6..7: over v0 and n's v1
        if read_copy {
            a.i12x(O::LongToInt, 0, 0); // 7..8
        } else {
            a.i11n(O::Const4, 0, 0); // 7..8
        }
        a.i11x(O::Return, 0); // 8
        let mut item = code(9, 5, &a);
        item.debug = Some(
            Dbg::new(&[None, None, None])
                .start(6, 1, n, Some(int))
                .finish(),
        );
        let m = c.static_method("f", "I", &["Z", "J", "J"], item);
        lift_ok(c, m)
    };
    let (ir, text) = lifted(false);
    assert_eq!(all_phis(&ir), 0, "{text}");
    assert_eq!(binds_of(&ir, 1, 6), [(defined_at(&ir, 5), 6)], "{text}");
    assert_eq!(ir.locals_ended, 0, "{text}");
    let (ir, text) = lifted(true);
    assert_eq!(all_phis(&ir), 1, "{text}");
    assert_eq!(binds_of(&ir, 1, 6), [(defined_at(&ir, 5), 6)], "{text}");
    assert_eq!(ir.locals_ended, 1, "{text}");
}

#[test]
fn overlapping_ranges_of_a_wrapping_address_are_bound_once() {
    // DBG_ADVANCE_PC wraps the address as ART's uint32_t address does, so 17 bytes of
    // debug info can open the range [0, W) of r0 once more: at W a new start closes it,
    // and back at 0 the next start drops the empty range it left. Binding every copy
    // would cost the W writes once per copy; only the first of one register's
    // overlapping ranges is bound, so bindings and fuel stay linear.
    const W: u32 = 200;
    const K: u32 = 1000;
    let lifted = |k: u32| {
        let mut c = Case::new();
        let x = c.d.string("x");
        let int = c.d.type_("I");
        let mut a = Asm::new();
        for _ in 0..W {
            a.i11n(O::Const4, 0, 1);
        }
        a.i10x(O::ReturnVoid);
        let mut debug = Dbg::new(&[]);
        debug.start(0, 0, x, Some(int));
        for _ in 0..k {
            debug
                .advance_by(W)
                .start(W, 0, x, Some(int))
                .advance_by(W.wrapping_neg())
                .start(0, 0, x, Some(int));
        }
        let mut item = code(1, 0, &a);
        item.debug = Some(debug.finish());
        let m = c.static_method("f", "V", &[], item);
        lift_counted(c, m)
    };
    let (one, used_one) = lifted(1);
    let (ir, used) = lifted(K);
    // K copies of [0, W), then the last start's range to the end, over [0, W) as well.
    assert_eq!(ir.meta.locals.len(), K as usize + 1);
    assert!(
        ir.meta
            .locals
            .iter()
            .all(|l| l.reg == 0 && l.start.0 == 0 && l.end.0 >= W)
    );
    // Nothing is in r0 at 0; each write at 1..W - 1 is bound once.
    for lifted in [&one, &ir] {
        assert_eq!(lifted.local_bindings.len(), W as usize - 1);
        assert!(lifted.local_bindings.iter().all(|b| b.local.0 == 0));
        assert_eq!(lifted.locals_ended, 0);
    }
    // Each copy costs its own bytes, decoded twice, and its range; not the writes again.
    let per_copy = (used - used_one) / u64::from(K - 1);
    assert!(per_copy < 64, "{per_copy} units per copy of the range");
}

#[test]
fn start_values_behind_a_chain_of_joins_cost_linear_fuel() {
    // The review's shape: v0 is written once and never read, and a local starts on it at
    // every join of a chain of N. Each start walks back through every join before it to
    // the write; the walks remember each state they resolve, so binding costs a few
    // units per join instead of the chain once per local.
    const N: u32 = 2000;
    let lifted = |locals: bool| {
        let mut c = Case::new();
        let x = c.d.string("x");
        let int = c.d.type_("I");
        let mut a = Asm::new();
        a.i11n(O::Const4, 0, 0);
        for _ in 0..N {
            // if-eqz v1, +3; nop
            a.raw(&[(1 << 8) | 0x38, 3]).i10x(O::Nop);
        }
        a.i10x(O::ReturnVoid);
        let mut item = code(2, 1, &a);
        if locals {
            let mut debug = Dbg::new(&[None]);
            for i in 0..N {
                debug.start(1 + 3 * i, 0, x, Some(int));
            }
            item.debug = Some(debug.finish());
        }
        let m = c.static_method("f", "V", &["I"], item);
        lift_counted(c, m)
    };
    let (_, without) = lifted(false);
    let (ir, with) = lifted(true);
    let zero = defined_at(&ir, 0);
    let bound: Vec<_> = binds(&ir).into_iter().filter(|b| b.0 == 0).collect();
    assert_eq!(bound.len(), N as usize);
    assert!(
        bound
            .iter()
            .all(|&(_, start, v, at)| v == zero && at == start)
    );
    let units = u64::from(3 * N + 2);
    let locals = ir.meta.locals.len() as u64;
    let cost = with - without;
    assert!(
        cost < 16 * (units + locals),
        "{cost} units of fuel for {units} code units and {locals} locals"
    );
}

#[test]
fn the_walks_to_start_values_stop_at_their_step_bound() {
    // R registers written at the top, a chain of N joins that reads none of them, and a
    // local on each at the end: each walks the chain for its own register. Under a small
    // bound the walks run out and leave the later starts unbound, never an error, and
    // the same way every time.
    const R: u16 = 200;
    const N: u32 = 50;
    let build = || {
        let mut c = Case::new();
        let x = c.d.string("x");
        let int = c.d.type_("I");
        let mut a = Asm::new();
        for r in 0..R {
            a.i21s(O::Const16, r, r as i16);
        }
        for _ in 0..N {
            // if-eqz vR (the parameter), +3; nop
            a.raw(&[(R << 8) | 0x38, 3]).i10x(O::Nop);
        }
        let end = a.pos();
        a.i10x(O::ReturnVoid);
        let mut debug = Dbg::new(&[None]);
        for r in 0..R {
            debug.start(end, r, x, Some(int));
        }
        let mut item = code(R + 1, 1, &a);
        item.debug = Some(debug.finish());
        let m = c.static_method("f", "V", &["I"], item);
        (c, m)
    };
    let started = |ir: &MethodIr| {
        ir.local_bindings
            .iter()
            .filter(|b| ir.local(b.local).unwrap().reg < R)
            .count()
    };
    let (c, m) = build();
    let full = lift_quiet(c, m, crate::lower::SSA_BUDGET).unwrap();
    assert_eq!(started(&full), usize::from(R));
    let (c, m) = build();
    let capped = lift_quiet(c, m, 2_000).unwrap();
    let n = started(&capped);
    assert!(
        n > 0 && n < usize::from(R),
        "{n} of {R} starts bound under the bound"
    );
    let (c, m) = build();
    assert_eq!(lift_quiet(c, m, 2_000).unwrap(), capped);
}

#[test]
fn debug_info_is_charged_as_it_is_decoded() {
    // The bytes of the debug info are charged as the line table is decoded, before its
    // entries are kept, and again before the local variables decode them.
    let lifted = |debug: Option<Vec<u8>>, fuel: &mut Fuel| {
        let mut c = Case::new();
        let mut a = Asm::new();
        a.i11n(O::Const4, 0, 1).i10x(O::ReturnVoid);
        let mut item = code(1, 0, &a);
        item.debug = debug;
        let m = c.static_method("f", "V", &[], item);
        lift_fueled(c, m, fuel)
    };
    let mut fuel = Fuel::unlimited();
    lifted(None, &mut fuel).unwrap();
    let base = u64::MAX - fuel.remaining();
    // line_start 1, no parameter names, 1000 positions at address 0.
    let mut positions = vec![1, 0];
    positions.extend(std::iter::repeat_n(0x0e, 1000));
    let mut fuel = Fuel::unlimited();
    let ir = lifted(Some(positions.clone()), &mut fuel).unwrap();
    assert_eq!(ir.meta.lines.len(), 1000);
    // The item's bytes (with the end opcode the builder adds), twice.
    let bytes = positions.len() as u64 + 1;
    assert_eq!(u64::MAX - fuel.remaining(), base + 2 * bytes);
    // Then an event that does not decode: a register past 65535. Such debug info leaves
    // both tables empty, but what was decoded before the failure was charged on the
    // way, so a budget that covers the method without debug info runs out in the line
    // table rather than after it.
    let mut broken = positions;
    broken.push(0x03);
    encode_uleb128(70_000, &mut broken);
    broken.extend([1, 1]);
    let mut fuel = Fuel::unlimited();
    let ir = lifted(Some(broken.clone()), &mut fuel).unwrap();
    assert!(ir.meta.lines.is_empty() && ir.meta.locals.is_empty());
    assert!(u64::MAX - fuel.remaining() >= base + 1000);
    let mut fuel = Fuel::new(base + 100);
    assert_eq!(lifted(Some(broken), &mut fuel), Err(Error::Budget));
    assert!(fuel.is_exhausted());
}
