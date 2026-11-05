//! The error type of the crate.

use core::fmt;

use crate::ids::{BlockId, InstId, LocalRangeId, SwitchId, ValueId};
use crate::op::Operands;
use crate::value::Def;
use crate::verify::VerifyError;

/// The error of `dexrs-ir`: a misuse of [`IrBuilder`](crate::IrBuilder), reported by
/// [`finish`](crate::IrBuilder::finish), or a broken invariant, which
/// [`verify`](crate::verify()) reports as the [`VerifyError`] that [`Verify`](Self::Verify)
/// carries.
///
/// The builder never panics. A call it cannot carry out records the first such error and
/// is otherwise ignored, so the lifter checks once, when it finishes the method. Every
/// builder variant names the call and the ids involved. Mistakes the builder can
/// represent, such as an `Exception` in a block no catch edge enters, are left to
/// [`verify`](crate::verify()) instead.
///
/// [`verify`](crate::verify()) returns its [`VerifyError`] itself rather than this type, so
/// that a caller can match on the broken invariant directly; that is the one place where
/// the crate has a second public error type. `From<VerifyError>` makes `?` carry it into
/// a [`Result`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Error {
    /// [`finish`](crate::IrBuilder::finish) was called before any block was created.
    NoBlocks,
    /// A call named a block the builder did not create.
    UnknownBlock {
        /// The builder method that was called.
        call: &'static str,
        /// The block.
        block: BlockId,
    },
    /// A call named an instruction the builder did not create.
    UnknownInst {
        /// The builder method that was called.
        call: &'static str,
        /// The instruction.
        inst: InstId,
    },
    /// A call named a value the builder did not create.
    UnknownValue {
        /// The builder method that was called.
        call: &'static str,
        /// The value.
        value: ValueId,
    },
    /// A call named a local variable range the method's debug info does not have.
    UnknownLocal {
        /// The builder method that was called.
        call: &'static str,
        /// The local.
        local: LocalRangeId,
    },
    /// A switch terminator named a table the builder does not hold.
    UnknownSwitch {
        /// The block whose terminator names it.
        block: BlockId,
        /// The table.
        table: SwitchId,
    },
    /// [`push_inst`](crate::IrBuilder::push_inst) was given a destination that already
    /// has a definition.
    ValueDefinedTwice {
        /// The value.
        value: ValueId,
        /// Its existing definition.
        first: Def,
        /// The instruction that would have defined it again.
        inst: InstId,
    },
    /// A call that needs a phi was given another instruction.
    NotAPhi {
        /// The builder method that was called.
        call: &'static str,
        /// The instruction.
        inst: InstId,
    },
    /// A call named an instruction that was already removed.
    InstRemoved {
        /// The builder method that was called.
        call: &'static str,
        /// The instruction.
        inst: InstId,
    },
    /// [`replace_phi`](crate::IrBuilder::replace_phi) was asked to replace a phi by its own
    /// value, directly or through earlier replacements.
    PhiReplacedByItself {
        /// The phi.
        inst: InstId,
        /// Its value.
        value: ValueId,
    },
    /// A value was created by [`new_value`](crate::IrBuilder::new_value) but no
    /// instruction defines it.
    UndefinedValue {
        /// The value.
        value: ValueId,
    },
    /// A value whose defining instruction was removed is still used.
    RemovedValueUsed {
        /// The value, as the builder numbered it.
        value: ValueId,
        /// The block of the use.
        block: BlockId,
        /// The instruction that uses it, `None` for the block's terminator.
        inst: Option<InstId>,
    },
    /// A table of the method outgrew its ids: more than `u32::MAX` blocks, instructions,
    /// values, pool entries, switch tables or payloads, or more than 65,536 parameters.
    TooMany {
        /// Which table.
        what: &'static str,
    },
    /// An instruction's operand list names a slice that does not lie inside the operand
    /// pool built so far.
    OperandsOutOfPool {
        /// The builder method that was called.
        call: &'static str,
        /// The instruction, as the call numbered it.
        inst: InstId,
        /// The slice.
        operands: Operands,
        /// The length of the pool at the call.
        pool: usize,
    },
    /// [`verify`](crate::verify()) found a broken invariant.
    Verify(VerifyError),
}

impl From<VerifyError> for Error {
    fn from(e: VerifyError) -> Self {
        Self::Verify(e)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::NoBlocks => f.write_str("the method has no block"),
            Self::UnknownBlock { call, block } => write!(f, "{call}: there is no block {block}"),
            Self::UnknownInst { call, inst } => write!(f, "{call}: there is no instruction {inst}"),
            Self::UnknownValue { call, value } => write!(f, "{call}: there is no value {value}"),
            Self::UnknownLocal { call, local } => {
                write!(f, "{call}: there is no local variable range {local}")
            }
            Self::UnknownSwitch { block, table } => {
                write!(
                    f,
                    "set_term: the switch of {block} names {table}, which does not exist"
                )
            }
            Self::ValueDefinedTwice { value, first, inst } => {
                write!(
                    f,
                    "push_inst: {inst} defines {value}, which {first:?} already defines"
                )
            }
            Self::NotAPhi { call, inst } => write!(f, "{call}: {inst} is not a phi"),
            Self::InstRemoved { call, inst } => write!(f, "{call}: {inst} was removed"),
            Self::PhiReplacedByItself { inst, value } => {
                write!(f, "replace_phi: phi {inst} would replace {value} by itself")
            }
            Self::UndefinedValue { value } => {
                write!(f, "finish: {value} was created but nothing defines it")
            }
            Self::RemovedValueUsed {
                value,
                block,
                inst: Some(inst),
            } => {
                write!(
                    f,
                    "finish: {inst} in {block} uses {value}, whose definition was removed"
                )
            }
            Self::RemovedValueUsed {
                value,
                block,
                inst: None,
            } => write!(
                f,
                "finish: the terminator of {block} uses {value}, whose definition was removed"
            ),
            Self::TooMany { what } => write!(f, "the method has too many {what}"),
            Self::OperandsOutOfPool {
                call,
                inst,
                operands,
                pool,
            } => write!(
                f,
                "{call}: the operands {}..+{} of {inst} lie outside the pool of {pool}",
                operands.start, operands.len
            ),
            Self::Verify(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

/// The result of building a method.
pub type Result<T> = core::result::Result<T, Error>;
