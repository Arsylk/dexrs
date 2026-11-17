//! The deobfuscation stage's extern static fields (`docs/IR.md` §1, §4 rule 9, §5): a
//! `StaticGet` of a framework field without a `FieldId`, built by hand, verified and printed;
//! each malformed variant fails with its own error.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "tests assert on methods they built themselves"
)]

use dexrs_insn::CodeUnit;
use dexrs_ir::{
    ElemKind, ExternField, ExternFieldId, FieldTarget, Invariant, IrBuilder, MethodIr, MethodMeta,
    Op, Terminator, TypeHint, VerifyError, print, verify, verify_with,
};
use dexrs_model::{Symbols, TypeId};

/// What the hand-built method names.
struct World {
    symbols: Symbols,
    context: TypeId,
    int: TypeId,
}

impl World {
    fn new() -> Self {
        let mut symbols = Symbols::new();
        let context = symbols.intern_type("Ljava/math/MathContext;").unwrap();
        let int = symbols.intern_type("I").unwrap();
        Self {
            symbols,
            context,
            int,
        }
    }

    /// `static MathContext m()`.
    fn method(&mut self) -> dexrs_model::MethodId {
        let s = &mut self.symbols;
        let class = s.intern_type("Lp/C;").unwrap();
        let name = s.intern_string("m").unwrap();
        let proto = s.intern_proto(self.context, &[]).unwrap();
        s.intern_method(class, name, proto).unwrap()
    }
}

/// The parts of the read a test changes.
struct Parts {
    class: Option<TypeId>,
    name: &'static str,
    descriptor: &'static str,
    kind: ElemKind,
    id: Option<ExternFieldId>,
}

impl Default for Parts {
    fn default() -> Self {
        Self {
            class: None,
            name: "DECIMAL64",
            descriptor: "Ljava/math/MathContext;",
            kind: ElemKind::Object,
            id: None,
        }
    }
}

/// `return MathContext.DECIMAL64;` with the field an extern of `MathContext`.
fn cleaned(w: &mut World, p: &Parts) -> MethodIr {
    let method = w.method();
    let meta = MethodMeta {
        registers: 1,
        units: 3,
        ..MethodMeta::default()
    };
    let mut b = IrBuilder::new(method, meta);
    let entry = b.new_block(CodeUnit(0));
    let id = b.add_extern_field(ExternField {
        class: p.class.unwrap_or(w.context),
        name: p.name.into(),
        descriptor: p.descriptor.into(),
    });
    let hint = if p.kind == ElemKind::Wide {
        TypeHint::Wide
    } else {
        TypeHint::Exact(w.context)
    };
    let dst = b.new_value(hint);
    b.push_inst(
        entry,
        Op::StaticGet {
            dst,
            kind: p.kind,
            field: FieldTarget::Extern(p.id.unwrap_or(id)),
        },
        CodeUnit(0),
    );
    b.set_term(entry, Terminator::Return(Some(dst)), Some(CodeUnit(2)));
    b.finish().unwrap()
}

#[test]
fn an_extern_field_read_verifies_and_prints() {
    let mut w = World::new();
    let ir = cleaned(&mut w, &Parts::default());
    verify(&ir).unwrap();
    verify_with(&ir, &w.symbols).unwrap();
    assert_eq!(ir.extern_fields.len(), 1);
    assert!(ir.externs.is_empty() && ir.texts.is_empty());
    let field = ir.extern_field(ExternFieldId(0)).unwrap();
    assert_eq!(&*field.name, "DECIMAL64");
    assert!(field.descriptor_is_well_formed());
    assert_eq!(ir.extern_field(ExternFieldId(1)), None);
    assert_eq!(
        print(&ir, &w.symbols),
        "method Lp/C;->m()Ljava/math/MathContext;  regs=1 ins=0 outs=0 units=3\n\
         B0 @0000:\n  \
           v0 = sget.object extern Ljava/math/MathContext;->DECIMAL64:Ljava/math/MathContext;   \
         @0000  ; Ljava/math/MathContext;\n  \
           return v0               @0002\n"
    );
}

#[test]
fn an_extern_field_id_outside_the_table_is_a_structure_error() {
    let mut w = World::new();
    let ir = cleaned(
        &mut w,
        &Parts {
            id: Some(ExternFieldId(3)),
            ..Parts::default()
        },
    );
    let err = verify(&ir).unwrap_err();
    assert!(
        matches!(
            err,
            VerifyError::ExternFieldOutOfRange {
                id: ExternFieldId(3),
                fields: 1,
                ..
            }
        ),
        "{err}"
    );
    assert_eq!(err.invariant(), Invariant::Tables);
    assert!(err.inst().is_some() && err.block().is_some());
    assert!(err.to_string().contains("xf3"), "{err}");
    // The listing still prints, naming the missing entry.
    assert!(print(&ir, &w.symbols).contains("sget.object extern <xf3>"));
}

#[test]
fn malformed_extern_fields_fail_with_symbols() {
    let mut w = World::new();
    let int = w.int;
    for (parts, what) in [
        (
            Parts {
                class: Some(int),
                ..Parts::default()
            },
            "class is not a class type",
        ),
        (
            Parts {
                name: "",
                ..Parts::default()
            },
            "empty name",
        ),
        (
            Parts {
                descriptor: "Ljava/math/MathContext",
                ..Parts::default()
            },
            "malformed descriptor",
        ),
        (
            Parts {
                descriptor: "V",
                ..Parts::default()
            },
            "malformed descriptor",
        ),
    ] {
        let ir = cleaned(&mut w, &parts);
        // Without symbols the entry is not looked into.
        verify(&ir).unwrap();
        let err = verify_with(&ir, &w.symbols).unwrap_err();
        match err {
            VerifyError::BadExternField { id, what: found } => {
                assert_eq!(id, ExternFieldId(0));
                assert_eq!(found, what);
            }
            other => panic!("{what}: {other}"),
        }
        assert_eq!(err.invariant(), Invariant::Tables);
    }
}

#[test]
fn an_extern_field_read_takes_the_width_of_its_descriptor() {
    let mut w = World::new();
    let ir = cleaned(
        &mut w,
        &Parts {
            kind: ElemKind::Wide,
            ..Parts::default()
        },
    );
    let err = verify_with(&ir, &w.symbols).unwrap_err();
    assert!(
        matches!(
            err,
            VerifyError::ExternFieldKindMismatch {
                id: ExternFieldId(0),
                kind: ElemKind::Wide,
                ..
            }
        ),
        "{err}"
    );
    assert_eq!(err.invariant(), Invariant::Widths);
    // A `long` field takes the wide kind: the read itself verifies (only the method's
    // `MathContext` result does not fit the `long` it returns).
    let ir = cleaned(
        &mut w,
        &Parts {
            descriptor: "J",
            kind: ElemKind::Wide,
            ..Parts::default()
        },
    );
    let err = verify_with(&ir, &w.symbols).unwrap_err();
    assert!(
        matches!(
            err,
            VerifyError::WidthMismatch {
                role: "returned",
                ..
            }
        ),
        "{err}"
    );
}
