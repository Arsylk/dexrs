//! What the code item says about a method besides its instructions.

use dexrs_insn::CodeUnit;
use dexrs_model::{StringId, TypeId};

/// The code item's header, try ranges and debug tables, translated to program-wide ids.
///
/// Nothing here names an SSA value, a block or an instruction, so it is independent of
/// how the method was lifted: positions are code units and locals are registers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MethodMeta {
    /// `registers_size` of the code item.
    pub registers: u16,
    /// `ins_size`: the registers that hold the incoming arguments, the last `ins` of the
    /// frame.
    pub ins: u16,
    /// `outs_size`: the most argument registers an invoke of the method passes.
    pub outs: u16,
    /// `insns_size`: the length of the code in 16-bit code units. Every instruction
    /// position lies below it.
    pub units: u32,
    /// The try ranges of the code item, in code order.
    pub tries: Vec<TryRange>,
    /// The line table of the debug info: one entry per position event, in address order.
    pub lines: Vec<LineEntry>,
    /// The local variables of the debug info.
    pub locals: Vec<LocalRange>,
}

/// One `try_item` with its handlers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TryRange {
    /// The first covered code unit.
    pub start: CodeUnit,
    /// The first code unit after the range.
    pub end: CodeUnit,
    /// The handlers in priority order: the typed ones, then the catch-all if any.
    pub handlers: Vec<TryHandler>,
}

/// One handler of a [`TryRange`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TryHandler {
    /// The caught type, or `None` for the catch-all.
    pub ty: Option<TypeId>,
    /// The handler's first code unit.
    pub at: CodeUnit,
}

/// A position event of the debug info: code at and after `at` comes from source line
/// `line`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineEntry {
    /// The address.
    pub at: CodeUnit,
    /// The source line.
    pub line: u32,
}

/// A local variable of the debug info: register `reg` holds it from `start` up to, but
/// not including, `end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalRange {
    /// The register.
    pub reg: u16,
    /// The variable's name.
    pub name: VarName,
    /// The declared type, `None` when the debug info names none.
    pub ty: Option<TypeId>,
    /// The generic signature, `None` when the debug info names none.
    pub signature: Option<StringId>,
    /// The first code unit of the range.
    pub start: CodeUnit,
    /// The first code unit after the range.
    pub end: CodeUnit,
}

/// The name of a [`LocalRange`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VarName {
    /// The implicit `this` of an instance method, which the debug info does not name.
    This,
    /// A named variable.
    Named(StringId),
    /// A variable the debug info gives no name.
    Anonymous,
}
