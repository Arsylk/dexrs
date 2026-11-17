//! Golden tests of the canonical listing (`docs/IR.md` §5) on hand-built methods.
//!
//! The listings live in `tests/golden/<name>.ir`; `UPDATE_GOLDEN=1 cargo test` rewrites
//! them, otherwise the test diffs.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    reason = "tests assert on methods they built themselves"
)]

use std::path::Path;

use dexrs_insn::CodeUnit;
use dexrs_ir::{
    ArrayData, BinOp, BlockId, CallSiteId, CmpOp, Cond, ConstValue, ElemKind, InstId, InvokeKind,
    InvokeTarget, IrBuilder, LineEntry, LocalRange, LocalRangeId, MethodHandleId, MethodIr,
    MethodMeta, NameTable, NumKind, Op, Operands, SwitchCase, SwitchId, SwitchTable, Terminator,
    TryHandler, TryRange, TypeHint, UnOp, ValueId, VarName, print, print_to, verify,
};
use dexrs_model::{CallSiteIdx, DexId, MethodHandleIdx, Prim};

fn golden(name: &str, text: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(format!("{name}.ir"));
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{}: {e}; run with UPDATE_GOLDEN=1 to create it",
            path.display()
        )
    });
    assert!(
        want == text,
        "{} differs:\n--- golden\n{want}\n--- printed\n{text}",
        path.display()
    );
}

fn cu(n: u32) -> CodeUnit {
    CodeUnit(n)
}

/// The method of the example in `docs/IR.md` §5, as far as the example shows it. Its
/// handler phi takes values defined inside the throwing blocks, so it does not verify; it
/// is here for its text.
fn ir_md_example(names: &mut NameTable) -> MethodIr {
    let method = names.add_method("Lcom/x/Y;", "foo", "I", &["I"]);
    let bar = names.add_method("Lcom/x/Y;", "bar", "I", &["I"]);
    let class = names.add_type("Lcom/x/Y;");
    let int = names.add_type("I");
    let exception = names.add_type("Ljava/lang/Exception;");
    let meta = MethodMeta {
        registers: 4,
        ins: 2,
        outs: 1,
        units: 18,
        ..MethodMeta::default()
    };
    let mut b = IrBuilder::new(method, meta);
    let b0 = b.new_block(cu(0));
    let b1 = b.new_block(cu(6));
    let b2 = b.new_block(cu(0xb));
    let b3 = b.new_block(cu(0x10));
    let this = b.new_param(TypeHint::Exact(class));
    let x = b.new_param(TypeHint::Exact(int));
    let _ = this;
    let ten = b.new_value(TypeHint::Int32);
    b.push_inst(
        b0,
        Op::Const {
            dst: ten,
            value: ConstValue::I32(10),
        },
        cu(0),
    );
    let sum = b.new_value(TypeHint::Int32);
    b.push_inst(
        b0,
        Op::Binary {
            dst: sum,
            op: BinOp::Add,
            kind: NumKind::Int,
            lhs: x,
            rhs: ten,
        },
        cu(2),
    );
    let iff = Terminator::If {
        cond: Cond::Ge,
        lhs: sum,
        rhs: Some(x),
        then_: b2,
        else_: b1,
    };
    b.set_term(b0, iff, Some(cu(4)));
    let call = |b: &mut IrBuilder, blk: BlockId, at: u32| -> (ValueId, ValueId) {
        let arg = b.new_value(TypeHint::Int32);
        b.push_inst(
            blk,
            Op::Const {
                dst: arg,
                value: ConstValue::I32(1),
            },
            cu(at),
        );
        let res = b.new_value(TypeHint::Exact(int));
        let args = b.operands(&[arg]);
        let op = Op::Invoke {
            dst: Some(res),
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(bar),
            args,
        };
        b.push_inst(blk, op, cu(at + 1));
        assert!(b.add_catch(blk, Some(exception), b3));
        (arg, res)
    };
    let (v4, v5) = call(&mut b, b1, 6);
    b.set_term(b1, Terminator::Return(Some(v5)), Some(cu(0xa)));
    let (v6, v7) = call(&mut b, b2, 0xb);
    let v8 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b2,
        Op::Binary {
            dst: v8,
            op: BinOp::Mul,
            kind: NumKind::Int,
            lhs: v7,
            rhs: v6,
        },
        cu(0xe),
    );
    b.set_term(b2, Terminator::Return(Some(v8)), Some(cu(0xf)));
    let v9 = b.new_value(TypeHint::Int32);
    let phi = b.push_inst(
        b3,
        Op::Phi {
            dst: v9,
            args: Operands::EMPTY,
        },
        cu(0x10),
    );
    b.set_phi_args(phi, &[v4, v6]);
    let v10 = b.new_value(TypeHint::Exact(exception));
    b.push_inst(b3, Op::Exception { dst: v10 }, cu(0x10));
    b.set_term(b3, Terminator::Return(Some(v9)), Some(cu(0x11)));
    b.finish().unwrap()
}

#[test]
fn the_example_of_the_contract_prints_as_documented() {
    let mut names = NameTable::new();
    let ir = ir_md_example(&mut names);
    let text = print(&ir, &names);
    golden("ir_md_example", &text);
    let lines: Vec<&str> = text.lines().collect();
    // The lines docs/IR.md §5 shows in full; a line it shows without the annotations the
    // printer adds to every instruction (`@` position, `; ` hint) must be their prefix.
    let exact = [
        "method Lcom/x/Y;->foo(I)I  regs=4 ins=2 outs=1 units=18",
        "B0 @0000:",
        "  v0 = param 0            ; this : Lcom/x/Y;",
        "  v1 = param 1            ; I",
        "  if ge v3, v1 -> B2 else B1   @0004",
        "B1 @0006  preds: B0(iffalse):",
        "B3 @0010  preds: B1(catch Ljava/lang/Exception;) B2(catch Ljava/lang/Exception;):",
    ];
    for want in exact {
        assert!(lines.contains(&want), "missing {want:?} in\n{text}");
    }
    let prefixes = [
        "  v2 = const i32 10       @0000",
        "  v3 = binary add.int v1, v2   @0002",
        "  v9 = phi [B1: v4, B2: v6]",
    ];
    for want in prefixes {
        assert!(
            lines.iter().any(|l| l.starts_with(want)),
            "no line starts with {want:?} in\n{text}"
        );
    }
    // The exception line of the example, with this printer's position before the hint.
    assert!(
        lines.contains(&"  v10 = exception          @0010  ; Ljava/lang/Exception;"),
        "{text}"
    );
}

/// A method that uses every operation, constant, terminator and trailer table, and
/// verifies.
fn every_op(names: &mut NameTable) -> MethodIr {
    let run = names.add_method("Lp/All;", "run", "V", &["I", "J", "Ljava/lang/String;"]);
    let all = names.add_type("Lp/All;");
    let int = names.add_type("I");
    let long = names.add_type("J");
    let string = names.add_type("Ljava/lang/String;");
    let chars = names.add_type("Ljava/lang/CharSequence;");
    let ints = names.add_type("[I");
    let arith = names.add_type("Ljava/lang/ArithmeticException;");
    let throwable = names.add_type("Ljava/lang/Throwable;");
    let hi = names.add_string("hi\n\"there\"\t\\ \u{1b}");
    let f = names.add_method("Lp/All;", "f", "V", &["J"]);
    let g = names.add_method("Lp/All;", "g", "I", &[]);
    let iface = names.add_method("Ljava/lang/Runnable;", "run", "V", &[]);
    let init = names.add_method("Ljava/lang/Object;", "<init>", "V", &[]);
    let invoke = names.add_method(
        "Ljava/lang/invoke/MethodHandle;",
        "invoke",
        "Ljava/lang/Object;",
        &["[Ljava/lang/Object;"],
    );
    let call_proto = names.add_proto("Ljava/lang/Object;", &["I"]);
    let void_int = names.add_proto("V", &["I"]);
    let w = names.add_field("Lp/All;", "w", "J");
    let s = names.add_field("Lp/All;", "s", "Ljava/lang/String;");
    let flag = names.add_field("Lp/All;", "flag", "Z");
    let short = names.add_field("Lp/All;", "sh", "S");
    let count = names.add_string("count");
    let sig = names.add_string("TT;");

    let meta = MethodMeta {
        registers: 9,
        ins: 5,
        outs: 3,
        units: 0x60,
        tries: vec![TryRange {
            start: cu(0x20),
            end: cu(0x40),
            handlers: vec![
                TryHandler {
                    ty: Some(arith),
                    at: cu(0x50),
                },
                TryHandler {
                    ty: None,
                    at: cu(0x54),
                },
            ],
        }],
        lines: vec![
            LineEntry {
                at: cu(0),
                line: 10,
            },
            LineEntry {
                at: cu(0x20),
                line: 11,
            },
        ],
        locals: vec![
            LocalRange {
                reg: 4,
                name: VarName::This,
                ty: Some(all),
                signature: None,
                start: cu(0),
                end: cu(0x60),
            },
            LocalRange {
                reg: 5,
                name: VarName::Named(count),
                ty: Some(int),
                signature: Some(sig),
                start: cu(2),
                end: cu(0x40),
            },
            LocalRange {
                reg: 6,
                name: VarName::Anonymous,
                ty: None,
                signature: None,
                start: cu(4),
                end: cu(6),
            },
        ],
    };
    let mut b = IrBuilder::new(run, meta);
    let blk: Vec<BlockId> = [0, 0x20, 0x44, 0x48, 0x4c, 0x50, 0x54]
        .iter()
        .map(|&s| b.new_block(cu(s)))
        .collect();
    let this = b.new_param(TypeHint::Exact(all));
    let x = b.new_param(TypeHint::Exact(int));
    let y = b.new_param(TypeHint::Exact(long));
    let text = b.new_param(TypeHint::Exact(string));
    let at = std::cell::Cell::new(0);
    let push = |b: &mut IrBuilder,
                block: usize,
                hint: Option<TypeHint>,
                op: &dyn Fn(Option<ValueId>) -> Op| {
        let dst = hint.map(|h| b.new_value(h));
        b.push_inst(blk[block], op(dst), cu(at.get()));
        at.set(at.get() + 1);
        dst
    };
    let d = |v: Option<ValueId>| v.unwrap();
    let minus5 = push(&mut b, 0, Some(TypeHint::Int32), &|v| Op::Const {
        dst: d(v),
        value: ConstValue::I32(-5),
    })
    .unwrap();
    let big = push(&mut b, 0, Some(TypeHint::Wide), &|v| Op::Const {
        dst: d(v),
        value: ConstValue::I64(1 << 40),
    })
    .unwrap();
    push(&mut b, 0, Some(TypeHint::Exact(string)), &|v| Op::Const {
        dst: d(v),
        value: ConstValue::String(hi),
    });
    push(&mut b, 0, Some(TypeHint::Ref), &|v| Op::Const {
        dst: d(v),
        value: ConstValue::Class(ints),
    });
    let handle_value = ConstValue::MethodHandle(MethodHandleId {
        dex: DexId(0),
        index: MethodHandleIdx(1),
    });
    let handle = push(&mut b, 0, Some(TypeHint::Ref), &|v| Op::Const {
        dst: d(v),
        value: handle_value,
    })
    .unwrap();
    push(&mut b, 0, Some(TypeHint::Ref), &|v| Op::Const {
        dst: d(v),
        value: ConstValue::MethodType(void_int),
    });
    push(&mut b, 0, Some(TypeHint::Prim(Prim::Int)), &|v| Op::Unary {
        dst: d(v),
        op: UnOp::NegInt,
        src: x,
    });
    push(&mut b, 0, Some(TypeHint::Prim(Prim::Long)), &|v| {
        Op::Unary {
            dst: d(v),
            op: UnOp::IntToLong,
            src: x,
        }
    });
    push(&mut b, 0, Some(TypeHint::Wide), &|v| Op::Binary {
        dst: d(v),
        op: BinOp::Div,
        kind: NumKind::Long,
        lhs: y,
        rhs: big,
    });
    push(&mut b, 0, Some(TypeHint::Prim(Prim::Int)), &|v| {
        Op::Compare {
            dst: d(v),
            op: CmpOp::CmpgDouble,
            lhs: y,
            rhs: big,
        }
    });
    push(&mut b, 0, Some(TypeHint::Prim(Prim::Boolean)), &|v| {
        Op::InstanceOf {
            dst: d(v),
            obj: text,
            ty: string,
        }
    });
    push(&mut b, 0, Some(TypeHint::Exact(chars)), &|v| {
        Op::CheckCast {
            dst: d(v),
            obj: text,
            ty: chars,
        }
    });
    b.set_term(blk[0], Terminator::Goto(blk[1]), Some(cu(0x1f)));

    at.set(0x20);
    let array = push(&mut b, 1, Some(TypeHint::Exact(ints)), &|v| Op::NewArray {
        dst: d(v),
        ty: ints,
        len: x,
    })
    .unwrap();
    let data = b.add_array_data(ArrayData {
        element_width: 2,
        data: vec![1, 0, 0xfe, 0xff],
    });
    push(&mut b, 1, None, &|_| Op::FillArrayData { array, data });
    push(&mut b, 1, Some(TypeHint::Prim(Prim::Int)), &|v| {
        Op::ArrayLength { dst: d(v), array }
    });
    let elem = push(&mut b, 1, Some(TypeHint::Int32), &|v| Op::ArrayGet {
        dst: d(v),
        kind: ElemKind::Int,
        array,
        index: minus5,
    })
    .unwrap();
    push(&mut b, 1, None, &|_| Op::ArrayPut {
        kind: ElemKind::Int,
        array,
        index: minus5,
        value: elem,
    });
    let elems = b.operands(&[x, minus5]);
    push(&mut b, 1, Some(TypeHint::Exact(ints)), &|v| {
        Op::FilledNewArray {
            dst: v,
            ty: ints,
            elems,
        }
    });
    let one = b.operands(&[x]);
    push(&mut b, 1, None, &|_| Op::FilledNewArray {
        dst: None,
        ty: ints,
        elems: one,
    });
    let fresh = push(&mut b, 1, Some(TypeHint::Exact(all)), &|v| {
        Op::NewInstance { dst: d(v), ty: all }
    })
    .unwrap();
    let wide = push(&mut b, 1, Some(TypeHint::Wide), &|v| Op::InstanceGet {
        dst: d(v),
        kind: ElemKind::Wide,
        obj: this,
        field: w,
    })
    .unwrap();
    push(&mut b, 1, None, &|_| Op::InstancePut {
        kind: ElemKind::Object,
        obj: this,
        field: s,
        value: text,
    });
    push(&mut b, 1, Some(TypeHint::Prim(Prim::Boolean)), &|v| {
        Op::StaticGet {
            dst: d(v),
            kind: ElemKind::Boolean,
            field: flag.into(),
        }
    });
    push(&mut b, 1, None, &|_| Op::StaticPut {
        kind: ElemKind::Short,
        field: short,
        value: minus5,
    });
    push(&mut b, 1, None, &|_| Op::MonitorEnter { obj: this });
    let args = b.operands(&[this, wide]);
    push(&mut b, 1, None, &|_| Op::Invoke {
        dst: None,
        kind: InvokeKind::Virtual,
        target: InvokeTarget::Method(f),
        args,
    });
    let args = b.operands(&[this, wide]);
    push(&mut b, 1, None, &|_| Op::Invoke {
        dst: None,
        kind: InvokeKind::Super,
        target: InvokeTarget::Method(f),
        args,
    });
    let args = b.operands(&[fresh]);
    push(&mut b, 1, None, &|_| Op::Invoke {
        dst: None,
        kind: InvokeKind::Direct,
        target: InvokeTarget::Method(init),
        args,
    });
    let args = b.operands(&[fresh]);
    push(&mut b, 1, None, &|_| Op::Invoke {
        dst: None,
        kind: InvokeKind::Interface,
        target: InvokeTarget::Method(iface),
        args,
    });
    let key = push(&mut b, 1, Some(TypeHint::Exact(int)), &|v| Op::Invoke {
        dst: v,
        kind: InvokeKind::Static,
        target: InvokeTarget::Method(g),
        args: Operands::EMPTY,
    })
    .unwrap();
    let args = b.operands(&[handle, x]);
    push(&mut b, 1, Some(TypeHint::Ref), &|v| Op::Invoke {
        dst: v,
        kind: InvokeKind::Polymorphic,
        target: InvokeTarget::Polymorphic {
            method: invoke,
            proto: call_proto,
        },
        args,
    });
    let args = b.operands(&[x]);
    let site = CallSiteId {
        dex: DexId(0),
        index: CallSiteIdx(2),
    };
    push(&mut b, 1, Some(TypeHint::Ref), &|v| Op::Invoke {
        dst: v,
        kind: InvokeKind::Custom,
        target: InvokeTarget::CallSite(site),
        args,
    });
    push(&mut b, 1, None, &|_| Op::MonitorExit { obj: this });
    let cases = vec![
        SwitchCase {
            key: 1,
            target: blk[2],
        },
        SwitchCase {
            key: 4,
            target: blk[3],
        },
    ];
    let table = b.add_switch_table(SwitchTable { cases });
    b.set_term(
        blk[1],
        Terminator::Switch {
            key,
            table,
            default: blk[4],
        },
        Some(cu(0x3d)),
    );
    assert!(b.add_catch(blk[1], Some(arith), blk[5]));
    assert!(b.add_catch(blk[1], None, blk[6]));

    let ifz = Terminator::If {
        cond: Cond::Lt,
        lhs: key,
        rhs: None,
        then_: blk[4],
        else_: blk[3],
    };
    b.set_term(blk[2], ifz, Some(cu(0x44)));
    let both = Terminator::If {
        cond: Cond::Ne,
        lhs: key,
        rhs: Some(minus5),
        then_: blk[4],
        else_: blk[4],
    };
    b.set_term(blk[3], both, Some(cu(0x48)));
    let merged = b.new_value(TypeHint::Int32);
    let phi = b.push_inst(
        blk[4],
        Op::Phi {
            dst: merged,
            args: Operands::EMPTY,
        },
        cu(0x4c),
    );
    b.set_term(blk[4], Terminator::Return(None), Some(cu(0x4c)));
    let caught = b.new_value(TypeHint::Exact(arith));
    b.push_inst(blk[5], Op::Exception { dst: caught }, cu(0x50));
    b.set_term(blk[5], Terminator::Throw(caught), Some(cu(0x51)));
    let any = b.new_value(TypeHint::Exact(throwable));
    b.push_inst(blk[6], Op::Exception { dst: any }, cu(0x54));
    b.set_term(blk[6], Terminator::Goto(blk[4]), None);
    let preds = b.preds(blk[4]).len();
    assert_eq!(preds, 5, "B1 default, B2 iftrue, B3 twice, B6");
    b.set_phi_args(phi, &[minus5, minus5, x, x, x]);
    // Recorded out of order; finish sorts them by local.
    b.bind_local(LocalRangeId(1), minus5, cu(2));
    b.bind_local(LocalRangeId(1), x, cu(0x20));
    b.bind_local(LocalRangeId(0), this, cu(0));
    b.set_locals_ended(1);
    b.finish().unwrap()
}

#[test]
fn every_operation_prints() {
    let mut names = NameTable::new();
    let ir = every_op(&mut names);
    verify(&ir).unwrap();
    dexrs_ir::verify_with(&ir, &names).unwrap();
    let text = print(&ir, &names);
    golden("every_op", &text);
    for needle in [
        "const string \"hi\\n\\\"there\\\"\\t\\\\ \\u001b\"",
        "const method-handle method_handle@1 in dex#0",
        "invoke.custom call_site@2 in dex#0 {v1}",
        "invoke.polymorphic Ljava/lang/invoke/MethodHandle;->invoke([Ljava/lang/Object;)Ljava/lang/Object;, (I)Ljava/lang/Object; {v8, v1}",
        "if ltz v",
        "if ne v",
        "preds: B1(default) B2(iftrue) B3(iftrue) B3(iffalse) B6(fallthrough):",
        "  catch <any> -> B6",
        "data ad0 width=2 count=2: 0x0001 0xfffe",
        "try @0020..@0040: Ljava/lang/ArithmeticException; @0050, <any> @0054",
        "local l1 r5 @0002..@0040 \"count\" I sig \"TT;\"",
        "local l0 r4 @0000..@0060 this Lp/All;",
        "local l2 r6 @0004..@0006 <anonymous> -",
        "bind l0 this v0 @0000\nbind l1 \"count\" v4 @0002\nbind l1 \"count\" v1 @0020\n",
        "\nlocals ended early: 1\n",
    ] {
        assert!(text.contains(needle), "missing {needle:?} in\n{text}");
    }
}

#[test]
fn printing_appends_to_a_buffer_without_reallocating_it() {
    let mut names = NameTable::new();
    let ir = every_op(&mut names);
    let text = print(&ir, &names);
    // Into a buffer with room for the listing: the text, written in place.
    let mut buf = String::with_capacity(text.len());
    let (ptr, cap) = (buf.as_ptr(), buf.capacity());
    print_to(&ir, &names, &mut buf);
    assert_eq!(buf, text);
    assert_eq!(
        (buf.as_ptr(), buf.capacity()),
        (ptr, cap),
        "the buffer was reallocated"
    );
    // Reused for a second method after clearing, and appended to.
    buf.clear();
    buf.push_str("# ");
    print_to(&ir, &NameTable::new(), &mut buf);
    assert_eq!(
        buf.strip_prefix("# "),
        Some(print(&ir, &NameTable::new()).as_str())
    );
}

#[test]
fn hostile_names_print_on_one_line_in_logical_order() {
    // A class name with U+061C ARABIC LETTER MARK and a string with the other format
    // characters the CLI escapes.
    let mut names = NameTable::new();
    let m = names.add_method("Lp/B\u{61c}C;", "m", "V", &[]);
    let class = names.add_type("Lp/B\u{61c}C;");
    let s = names.add_string("a\u{61c}b\u{2060}c\u{206a}d\u{ad}e");
    let meta = MethodMeta {
        registers: 2,
        units: 4,
        ..MethodMeta::default()
    };
    let mut b = IrBuilder::new(m, meta);
    let entry = b.new_block(CodeUnit(0));
    let o = b.new_value(TypeHint::Exact(class));
    b.push_inst(entry, Op::NewInstance { dst: o, ty: class }, CodeUnit(0));
    let t = b.new_value(TypeHint::Ref);
    b.push_inst(
        entry,
        Op::Const {
            dst: t,
            value: ConstValue::String(s),
        },
        CodeUnit(2),
    );
    b.set_term(entry, Terminator::Return(None), Some(CodeUnit(3)));
    let ir = b.finish().unwrap();
    let text = print(&ir, &names);
    assert!(
        text.chars().all(|c| c == '\n'
            || !c.is_control() && !matches!(c, '\u{61c}' | '\u{2060}' | '\u{206a}' | '\u{ad}')),
        "{text}"
    );
    assert!(text.contains("new-instance Lp/B\\u061cC;"), "{text}");
    assert!(
        text.contains(r#"const string "a\u061cb\u2060c\u206ad\u00ade""#),
        "{text}"
    );
    assert_eq!(text.lines().count(), 5, "{text}");
}

#[test]
fn missing_symbols_print_by_id() {
    let mut names = NameTable::new();
    let ir = every_op(&mut names);
    let text = print(&ir, &NameTable::new());
    golden("every_op_without_names", &text);
    assert!(text.starts_with("method <method#0>  regs=9"));
    assert!(text.contains("<type#"), "{text}");
    assert!(text.contains("<field#"), "{text}");
    assert!(text.contains("<string#"), "{text}");
    assert!(text.contains("<proto#"), "{text}");
}

#[test]
fn malformed_methods_print_without_panicking() {
    let mut names = NameTable::new();
    let mut ir = every_op(&mut names);
    ir.blocks[1].insts.push(InstId(999));
    ir.insts[0].op = Op::Const {
        dst: ValueId(500),
        value: ConstValue::I32(0),
    };
    for inst in &mut ir.insts {
        if let Op::Phi { args, .. } = &mut inst.op {
            *args = Operands { start: 0, len: 7 };
        }
    }
    if let Terminator::Switch { table, .. } = &mut ir.blocks[1].term {
        *table = SwitchId(42);
    }
    ir.array_data[0].element_width = 0;
    ir.entry = BlockId(77);
    ir.local_bindings.push(dexrs_ir::LocalBinding {
        local: LocalRangeId(9),
        value: ValueId(600),
        at: cu(3),
    });
    let text = print(&ir, &names);
    golden("malformed", &text);
    assert!(text.contains("\nbind l9 ? v600 @0003\n"));
    assert!(text.contains("<missing i999>"));
    assert!(text.contains("<no value>"));
    assert!(text.contains("?: v"));
    assert!(text.contains("sw42 [<missing>]"));
    assert!(text.lines().next().unwrap().ends_with("entry=B77"));
    assert!(
        text.lines().nth(1).unwrap().starts_with("  v0 = param 0"),
        "params follow the header without an entry block"
    );
}
