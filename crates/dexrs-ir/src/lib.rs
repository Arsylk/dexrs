//! The SSA intermediate representation of dex-rs: definitions, the builder the lifter
//! uses, dominators, loops, the invariant checker and the canonical printer.
//!
//! The contract is `docs/IR.md`. One [`MethodIr`] carries a method from the lifter to the
//! printers: [`Block`]s with ordered [`Inst`]s, a [`Terminator`] and explicit edges both
//! ways, [`Value`]s defined exactly once, and operand lists in one pool, all addressed by
//! the dense ids of [`ids`]. There are no pointers and nothing per instruction is boxed.
//! Program-wide symbols (types, fields, methods, strings) are the ids of `dexrs-model`.
//!
//! - [`IrBuilder`] constructs a method in one forward pass, as Braun et al.'s on-the-fly
//!   SSA construction needs: phis placed whenever they are created, their arguments
//!   given once a block is sealed, trivial phis forwarded, and a final
//!   [`finish`](IrBuilder::finish) that compacts the arena and derives the edges.
//! - [`DomTree`] (the dominator tree, by Lengauer and Tarjan's algorithm) and [`Loops`]
//!   (natural loops with their bodies, exits and nesting) are side tables over the
//!   control-flow graph, exception edges included.
//! - [`verify()`] checks every invariant of `docs/IR.md` §4 and reports the first broken
//!   one as a [`VerifyError`] that names the block, instruction and value;
//!   [`verify_with`] adds the checks that need prototypes and field types.
//! - [`print()`] renders the canonical text of §5 through a [`SymbolNames`] table, which
//!   [`dexrs_model::Symbols`] implements; [`print_to`] appends it to a buffer.
//! - [`LocalBinding`]s tie the debug info's local variables to the values they hold
//!   (§6), and [`Fuel`] is the work budget every stage of a method runs under (§7).
//! - [`MethodIr::texts`], [`MethodIr::externs`] and [`MethodIr::extern_fields`] hold what
//!   only the deobfuscation stage creates (`docs/DEOBF.md` §2.1): strings the program's
//!   pool does not hold ([`ConstValue::Text`]), framework methods without a `MethodId`
//!   ([`InvokeTarget::Extern`], [`ExternMethod`]) and framework static fields without a
//!   `FieldId` ([`FieldTarget::Extern`], [`ExternField`]). A lifted method has all three empty;
//!   [`MethodIr::const_string`] reads a pool string and a text alike.
//!
//! Building, the side tables and the verifier take time and space near-linear in the size
//! of the method, whatever its shape: long try ranges, many catch types per block, deeply
//! nested loops and wide switches included.
//!
//! # Errors
//!
//! [`Error`] is the crate's error, with its [`Result`] alias. [`verify()`] and
//! [`verify_with`] return a [`VerifyError`] instead, so that a caller can match on the
//! broken invariant; `?` converts it into [`Error::Verify`].
//!
//! # Example
//!
//! ```
//! use dexrs_insn::CodeUnit;
//! use dexrs_ir::{IrBuilder, MethodMeta, NameTable, Op, ConstValue, Terminator, TypeHint};
//!
//! let mut names = NameTable::new();
//! let method = names.add_method("Lcom/x/Y;", "one", "I", &[]);
//! let meta = MethodMeta { registers: 1, units: 2, ..MethodMeta::default() };
//! let mut b = IrBuilder::new(method, meta);
//! let entry = b.new_block(CodeUnit(0));
//! let one = b.new_value(TypeHint::Int32);
//! b.push_inst(entry, Op::Const { dst: one, value: ConstValue::I32(1) }, CodeUnit(0));
//! b.set_term(entry, Terminator::Return(Some(one)), Some(CodeUnit(1)));
//! let ir = b.finish()?;
//! dexrs_ir::verify_with(&ir, &names)?;
//! assert_eq!(
//!     dexrs_ir::print(&ir, &names),
//!     "method Lcom/x/Y;->one()I  regs=1 ins=0 outs=0 units=2\n\
//!      B0 @0000:\n  \
//!        v0 = const i32 1        @0000  ; int32\n  \
//!        return v0               @0001\n"
//! );
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![forbid(unsafe_code)]
// Tests assert on inputs they built themselves, so unwrap, indexing and panic are the intended
// failure mode there. The lints stay on for the library build, which --all-targets also runs.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

mod block;
mod builder;
mod dom;
mod error;
mod fuel;
pub mod ids;
mod loops;
mod meta;
mod method;
mod names;
mod op;
mod print;
mod value;
mod verify;
mod work;

pub use block::{Block, Catch, Cond, EdgeKind, Pred, Succ, Terminator, derive_succs};
pub use builder::{IrBuilder, Remap};
pub use dom::DomTree;
pub use error::{Error, Result};
pub use fuel::{Fuel, FuelExhausted};
pub use ids::{
    ArrayDataId, BlockId, CallSiteId, ExternFieldId, ExternId, InstId, LocalRangeId, LoopId,
    MethodHandleId, SwitchId, TextId, ValueId,
};
pub use loops::{BlockSet, CfgEdge, Loops};
pub use meta::{LineEntry, LocalRange, MethodMeta, TryHandler, TryRange, VarName};
pub use method::{LocalBinding, MethodIr};
pub use names::{NameTable, SymbolNames};
pub use op::{
    ArrayData, BinOp, CmpOp, ConstValue, ElemKind, ExternField, ExternMethod, FieldTarget, Inst,
    InvokeKind, InvokeTarget, NumKind, Op, Operands, SwitchCase, SwitchTable, UnOp,
    split_method_descriptor,
};
pub use print::{print, print_to};
pub use value::{Def, RegWidth, TypeHint, Value};
pub use verify::{Invariant, VerifyError, verify, verify_with};
