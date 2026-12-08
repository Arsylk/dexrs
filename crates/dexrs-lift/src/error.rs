//! The error type of lifting a method.

use core::fmt;

use dexrs_insn::{CodeUnit, RefKind};
use dexrs_model::{DexId, MethodId};

/// The [`Error::Malformed`] texts whose rule ART's verifier applies too
/// ([`Error::verifier_rejects`]).
const VERIFIER_RULES: [&str; 16] = [
    "the argument registers do not fit the prototype",
    "control flow enters a payload",
    "a wide argument is not in a register pair",
    "the return instruction does not fit the method's return type",
    "check-cast to a type that is not a reference type",
    "instance-of a type that is not a reference type",
    "new-instance of a type that is not a class",
    "new-array of a type that is not an array type",
    "the field's type does not fit the access instruction",
    "the move-result* does not fit the type of the result",
    "filled-new-array of a type that is not an array type",
    "filled-new-array of an array of wide values",
    "move-result* does not directly follow an invoke or filled-new-array",
    "move-exception is reachable other than by a thrown exception",
    "the opcode is not defined",
    "execution reaches a payload",
];

/// Why a method could not be lifted.
///
/// Every variant about the instructions names the code unit of the instruction it
/// concerns; [`at`](Self::at) reads it from any variant that has one. Malformed input is
/// always one of these errors, never a panic. [`Internal`](Self::Internal),
/// [`Builder`](Self::Builder) and [`Verify`](Self::Verify) report a bug of the lifter, not
/// of the input; [`is_bug`](Self::is_bug) tells them apart.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// [`lift_method`](crate::lift_method) was given a method that no class of the
    /// program defines, or [`lift`](crate::lift) a method the program's symbol table
    /// does not hold.
    NotDefined {
        /// The method.
        method: MethodId,
    },
    /// The method has no code item: it is abstract or native.
    NoCode {
        /// The method.
        method: MethodId,
    },
    /// The class definition belongs to another DEX entry than the one given.
    WrongDex {
        /// The entry passed in.
        given: DexId,
        /// The entry that holds the class definition.
        class: DexId,
    },
    /// Part of the file could not be read: the code item, its catch handlers, a call
    /// site, a method handle, the class data or the debug info.
    Format {
        /// The instruction whose operand led to the item, if any.
        at: Option<CodeUnit>,
        /// What went wrong.
        source: dexrs_format::Error,
    },
    /// The code item holds no instruction.
    EmptyCode,
    /// The frame does not fit the prototype: `ins` exceeds `registers`, or differs from
    /// the number of registers the parameters (and `this`) take.
    BadFrame {
        /// `registers_size` of the code item.
        registers: u16,
        /// `ins_size` of the code item.
        ins: u16,
        /// The registers the parameters take, `this` included.
        param_words: u32,
    },
    /// Try range `index` is empty, extends past the end of the code, or starts before
    /// the previous one ends.
    BadTry {
        /// The position of the range in the code item's `tries`.
        index: u16,
        /// Its first code unit.
        start: CodeUnit,
        /// Its end, `None` when `start + insn_count` overflows.
        end: Option<CodeUnit>,
    },
    /// The reachable instruction at `at` could not be decoded.
    Decode {
        /// Where the instruction starts.
        at: CodeUnit,
        /// What the decoder reported.
        source: dexrs_insn::Error,
    },
    /// The payload of the instruction at `at` could not be parsed: it is misaligned,
    /// truncated or of the wrong kind.
    Payload {
        /// The `*-switch` or `fill-array-data` instruction.
        at: CodeUnit,
        /// What the payload parser reported.
        source: dexrs_insn::Error,
    },
    /// A branch, switch case, payload or handler of the instruction at `at` lies outside
    /// the code.
    TargetOutOfCode {
        /// The instruction.
        at: CodeUnit,
        /// The target, `None` when the offset leaves the 32-bit range.
        target: Option<CodeUnit>,
    },
    /// Control flow from the instruction at `at` enters the middle of another
    /// instruction, or two reachable instructions overlap.
    TargetInsideInstruction {
        /// The instruction whose edge or extent is at fault.
        at: CodeUnit,
        /// The code unit that is both an instruction start and inside an instruction.
        target: CodeUnit,
    },
    /// Execution can run past the end of the code after the instruction at `at`.
    FallsOffEnd {
        /// The last instruction.
        at: CodeUnit,
    },
    /// A register the instruction at `at` names lies outside the frame (a wide operand
    /// needs its second register inside it too).
    RegisterOutOfRange {
        /// The instruction.
        at: CodeUnit,
        /// The register.
        reg: u32,
        /// `registers_size` of the code item.
        registers: u16,
    },
    /// The instruction at `at` reads a register that holds no value on some path into it.
    UndefinedRegister {
        /// The instruction.
        at: CodeUnit,
        /// The register.
        reg: u16,
        /// Whether the instruction is a `move` or `move-object`, which ART's verifier lets
        /// copy a register that holds no value on some paths only (it holds a conflict
        /// there): only reading the copy is rejected. A `move-wide` counts too,
        /// conservatively (ART rejects a wide copy of a conflict).
        copy: bool,
    },
    /// The instruction at `at` reads a register with the wrong width: a wide read of a
    /// register that is not the low half of a live pair, or a narrow read of a register
    /// that holds half of a pair on some path into it. `move` and `move-object` may copy
    /// a register whose paths disagree (a width conflict), as ART's verifier allows, but
    /// not one that holds half of a pair on every path. Any other read of a conflict,
    /// directly or through such copies, is this error; when the conflict is found
    /// behind a further join or only once a loop is complete, `reg` names the register
    /// it arose in rather than the one read.
    WidthMismatch {
        /// The instruction.
        at: CodeUnit,
        /// The register.
        reg: u16,
        /// Whether the read was wide.
        wide: bool,
    },
    /// An index operand of the instruction at `at` names no entry of its table, or an
    /// entry the program does not hold.
    BadReference {
        /// The instruction.
        at: CodeUnit,
        /// What the index refers to.
        kind: RefKind,
        /// The index.
        index: u32,
    },
    /// The [`Fuel`](dexrs_ir::Fuel) the caller gave ran out before the method was lifted:
    /// the reason `budget` of `docs/DECOMPILE.md` §11.
    Budget,
    /// The instruction at `at` is malformed in another way; `what` says how.
    Malformed {
        /// The instruction.
        at: CodeUnit,
        /// What is wrong.
        what: &'static str,
    },
    /// A consistency check of the lifter failed: a bug of the lifter, not of the input.
    Internal {
        /// What did not hold.
        what: &'static str,
    },
    /// The IR builder refused a call: a bug of the lifter.
    Builder(dexrs_ir::Error),
    /// [`dexrs_ir::verify()`] rejected the lifted method, which debug builds check: a bug
    /// of the lifter.
    Verify(dexrs_ir::VerifyError),
}

impl Error {
    /// The code unit of the instruction the error concerns, `None` for an error about
    /// the method as a whole.
    #[must_use]
    pub fn at(&self) -> Option<CodeUnit> {
        match *self {
            Self::Format { at, .. } => at,
            Self::BadTry { start, .. } => Some(start),
            Self::Decode { at, .. }
            | Self::Payload { at, .. }
            | Self::TargetOutOfCode { at, .. }
            | Self::TargetInsideInstruction { at, .. }
            | Self::FallsOffEnd { at }
            | Self::RegisterOutOfRange { at, .. }
            | Self::UndefinedRegister { at, .. }
            | Self::WidthMismatch { at, .. }
            | Self::BadReference { at, .. }
            | Self::Malformed { at, .. } => Some(at),
            Self::NotDefined { .. }
            | Self::NoCode { .. }
            | Self::WrongDex { .. }
            | Self::EmptyCode
            | Self::BadFrame { .. }
            | Self::Budget
            | Self::Internal { .. }
            | Self::Builder(_)
            | Self::Verify(_) => None,
        }
    }

    /// Whether the error reports a bug of the lifter rather than malformed input.
    #[must_use]
    pub const fn is_bug(&self) -> bool {
        matches!(
            self,
            Self::Internal { .. } | Self::Builder(_) | Self::Verify(_)
        )
    }

    /// Whether ART's verifier rejects the code for the same reason (a hard verification
    /// failure, `docs/IR.md` §3): the method cannot run as it is. Only the errors whose
    /// rule is the verifier's own count: a read of a register that holds no value on some
    /// path (not by a `move` or `move-object`, which may copy a conflict), a read of the
    /// wrong width, a register outside the frame, control flow off the end, out of the code
    /// or into an instruction, and the instruction shapes the verifier refuses (an invoke
    /// whose argument registers do not fit the prototype, a return, field access or
    /// `move-result*` of the wrong type, a type operand of the wrong kind, a `move-result*`
    /// or `move-exception` out of place, an undefined opcode, a payload executed). The
    /// lifter's own limits, the budget, unresolved references and its bugs never count.
    #[must_use]
    pub fn verifier_rejects(&self) -> bool {
        match self {
            Self::UndefinedRegister { copy, .. } => !copy,
            Self::WidthMismatch { .. }
            | Self::RegisterOutOfRange { .. }
            | Self::FallsOffEnd { .. }
            | Self::TargetOutOfCode { .. }
            | Self::TargetInsideInstruction { .. } => true,
            Self::Malformed { what, .. } => VERIFIER_RULES.contains(what),
            _ => false,
        }
    }

    /// A short name of the kind of error, for grouping failures in reports: the variant's
    /// name in kebab case, such as `width-mismatch`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::NotDefined { .. } => "not-defined",
            Self::NoCode { .. } => "no-code",
            Self::WrongDex { .. } => "wrong-dex",
            Self::Format { .. } => "format",
            Self::EmptyCode => "empty-code",
            Self::BadFrame { .. } => "bad-frame",
            Self::BadTry { .. } => "bad-try",
            Self::Decode { .. } => "decode",
            Self::Payload { .. } => "payload",
            Self::TargetOutOfCode { .. } => "target-out-of-code",
            Self::TargetInsideInstruction { .. } => "target-inside-instruction",
            Self::FallsOffEnd { .. } => "falls-off-end",
            Self::RegisterOutOfRange { .. } => "register-out-of-range",
            Self::UndefinedRegister { .. } => "undefined-register",
            Self::WidthMismatch { .. } => "width-mismatch",
            Self::BadReference { .. } => "bad-reference",
            Self::Budget => "budget",
            Self::Malformed { .. } => "malformed",
            Self::Internal { .. } => "internal",
            Self::Builder(_) => "builder",
            Self::Verify(_) => "verify",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotDefined { method } => {
                write!(f, "method {method} is not defined by the program")
            }
            Self::NoCode { method } => write!(f, "method {method} has no code"),
            Self::WrongDex { given, class } => {
                write!(f, "the class is defined in {class}, not in {given}")
            }
            Self::Format {
                at: Some(at),
                source,
            } => write!(f, "{at}: {source}"),
            Self::Format { at: None, source } => write!(f, "{source}"),
            Self::EmptyCode => f.write_str("the code item has no instructions"),
            Self::BadFrame {
                registers,
                ins,
                param_words,
            } => write!(
                f,
                "the frame has {registers} registers and {ins} ins, but the parameters take \
                 {param_words}"
            ),
            Self::BadTry {
                index,
                start,
                end: Some(end),
            } => write!(
                f,
                "try range {index} ({start}..{end}) is empty, out of order or outside the code"
            ),
            Self::BadTry {
                index,
                start,
                end: None,
            } => write!(f, "try range {index} at {start} overflows"),
            Self::Decode { at, source } => write!(f, "{at}: {source}"),
            Self::Payload { at, source } => write!(f, "{at}: payload: {source}"),
            Self::TargetOutOfCode {
                at,
                target: Some(target),
            } => write!(f, "{at}: target {target} lies outside the code"),
            Self::TargetOutOfCode { at, target: None } => {
                write!(f, "{at}: target lies outside the 32-bit range")
            }
            Self::TargetInsideInstruction { at, target } => {
                write!(f, "{at}: {target} lies inside another instruction")
            }
            Self::FallsOffEnd { at } => {
                write!(f, "{at}: execution continues past the end of the code")
            }
            Self::RegisterOutOfRange { at, reg, registers } => write!(
                f,
                "{at}: register v{reg} lies outside the frame of {registers} registers"
            ),
            Self::UndefinedRegister { at, reg, .. } => {
                write!(f, "{at}: v{reg} holds no value on some path")
            }
            Self::WidthMismatch {
                at,
                reg,
                wide: true,
            } => write!(f, "{at}: wide read of v{reg}, which holds no wide value"),
            Self::WidthMismatch {
                at,
                reg,
                wide: false,
            } => write!(
                f,
                "{at}: narrow read of v{reg}, which holds half of a wide value on some path"
            ),
            Self::BadReference { at, kind, index } => {
                write!(f, "{at}: {kind}@{index:04x} names nothing")
            }
            Self::Budget => f.write_str("the work budget ran out"),
            Self::Malformed { at, what } => write!(f, "{at}: {what}"),
            Self::Internal { what } => write!(f, "lifter bug: {what}"),
            Self::Builder(e) => write!(f, "lifter bug: {e}"),
            Self::Verify(e) => write!(f, "lifter bug: {e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Format { source, .. } => Some(source),
            Self::Decode { source, .. } | Self::Payload { source, .. } => Some(source),
            Self::Builder(e) => Some(e),
            Self::Verify(e) => Some(e),
            _ => None,
        }
    }
}

impl From<dexrs_ir::FuelExhausted> for Error {
    fn from(_: dexrs_ir::FuelExhausted) -> Self {
        Self::Budget
    }
}

impl From<dexrs_ir::Error> for Error {
    fn from(e: dexrs_ir::Error) -> Self {
        Self::Builder(e)
    }
}

/// The result of lifting.
pub type Result<T> = core::result::Result<T, Error>;
