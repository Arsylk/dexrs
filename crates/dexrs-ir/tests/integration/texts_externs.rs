//! The deobfuscation stage's tables (`docs/IR.md` §1, §4 rule 9, §5): `Text` constants and
//! `Extern` calls built by hand, verified, printed and read back through
//! `MethodIr::const_string`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "tests assert on methods they built themselves"
)]

use dexrs_ast::{JString, Literal};
use dexrs_insn::CodeUnit;
use dexrs_ir::{
    ConstValue, ExternId, ExternMethod, Invariant, InvokeKind, InvokeTarget, IrBuilder, MethodIr,
    MethodMeta, Op, Terminator, TextId, TypeHint, VerifyError, print, verify, verify_with,
};
use dexrs_model::{Symbols, TypeId};

/// What a hand-built cleaned method names.
struct World {
    symbols: Symbols,
    string: TypeId,
    builder: TypeId,
}

impl World {
    fn new() -> Self {
        let mut symbols = Symbols::new();
        let string = symbols.intern_type("Ljava/lang/String;").unwrap();
        let builder = symbols.intern_type("Ljava/lang/StringBuilder;").unwrap();
        symbols.intern_type("I").unwrap();
        Self {
            symbols,
            string,
            builder,
        }
    }

    /// `static String m(StringBuilder sb)`.
    fn method(&mut self) -> dexrs_model::MethodId {
        let s = &mut self.symbols;
        let class = s.intern_type("Lp/C;").unwrap();
        let name = s.intern_string("m").unwrap();
        let proto = s.intern_proto(self.string, &[self.builder]).unwrap();
        s.intern_method(class, name, proto).unwrap()
    }
}

/// The parts of a cleaned method a test changes before finishing it.
struct Parts {
    text: Vec<u16>,
    text_hint: Option<TypeHint>,
    text_id: Option<TextId>,
    extern_desc: &'static str,
    extern_kind: InvokeKind,
    extern_id: Option<ExternId>,
    extern_class: Option<TypeId>,
    extern_name: &'static str,
    extra_arg: bool,
}

impl Default for Parts {
    fn default() -> Self {
        Self {
            text: "a\"b\\c\nd\u{1}"
                .encode_utf16()
                .chain([0xD800, 0x41])
                .collect(),
            text_hint: None,
            text_id: None,
            extern_desc: "(I)V",
            extern_kind: InvokeKind::Virtual,
            extern_id: None,
            extern_class: None,
            extern_name: "setLength",
            extra_arg: false,
        }
    }
}

/// `sb.setLength(0); return "<text>";` with `setLength` an extern of `StringBuilder` (the
/// release-17 class set declares it on `AbstractStringBuilder`, `docs/DEOBF.md` §2.1).
fn cleaned(w: &mut World, p: &Parts) -> MethodIr {
    let method = w.method();
    let meta = MethodMeta {
        registers: 3,
        ins: 1,
        outs: 2,
        units: 8,
        ..MethodMeta::default()
    };
    let mut b = IrBuilder::new(method, meta);
    let entry = b.new_block(CodeUnit(0));
    let sb = b.new_param(TypeHint::Exact(w.builder));
    let zero = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Const {
            dst: zero,
            value: ConstValue::I32(0),
        },
        CodeUnit(0),
    );
    let ext = b.add_extern(ExternMethod {
        class: p.extern_class.unwrap_or(w.builder),
        name: p.extern_name.into(),
        descriptor: p.extern_desc.into(),
    });
    let mut list = vec![sb, zero];
    if p.extra_arg {
        list.push(zero);
    }
    let args = b.operands(&list);
    b.push_inst(
        entry,
        Op::Invoke {
            dst: None,
            kind: p.extern_kind,
            target: InvokeTarget::Extern(p.extern_id.unwrap_or(ext)),
            args,
        },
        CodeUnit(1),
    );
    let text = b.add_text(p.text.clone());
    let s = b.new_value(p.text_hint.unwrap_or(TypeHint::Exact(w.string)));
    b.push_inst(
        entry,
        Op::Const {
            dst: s,
            value: ConstValue::Text(p.text_id.unwrap_or(text)),
        },
        CodeUnit(4),
    );
    b.set_term(entry, Terminator::Return(Some(s)), Some(CodeUnit(7)));
    b.finish().unwrap()
}

#[test]
fn a_cleaned_method_verifies_and_prints_its_texts_and_externs() {
    let mut w = World::new();
    let ir = cleaned(&mut w, &Parts::default());
    verify(&ir).unwrap();
    verify_with(&ir, &w.symbols).unwrap();
    assert_eq!(ir.texts.len(), 1);
    assert_eq!(ir.externs.len(), 1);
    assert_eq!(
        print(&ir, &w.symbols),
        "method Lp/C;->m(Ljava/lang/StringBuilder;)Ljava/lang/String;  regs=3 ins=1 outs=2 \
         units=8\n\
         B0 @0000:\n  \
           v0 = param 0            ; Ljava/lang/StringBuilder;\n  \
           v1 = const i32 0        @0000  ; int32\n  \
           invoke.virtual extern Ljava/lang/StringBuilder;->setLength(I)V {v0, v1}   @0001\n  \
           v2 = const text \"a\\\"b\\\\c\\nd\\u0001\\ud800A\"   @0004  ; Ljava/lang/String;\n  \
           return v2               @0007\n"
    );
}

#[test]
fn texts_print_with_the_escapes_of_java_strings() {
    let samples: [&[u16]; 6] = [
        &[0x61, 0x22, 0x5C, 0x0A, 0x0D, 0x09, 0x08, 0x0C],
        &[0xD800],
        &[0xDC00, 0x62],
        &[0xD83D, 0xDE00],
        &[0x7F, 0x9F, 0xA0, 0xE9, 0xE000, 0xFFFF, 0x2028],
        &[0x27, 0x24, 0x20],
    ];
    for units in samples {
        let mut w = World::new();
        let ir = cleaned(
            &mut w,
            &Parts {
                text: units.to_vec(),
                ..Parts::default()
            },
        );
        let listing = print(&ir, &w.symbols);
        let java = Literal::Str(JString::from_utf16(units.to_vec())).to_java();
        assert!(
            listing.contains(&format!("const text {java}   ")),
            "{units:x?}: {java} not in\n{listing}"
        );
    }
}

#[test]
fn const_string_reads_pool_strings_and_texts_alike() {
    let mut w = World::new();
    let method = w.method();
    let units: Vec<u16> = "h\u{e9}".encode_utf16().chain([0xDBFF]).collect();
    // The pool holds the same characters in Modified UTF-8 (a lone surrogate as three
    // bytes).
    let pooled = w
        .symbols
        .intern_mutf8(&[b'h', 0xC3, 0xA9, 0xED, 0xAF, 0xBF])
        .unwrap();
    let meta = MethodMeta {
        registers: 2,
        units: 6,
        ..MethodMeta::default()
    };
    let mut b = IrBuilder::new(method, meta);
    let entry = b.new_block(CodeUnit(0));
    b.new_param(TypeHint::Exact(w.builder));
    let pool_value = b.new_value(TypeHint::Exact(w.string));
    b.push_inst(
        entry,
        Op::Const {
            dst: pool_value,
            value: ConstValue::String(pooled),
        },
        CodeUnit(0),
    );
    let text = b.add_text(units.clone());
    let text_value = b.new_value(TypeHint::Exact(w.string));
    b.push_inst(
        entry,
        Op::Const {
            dst: text_value,
            value: ConstValue::Text(text),
        },
        CodeUnit(2),
    );
    let int = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Const {
            dst: int,
            value: ConstValue::I32(3),
        },
        CodeUnit(4),
    );
    b.set_term(
        entry,
        Terminator::Return(Some(text_value)),
        Some(CodeUnit(5)),
    );
    let ir = b.finish().unwrap();
    let a = ir.const_string(&w.symbols, pool_value).unwrap();
    let t = ir.const_string(&w.symbols, text_value).unwrap();
    assert_eq!(&*a, &units[..]);
    assert_eq!(&*t, &units[..]);
    assert_eq!(ir.const_string(&w.symbols, int), None);
    assert_eq!(ir.const_string(&w.symbols, ir.params[0]), None);
    assert_eq!(
        ir.const_string(&w.symbols, dexrs_ir::ValueId(999)),
        None,
        "an id the method does not hold"
    );
}

fn broken(p: &Parts, with_symbols: bool) -> VerifyError {
    let mut w = World::new();
    let ir = cleaned(&mut w, p);
    let err = if with_symbols {
        verify(&ir).unwrap();
        verify_with(&ir, &w.symbols).unwrap_err()
    } else {
        verify(&ir).unwrap_err()
    };
    let _ = err.to_string();
    err
}

#[test]
fn rule_9_checks_the_indices_without_symbols() {
    let e = broken(
        &Parts {
            text_id: Some(TextId(5)),
            ..Parts::default()
        },
        false,
    );
    assert!(
        matches!(
            e,
            VerifyError::TextOutOfRange {
                text: TextId(5),
                texts: 1,
                ..
            }
        ),
        "{e:?}"
    );
    assert_eq!(e.invariant(), Invariant::Tables);
    assert_eq!(e.invariant().number(), Some(9));
    assert!(e.block().is_some() && e.inst().is_some());
    let e = broken(
        &Parts {
            extern_id: Some(ExternId(3)),
            ..Parts::default()
        },
        false,
    );
    assert!(
        matches!(
            e,
            VerifyError::ExternOutOfRange {
                id: ExternId(3),
                externs: 1,
                ..
            }
        ),
        "{e:?}"
    );
    assert_eq!(e.invariant(), Invariant::Tables);
    for kind in [InvokeKind::Custom, InvokeKind::Polymorphic] {
        let e = broken(
            &Parts {
                extern_kind: kind,
                ..Parts::default()
            },
            false,
        );
        assert!(
            matches!(e, VerifyError::InvokeTargetMismatch { .. }),
            "{kind:?}: {e:?}"
        );
    }
}

#[test]
fn rule_9_checks_the_entries_and_hints_with_symbols() {
    for (desc, what) in [
        ("(I", "malformed descriptor"),
        ("(V)V", "malformed descriptor"),
    ] {
        let e = broken(
            &Parts {
                extern_desc: desc,
                ..Parts::default()
            },
            true,
        );
        assert_eq!(
            e,
            VerifyError::BadExtern {
                id: ExternId(0),
                what
            },
            "{desc}"
        );
        assert_eq!(e.invariant(), Invariant::Tables);
    }
    let mut w = World::new();
    let int = w.symbols.intern_type("I").unwrap();
    let ir = cleaned(
        &mut w,
        &Parts {
            extern_class: Some(int),
            ..Parts::default()
        },
    );
    assert_eq!(
        verify_with(&ir, &w.symbols),
        Err(VerifyError::BadExtern {
            id: ExternId(0),
            what: "class is not a class type",
        })
    );
    let e = broken(
        &Parts {
            extern_class: Some(TypeId(9999)),
            ..Parts::default()
        },
        true,
    );
    assert_eq!(
        e,
        VerifyError::UnknownSymbol {
            what: "type",
            id: 9999
        }
    );
    let e = broken(
        &Parts {
            extern_name: "",
            ..Parts::default()
        },
        true,
    );
    assert_eq!(
        e,
        VerifyError::BadExtern {
            id: ExternId(0),
            what: "empty name",
        }
    );
    for hint in [TypeHint::Int32, TypeHint::Null, TypeHint::Exact(TypeId(1))] {
        let e = broken(
            &Parts {
                text_hint: Some(hint),
                ..Parts::default()
            },
            true,
        );
        assert!(
            matches!(e, VerifyError::TextHint { found, .. } if found == hint),
            "{e:?}"
        );
        assert_eq!(e.invariant(), Invariant::Tables);
        assert!(e.value().is_some());
    }
    // `Ref` is what a const-string gets when the program does not intern String.
    let mut w = World::new();
    let ir = cleaned(
        &mut w,
        &Parts {
            text_hint: Some(TypeHint::Ref),
            ..Parts::default()
        },
    );
    verify_with(&ir, &w.symbols).unwrap();
}

#[test]
fn extern_calls_are_checked_against_their_descriptor() {
    let e = broken(
        &Parts {
            extra_arg: true,
            ..Parts::default()
        },
        true,
    );
    assert!(
        matches!(
            e,
            VerifyError::InvokeArgCount {
                args: 3,
                expected: 2,
                ..
            }
        ),
        "{e:?}"
    );
    // A static call takes no receiver: the builder's two operands are one too many.
    let e = broken(
        &Parts {
            extern_kind: InvokeKind::Static,
            ..Parts::default()
        },
        true,
    );
    assert!(
        matches!(
            e,
            VerifyError::InvokeArgCount {
                args: 2,
                expected: 1,
                ..
            }
        ),
        "{e:?}"
    );
    // The int argument where the descriptor takes a long.
    let e = broken(
        &Parts {
            extern_desc: "(J)V",
            ..Parts::default()
        },
        true,
    );
    assert!(
        matches!(
            e,
            VerifyError::WidthMismatch {
                role: "arg",
                index: Some(1),
                ..
            }
        ),
        "{e:?}"
    );
}

#[test]
fn a_result_of_a_void_extern_is_refused() {
    let mut w = World::new();
    let method = w.method();
    let meta = MethodMeta {
        registers: 2,
        ins: 1,
        outs: 1,
        units: 4,
        ..MethodMeta::default()
    };
    let mut b = IrBuilder::new(method, meta);
    let entry = b.new_block(CodeUnit(0));
    let sb = b.new_param(TypeHint::Exact(w.builder));
    let ext = b.add_extern(ExternMethod {
        class: w.builder,
        name: "trimToSize".into(),
        descriptor: "()V".into(),
    });
    let r = b.new_value(TypeHint::Exact(w.string));
    let args = b.operands(&[sb]);
    b.push_inst(
        entry,
        Op::Invoke {
            dst: Some(r),
            kind: InvokeKind::Virtual,
            target: InvokeTarget::Extern(ext),
            args,
        },
        CodeUnit(0),
    );
    b.set_term(entry, Terminator::Return(Some(r)), Some(CodeUnit(3)));
    let ir = b.finish().unwrap();
    verify(&ir).unwrap();
    assert!(matches!(
        verify_with(&ir, &w.symbols),
        Err(VerifyError::ResultOfVoid { .. })
    ));
}

#[test]
fn a_lifted_method_has_empty_tables() {
    let mut w = World::new();
    let method = w.method();
    let meta = MethodMeta {
        registers: 1,
        ins: 1,
        units: 2,
        ..MethodMeta::default()
    };
    let mut b = IrBuilder::new(method, meta);
    let entry = b.new_block(CodeUnit(0));
    let sb = b.new_param(TypeHint::Exact(w.builder));
    b.set_term(entry, Terminator::Throw(sb), Some(CodeUnit(0)));
    let ir = b.finish().unwrap();
    assert!(ir.texts.is_empty() && ir.externs.is_empty());
    assert_eq!(ir.text(TextId(0)), None);
    assert_eq!(ir.extern_method(ExternId(0)), None);
}
