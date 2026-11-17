//! The invariant checker of `docs/IR.md` §4.

use core::fmt;

use dexrs_insn::CodeUnit;
use dexrs_model::{FieldId, FieldSym, MethodId, MethodSym, ProtoId, StringId, TypeId};

use crate::block::{Block, EdgeKind, Pred, Succ, Terminator, derive_succs};
use crate::dom::{DomTree, Graph};
use crate::ids::{
    ArrayDataId, BlockId, ExternFieldId, ExternId, InstId, LocalRangeId, SwitchId, TextId, ValueId,
};
use crate::method::MethodIr;
use crate::names::SymbolNames;
use crate::op::{
    BinOp, ConstValue, ElemKind, FieldTarget, Inst, InvokeKind, InvokeTarget, NumKind, Op,
    Operands, split_method_descriptor,
};
use crate::value::{Def, RegWidth, TypeHint};
use crate::work;

/// The rule of `docs/IR.md` §4 that a [`VerifyError`] breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Invariant {
    /// Not one of the eight: an id, table or slice names something that does not exist,
    /// or an operation has no Dalvik form. Checked first, since the eight assume it.
    Structure,
    /// 1: every referenced value is defined exactly once and its `def` points back.
    Definitions,
    /// 2: every use is dominated by its definition, where a catch edge from a block
    /// carries the state at the block's entry.
    Dominance,
    /// 3: phis first with one argument per predecessor; `Exception` exactly in handler
    /// blocks, right after the phis; handlers entered only through catch edges.
    PhisAndHandlers,
    /// 4: `succs` as the terminator and catches imply, `preds` its transpose, an entry
    /// without predecessors, every block reachable, no `Unreachable` left.
    Edges,
    /// 5: no move, move-result or nop. [`Op`] has no such operation, and that an invoke is
    /// the only producer of its result is rule 1, so this is never reported.
    NoMoves,
    /// 6: widths agree and pool slices lie inside the pool.
    Widths,
    /// 7: every position lies inside the code, and blocks start at distinct code units,
    /// except that a block that covers no code shares the start of the block it falls
    /// through to.
    Positions,
    /// 8: every local binding names a live value whose width matches its local's declared
    /// type, at a code unit inside the local's range, and the bindings are in order.
    Bindings,
    /// 9: every `TextId`, `ExternId` and `ExternFieldId` an instruction uses indexes its
    /// table, and an `Extern` entry names a class of the program with a well-formed method
    /// descriptor (an extern field, a well-formed field descriptor); a `Text` constant is a
    /// `java.lang.String`.
    Tables,
}

impl Invariant {
    /// The number of the rule in `docs/IR.md` §4, `None` for [`Structure`](Self::Structure).
    #[must_use]
    pub const fn number(self) -> Option<u8> {
        match self {
            Self::Structure => None,
            Self::Definitions => Some(1),
            Self::Dominance => Some(2),
            Self::PhisAndHandlers => Some(3),
            Self::Edges => Some(4),
            Self::NoMoves => Some(5),
            Self::Widths => Some(6),
            Self::Positions => Some(7),
            Self::Bindings => Some(8),
            Self::Tables => Some(9),
        }
    }

    /// A short name of the rule.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Structure => "structure",
            Self::Definitions => "definitions",
            Self::Dominance => "dominance",
            Self::PhisAndHandlers => "phis and handlers",
            Self::Edges => "edges",
            Self::NoMoves => "no moves",
            Self::Widths => "widths",
            Self::Positions => "positions",
            Self::Bindings => "bindings",
            Self::Tables => "texts and externs",
        }
    }
}

impl fmt::Display for Invariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.number() {
            Some(n) => write!(f, "invariant {n} ({})", self.name()),
            None => f.write_str("structure"),
        }
    }
}

/// The first invariant [`verify`](crate::verify()) found broken, with the block,
/// instruction and value involved.
///
/// [`invariant`](Self::invariant) names the rule; [`block`](Self::block),
/// [`inst`](Self::inst) and [`value`](Self::value) locate it; `Display` says both in one
/// line.
///
/// This is the crate's second public error type, next to [`Error`](crate::Error): the
/// verifier returns it directly so that a caller can match on the broken rule, and
/// [`Error::Verify`](crate::Error::Verify) carries it where one error type is wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum VerifyError {
    // ---- structure ----
    /// The method has no block.
    NoBlocks,
    /// `entry` names no block.
    EntryOutOfRange {
        /// The entry.
        entry: BlockId,
        /// The number of blocks.
        blocks: usize,
    },
    /// A block's terminator, catches, `succs` or `preds` name a block that does not exist.
    BlockOutOfRange {
        /// The block holding the reference.
        block: BlockId,
        /// The missing block.
        target: BlockId,
        /// Where the reference is: `terminator`, `catches`, `succs` or `preds`.
        site: &'static str,
    },
    /// A switch table's case names a block that does not exist.
    SwitchTargetOutOfRange {
        /// The table.
        table: SwitchId,
        /// The missing block.
        target: BlockId,
    },
    /// A switch terminator names a table that does not exist.
    SwitchOutOfRange {
        /// The block.
        block: BlockId,
        /// The missing table.
        table: SwitchId,
    },
    /// The keys of a switch table do not strictly ascend.
    SwitchKeysNotAscending {
        /// The table.
        table: SwitchId,
        /// The first case whose key is not above the one before it.
        index: usize,
    },
    /// An array payload's element width is not 1, 2, 4 or 8, or its data is not a whole
    /// number of elements.
    BadArrayData {
        /// The payload.
        data: ArrayDataId,
        /// Its element width.
        element_width: u16,
        /// Its data length in bytes.
        len: usize,
    },
    /// A block lists an instruction that does not exist.
    InstOutOfRange {
        /// The block.
        block: BlockId,
        /// The missing instruction.
        inst: InstId,
    },
    /// Two block lists (or one list twice) hold the same instruction.
    InstListedTwice {
        /// The instruction.
        inst: InstId,
        /// The first block that lists it.
        first: BlockId,
        /// The block that lists it again.
        second: BlockId,
    },
    /// No block lists an instruction.
    InstNotListed {
        /// The instruction.
        inst: InstId,
        /// The block its `block` field names.
        block: BlockId,
    },
    /// An instruction's `block` field names another block than the one that lists it.
    InstInWrongBlock {
        /// The instruction.
        inst: InstId,
        /// The block that lists it.
        listed_in: BlockId,
        /// The block its `block` field names.
        block: BlockId,
    },
    /// An instruction, a terminator or `params` names a value that does not exist.
    ValueOutOfRange {
        /// The value.
        value: ValueId,
        /// The block of the reference, `None` for `params`.
        block: Option<BlockId>,
        /// The instruction, `None` for a terminator or `params`.
        inst: Option<InstId>,
    },
    /// A `fill-array-data` names a payload that does not exist.
    ArrayDataOutOfRange {
        /// The block.
        block: BlockId,
        /// The instruction.
        inst: InstId,
        /// The missing payload.
        data: ArrayDataId,
    },
    /// A bitwise operation or a shift on `float` or `double`, which Dalvik does not have.
    IntegralOnlyOp {
        /// The block.
        block: BlockId,
        /// The instruction.
        inst: InstId,
        /// The operation.
        op: BinOp,
        /// The kind.
        kind: NumKind,
    },
    /// An invoke's target does not fit its kind: `Polymorphic` goes with
    /// [`InvokeTarget::Polymorphic`], `Custom` with [`InvokeTarget::CallSite`], every other
    /// kind with [`InvokeTarget::Method`] or [`InvokeTarget::Extern`].
    InvokeTargetMismatch {
        /// The block.
        block: BlockId,
        /// The instruction.
        inst: InstId,
        /// The kind.
        kind: InvokeKind,
    },
    /// [`verify_with`](crate::verify_with): the symbol table has no entry for an id the
    /// method names.
    UnknownSymbol {
        /// `string`, `type`, `proto`, `field` or `method`.
        what: &'static str,
        /// The raw id.
        id: u32,
    },

    // ---- 1: definitions ----
    /// A value's `def` does not name an instruction (or parameter) that defines it.
    DefMismatch {
        /// The value.
        value: ValueId,
        /// Its `def`.
        def: Def,
    },
    /// An instruction defines a value whose `def` names something else, so the value is
    /// defined more than once.
    DefinedElsewhere {
        /// The value.
        value: ValueId,
        /// The instruction.
        inst: InstId,
        /// Its block.
        block: BlockId,
        /// The value's `def`.
        def: Def,
    },
    /// Entry `index` of `params` is a value whose `def` is not `Param(index)`.
    ParamMismatch {
        /// The position in `params`.
        index: usize,
        /// The value.
        value: ValueId,
    },

    // ---- 2: dominance ----
    /// A use in another block than the definition's, which does not dominate it.
    UseNotDominated {
        /// The value.
        value: ValueId,
        /// The block of the use.
        block: BlockId,
        /// The using instruction, `None` for the terminator.
        inst: Option<InstId>,
        /// The block of the definition.
        def_block: BlockId,
    },
    /// A use of a value an instruction of `def_block` defines, in a block that
    /// `def_block` dominates but that a catch edge of `def_block` also reaches. A catch
    /// edge carries the state at the entry of its block, before any of its instructions,
    /// so the value does not exist on that path (`docs/IR.md` §2).
    UseAcrossCatchEdge {
        /// The value.
        value: ValueId,
        /// The block of the use.
        block: BlockId,
        /// The using instruction, `None` for the terminator.
        inst: Option<InstId>,
        /// The block of the definition.
        def_block: BlockId,
    },
    /// A use in the block of the definition, at or before it.
    UseBeforeDef {
        /// The value.
        value: ValueId,
        /// The block.
        block: BlockId,
        /// The using instruction.
        inst: InstId,
        /// The defining instruction.
        def: InstId,
    },
    /// A phi argument that is not available on its edge: at the end of the predecessor for
    /// a normal edge, at its entry for a catch edge (a parameter, a definition in a strict
    /// dominator, or a phi or `Exception` of the predecessor itself).
    PhiArgNotAvailable {
        /// The argument.
        value: ValueId,
        /// The phi's block.
        block: BlockId,
        /// The phi.
        inst: InstId,
        /// The edge of the argument.
        pred: Pred,
        /// The block of the argument's definition.
        def_block: BlockId,
    },

    // ---- 3: phis and handlers ----
    /// A phi after another kind of instruction.
    PhiAfterNonPhi {
        /// The block.
        block: BlockId,
        /// The phi.
        inst: InstId,
    },
    /// A phi in a block without predecessors, the entry: it merges nothing, so its value
    /// has no source.
    PhiWithoutPredecessors {
        /// The block.
        block: BlockId,
        /// The phi.
        inst: InstId,
    },
    /// A phi whose argument count differs from its block's predecessor count.
    PhiArity {
        /// The block.
        block: BlockId,
        /// The phi.
        inst: InstId,
        /// Its argument count.
        args: usize,
        /// The block's predecessor count.
        preds: usize,
    },
    /// An `Exception` in a block no catch edge enters.
    ExceptionOutsideHandler {
        /// The block.
        block: BlockId,
        /// The instruction.
        inst: InstId,
    },
    /// An `Exception` that does not come right after the phis, or a second one.
    ExceptionMisplaced {
        /// The block.
        block: BlockId,
        /// The instruction.
        inst: InstId,
        /// Its position in the block.
        position: usize,
        /// The number of phis before it.
        phis: usize,
    },
    /// A handler block without an `Exception`.
    ExceptionMissing {
        /// The block.
        block: BlockId,
    },
    /// A handler block entered by an edge that is not a catch edge.
    HandlerEnteredNormally {
        /// The block.
        block: BlockId,
        /// The edge.
        pred: Pred,
    },
    /// The hint of a handler's `Exception` is not the one `docs/IR.md` §2 gives it.
    ExceptionHint {
        /// The block.
        block: BlockId,
        /// The instruction.
        inst: InstId,
        /// The caught value.
        value: ValueId,
        /// Its hint.
        found: TypeHint,
        /// The hint its catch edges call for: `Exact` of the one catch type, or `Ref` for
        /// several; `None` when every edge is a catch-all, which calls for
        /// `Exact(Ljava/lang/Throwable;)`.
        expected: Option<TypeHint>,
    },

    // ---- 4: edges ----
    /// A block still ends in [`Terminator::Unreachable`].
    PlaceholderTerminator {
        /// The block.
        block: BlockId,
    },
    /// A block catches a type twice, or has a second catch-all.
    DuplicateCatch {
        /// The block.
        block: BlockId,
        /// The position of the second catch.
        index: usize,
        /// The type.
        ty: Option<TypeId>,
    },
    /// A typed catch after a catch-all.
    CatchAfterCatchAll {
        /// The block.
        block: BlockId,
        /// The position of the typed catch.
        index: usize,
    },
    /// A block's `succs` differ from what its terminator, terminator position and catches
    /// imply (see [`derive_succs`]).
    SuccsMismatch {
        /// The block.
        block: BlockId,
        /// The first position that differs.
        index: usize,
        /// The implied edge there, `None` past the end.
        expected: Option<Succ>,
        /// The listed edge there, `None` past the end.
        found: Option<Succ>,
    },
    /// A block's `preds` hold an edge a different number of times than the blocks' `succs`
    /// do.
    PredsMismatch {
        /// The block.
        block: BlockId,
        /// The edge.
        pred: Pred,
        /// How often the `succs` hold it.
        expected: usize,
        /// How often `preds` holds it.
        found: usize,
    },
    /// The entry block has a predecessor.
    EntryHasPreds {
        /// The entry.
        block: BlockId,
        /// One of its incoming edges.
        pred: Pred,
    },
    /// A block no path from the entry reaches.
    UnreachableBlock {
        /// The block.
        block: BlockId,
    },

    // ---- 6: widths ----
    /// A pool slice that does not lie inside the pool.
    OperandsOutOfPool {
        /// The block.
        block: BlockId,
        /// The instruction.
        inst: InstId,
        /// The slice.
        operands: Operands,
        /// The pool's length.
        pool: usize,
    },
    /// A value still hinted [`TypeHint::Unknown`], whose width nothing tells.
    UnknownHint {
        /// The value.
        value: ValueId,
    },
    /// A hint that names no register width: `Prim(Void)`, or an `Exact` type whose
    /// descriptor is `V` or no descriptor.
    HintWithoutWidth {
        /// The value.
        value: ValueId,
        /// Its hint.
        hint: TypeHint,
    },
    /// A value of one width where Dalvik expects the other.
    WidthMismatch {
        /// The value.
        value: ValueId,
        /// The block of the use or definition.
        block: BlockId,
        /// The instruction, `None` for a terminator or a parameter.
        inst: Option<InstId>,
        /// The operand: `dst`, `src`, `lhs`, `rhs`, `obj`, `array`, `index`, `value`,
        /// `len`, `elem`, `arg`, `phi arg`, `key`, `cond`, `thrown`, `returned`, `param`.
        role: &'static str,
        /// The position of a list operand or parameter.
        index: Option<u32>,
        /// The width the use or definition requires.
        expected: RegWidth,
        /// The width the value's hint gives.
        found: RegWidth,
    },
    /// [`verify_with`](crate::verify_with): a field access whose kind does not fit the
    /// field's type: `Wide` for `long` and `double`, `Object` for a class or array, one of
    /// the narrow kinds for the other primitive types.
    FieldKindMismatch {
        /// The block.
        block: BlockId,
        /// The access.
        inst: InstId,
        /// The field.
        field: FieldId,
        /// The access's kind.
        kind: ElemKind,
    },
    /// [`verify_with`](crate::verify_with): `params` does not match the method's prototype
    /// (its parameters, or one more for `this`).
    ParamCount {
        /// The number of `params`.
        params: usize,
        /// The number of prototype parameters.
        proto_params: usize,
    },
    /// [`verify_with`](crate::verify_with): the parameters do not fill the code item's
    /// `ins` registers.
    InsMismatch {
        /// `meta.ins`.
        ins: u16,
        /// The registers the parameters take.
        param_words: u32,
    },
    /// [`verify_with`](crate::verify_with): an invoke's argument count does not match its
    /// target's prototype.
    InvokeArgCount {
        /// The block.
        block: BlockId,
        /// The invoke.
        inst: InstId,
        /// The argument count.
        args: usize,
        /// The count the prototype and kind call for.
        expected: usize,
    },
    /// [`verify_with`](crate::verify_with): an invoke of a `void` method has a result.
    ResultOfVoid {
        /// The block.
        block: BlockId,
        /// The invoke.
        inst: InstId,
        /// The result.
        value: ValueId,
    },
    /// [`verify_with`](crate::verify_with): a return with a value from a `void` method, or
    /// without one from a method that returns something.
    ReturnMismatch {
        /// The block.
        block: BlockId,
        /// The returned value.
        value: Option<ValueId>,
    },

    // ---- 7: positions ----
    /// An instruction position at or past the end of the code.
    InstOutOfCode {
        /// The block.
        block: BlockId,
        /// The instruction.
        inst: InstId,
        /// Its position.
        at: CodeUnit,
        /// `meta.units`.
        units: u32,
    },
    /// A terminator position at or past the end of the code.
    TermOutOfCode {
        /// The block.
        block: BlockId,
        /// The terminator's position.
        at: CodeUnit,
        /// `meta.units`.
        units: u32,
    },
    /// A terminator other than `Goto` without a position.
    MissingTermPosition {
        /// The block.
        block: BlockId,
    },
    /// A block start at or past the end of the code.
    BlockStartOutOfCode {
        /// The block.
        block: BlockId,
        /// Its start.
        start: CodeUnit,
        /// `meta.units`.
        units: u32,
    },
    /// Two blocks start at the same code unit, and not as `docs/IR.md` §4.7 allows: a
    /// block may share its start only when it covers no code and falls through to another
    /// block with that start, as a synthetic entry or handler block does.
    DuplicateStart {
        /// The later block.
        block: BlockId,
        /// The earlier block.
        other: BlockId,
        /// The shared start.
        start: CodeUnit,
    },

    // ---- 8: local bindings ----
    /// A local binding names a local variable range `meta.locals` does not hold.
    BindingUnknownLocal {
        /// The binding's index in `local_bindings`.
        binding: usize,
        /// The missing local.
        local: LocalRangeId,
        /// The number of local ranges.
        locals: usize,
    },
    /// A local binding names a value that does not exist.
    BindingUnknownValue {
        /// The binding's index in `local_bindings`.
        binding: usize,
        /// The missing value.
        value: ValueId,
    },
    /// A local binding names a local whose debug info declares no type, so no width.
    BindingUntyped {
        /// The binding's index in `local_bindings`.
        binding: usize,
        /// The local.
        local: LocalRangeId,
    },
    /// A local binding's position lies outside its local's range.
    BindingOutsideRange {
        /// The binding's index in `local_bindings`.
        binding: usize,
        /// The local.
        local: LocalRangeId,
        /// The binding's position.
        at: CodeUnit,
        /// The first code unit of the range.
        start: CodeUnit,
        /// The first code unit after it.
        end: CodeUnit,
    },
    /// The local bindings are not in strictly ascending order of local, position and
    /// value.
    BindingsUnsorted {
        /// The index in `local_bindings` of the first binding not above the one before it.
        binding: usize,
    },
    /// A bound value's width is not the width of its local's declared type.
    BindingWidthMismatch {
        /// The binding's index in `local_bindings`.
        binding: usize,
        /// The local.
        local: LocalRangeId,
        /// The value.
        value: ValueId,
        /// The width of the local's type.
        expected: RegWidth,
        /// The value's width.
        found: RegWidth,
    },
    /// `locals_ended` counts more local ranges than `meta.locals` holds.
    TooManyLocalsEnded {
        /// `locals_ended`.
        count: u32,
        /// The number of local ranges.
        locals: usize,
    },

    // ---- 9: texts and externs ----
    /// A `Text` constant names a text [`MethodIr::texts`] does not hold.
    TextOutOfRange {
        /// The block.
        block: BlockId,
        /// The constant.
        inst: InstId,
        /// The missing text.
        text: TextId,
        /// The number of texts.
        texts: usize,
    },
    /// An `Extern` invoke names an entry [`MethodIr::externs`] does not hold.
    ExternOutOfRange {
        /// The block.
        block: BlockId,
        /// The invoke.
        inst: InstId,
        /// The missing entry.
        id: ExternId,
        /// The number of entries.
        externs: usize,
    },
    /// [`verify_with`](crate::verify_with): an entry of [`MethodIr::externs`] whose class
    /// is not a class type of the symbol table, or whose name or descriptor is malformed.
    BadExtern {
        /// The entry.
        id: ExternId,
        /// What is wrong: `class is not a class type`, `empty name` or `malformed
        /// descriptor`.
        what: &'static str,
    },
    /// An extern field read names an entry [`MethodIr::extern_fields`] does not hold.
    ExternFieldOutOfRange {
        /// The block.
        block: BlockId,
        /// The read.
        inst: InstId,
        /// The missing entry.
        id: ExternFieldId,
        /// The number of entries.
        fields: usize,
    },
    /// [`verify_with`](crate::verify_with): an entry of [`MethodIr::extern_fields`] whose
    /// class is not a class type of the symbol table, or whose name or descriptor is
    /// malformed.
    BadExternField {
        /// The entry.
        id: ExternFieldId,
        /// What is wrong: `class is not a class type`, `empty name` or `malformed
        /// descriptor`.
        what: &'static str,
    },
    /// [`verify_with`](crate::verify_with): an extern field read whose kind does not fit
    /// the entry's descriptor, as for [`FieldKindMismatch`](Self::FieldKindMismatch).
    ExternFieldKindMismatch {
        /// The block.
        block: BlockId,
        /// The read.
        inst: InstId,
        /// The entry.
        id: ExternFieldId,
        /// The read's kind.
        kind: ElemKind,
    },
    /// [`verify_with`](crate::verify_with): a `Text` constant whose hint is neither
    /// `Exact(Ljava/lang/String;)` nor `Ref` (the hint a `const-string` gets when the
    /// program does not intern `java.lang.String`).
    TextHint {
        /// The block.
        block: BlockId,
        /// The constant.
        inst: InstId,
        /// The constant's value.
        value: ValueId,
        /// Its hint.
        found: TypeHint,
    },
}

impl VerifyError {
    /// The rule the error breaks.
    #[must_use]
    pub const fn invariant(&self) -> Invariant {
        match self {
            Self::NoBlocks
            | Self::EntryOutOfRange { .. }
            | Self::BlockOutOfRange { .. }
            | Self::SwitchTargetOutOfRange { .. }
            | Self::SwitchOutOfRange { .. }
            | Self::SwitchKeysNotAscending { .. }
            | Self::BadArrayData { .. }
            | Self::InstOutOfRange { .. }
            | Self::InstListedTwice { .. }
            | Self::InstNotListed { .. }
            | Self::InstInWrongBlock { .. }
            | Self::ValueOutOfRange { .. }
            | Self::ArrayDataOutOfRange { .. }
            | Self::IntegralOnlyOp { .. }
            | Self::InvokeTargetMismatch { .. }
            | Self::UnknownSymbol { .. }
            | Self::BindingUnknownLocal { .. }
            | Self::BindingUnknownValue { .. } => Invariant::Structure,
            Self::DefMismatch { .. }
            | Self::DefinedElsewhere { .. }
            | Self::ParamMismatch { .. } => Invariant::Definitions,
            Self::UseNotDominated { .. }
            | Self::UseAcrossCatchEdge { .. }
            | Self::UseBeforeDef { .. }
            | Self::PhiArgNotAvailable { .. } => Invariant::Dominance,
            Self::PhiAfterNonPhi { .. }
            | Self::PhiWithoutPredecessors { .. }
            | Self::PhiArity { .. }
            | Self::ExceptionOutsideHandler { .. }
            | Self::ExceptionMisplaced { .. }
            | Self::ExceptionMissing { .. }
            | Self::HandlerEnteredNormally { .. }
            | Self::ExceptionHint { .. } => Invariant::PhisAndHandlers,
            Self::PlaceholderTerminator { .. }
            | Self::DuplicateCatch { .. }
            | Self::CatchAfterCatchAll { .. }
            | Self::SuccsMismatch { .. }
            | Self::PredsMismatch { .. }
            | Self::EntryHasPreds { .. }
            | Self::UnreachableBlock { .. } => Invariant::Edges,
            Self::OperandsOutOfPool { .. }
            | Self::UnknownHint { .. }
            | Self::HintWithoutWidth { .. }
            | Self::WidthMismatch { .. }
            | Self::FieldKindMismatch { .. }
            | Self::ExternFieldKindMismatch { .. }
            | Self::ParamCount { .. }
            | Self::InsMismatch { .. }
            | Self::InvokeArgCount { .. }
            | Self::ResultOfVoid { .. }
            | Self::ReturnMismatch { .. } => Invariant::Widths,
            Self::InstOutOfCode { .. }
            | Self::TermOutOfCode { .. }
            | Self::MissingTermPosition { .. }
            | Self::BlockStartOutOfCode { .. }
            | Self::DuplicateStart { .. } => Invariant::Positions,
            Self::BindingUntyped { .. }
            | Self::BindingOutsideRange { .. }
            | Self::BindingsUnsorted { .. }
            | Self::BindingWidthMismatch { .. }
            | Self::TooManyLocalsEnded { .. } => Invariant::Bindings,
            Self::TextOutOfRange { .. }
            | Self::ExternOutOfRange { .. }
            | Self::BadExtern { .. }
            | Self::ExternFieldOutOfRange { .. }
            | Self::BadExternField { .. }
            | Self::TextHint { .. } => Invariant::Tables,
        }
    }

    /// The block the error is in, if it is in one.
    #[must_use]
    pub const fn block(&self) -> Option<BlockId> {
        match *self {
            Self::BlockOutOfRange { block, .. }
            | Self::SwitchOutOfRange { block, .. }
            | Self::InstOutOfRange { block, .. }
            | Self::InstInWrongBlock {
                listed_in: block, ..
            }
            | Self::ArrayDataOutOfRange { block, .. }
            | Self::IntegralOnlyOp { block, .. }
            | Self::InvokeTargetMismatch { block, .. }
            | Self::DefinedElsewhere { block, .. }
            | Self::UseNotDominated { block, .. }
            | Self::UseAcrossCatchEdge { block, .. }
            | Self::UseBeforeDef { block, .. }
            | Self::PhiArgNotAvailable { block, .. }
            | Self::PhiAfterNonPhi { block, .. }
            | Self::PhiWithoutPredecessors { block, .. }
            | Self::PhiArity { block, .. }
            | Self::ExceptionOutsideHandler { block, .. }
            | Self::ExceptionMisplaced { block, .. }
            | Self::ExceptionMissing { block }
            | Self::HandlerEnteredNormally { block, .. }
            | Self::ExceptionHint { block, .. }
            | Self::PlaceholderTerminator { block }
            | Self::DuplicateCatch { block, .. }
            | Self::CatchAfterCatchAll { block, .. }
            | Self::SuccsMismatch { block, .. }
            | Self::PredsMismatch { block, .. }
            | Self::EntryHasPreds { block, .. }
            | Self::UnreachableBlock { block }
            | Self::OperandsOutOfPool { block, .. }
            | Self::WidthMismatch { block, .. }
            | Self::FieldKindMismatch { block, .. }
            | Self::ExternFieldKindMismatch { block, .. }
            | Self::InvokeArgCount { block, .. }
            | Self::ResultOfVoid { block, .. }
            | Self::ReturnMismatch { block, .. }
            | Self::InstOutOfCode { block, .. }
            | Self::TermOutOfCode { block, .. }
            | Self::MissingTermPosition { block }
            | Self::BlockStartOutOfCode { block, .. }
            | Self::DuplicateStart { block, .. }
            | Self::TextOutOfRange { block, .. }
            | Self::ExternOutOfRange { block, .. }
            | Self::ExternFieldOutOfRange { block, .. }
            | Self::TextHint { block, .. }
            | Self::InstNotListed { block, .. } => Some(block),
            Self::InstListedTwice { second, .. } => Some(second),
            Self::ValueOutOfRange { block, .. } => block,
            Self::EntryOutOfRange { entry, .. } => Some(entry),
            Self::NoBlocks
            | Self::SwitchTargetOutOfRange { .. }
            | Self::SwitchKeysNotAscending { .. }
            | Self::BadArrayData { .. }
            | Self::UnknownSymbol { .. }
            | Self::DefMismatch { .. }
            | Self::ParamMismatch { .. }
            | Self::UnknownHint { .. }
            | Self::HintWithoutWidth { .. }
            | Self::ParamCount { .. }
            | Self::InsMismatch { .. }
            | Self::BindingUnknownLocal { .. }
            | Self::BindingUnknownValue { .. }
            | Self::BindingUntyped { .. }
            | Self::BindingOutsideRange { .. }
            | Self::BindingsUnsorted { .. }
            | Self::BindingWidthMismatch { .. }
            | Self::TooManyLocalsEnded { .. }
            | Self::BadExtern { .. }
            | Self::BadExternField { .. } => None,
        }
    }

    /// The instruction the error is about, if any.
    #[must_use]
    pub const fn inst(&self) -> Option<InstId> {
        match *self {
            Self::InstOutOfRange { inst, .. }
            | Self::InstListedTwice { inst, .. }
            | Self::InstNotListed { inst, .. }
            | Self::InstInWrongBlock { inst, .. }
            | Self::ArrayDataOutOfRange { inst, .. }
            | Self::IntegralOnlyOp { inst, .. }
            | Self::InvokeTargetMismatch { inst, .. }
            | Self::DefinedElsewhere { inst, .. }
            | Self::UseBeforeDef { inst, .. }
            | Self::PhiArgNotAvailable { inst, .. }
            | Self::PhiAfterNonPhi { inst, .. }
            | Self::PhiWithoutPredecessors { inst, .. }
            | Self::PhiArity { inst, .. }
            | Self::ExceptionOutsideHandler { inst, .. }
            | Self::ExceptionMisplaced { inst, .. }
            | Self::ExceptionHint { inst, .. }
            | Self::OperandsOutOfPool { inst, .. }
            | Self::FieldKindMismatch { inst, .. }
            | Self::ExternFieldKindMismatch { inst, .. }
            | Self::InvokeArgCount { inst, .. }
            | Self::ResultOfVoid { inst, .. }
            | Self::TextOutOfRange { inst, .. }
            | Self::ExternOutOfRange { inst, .. }
            | Self::ExternFieldOutOfRange { inst, .. }
            | Self::TextHint { inst, .. }
            | Self::InstOutOfCode { inst, .. } => Some(inst),
            Self::ValueOutOfRange { inst, .. }
            | Self::UseNotDominated { inst, .. }
            | Self::UseAcrossCatchEdge { inst, .. }
            | Self::WidthMismatch { inst, .. } => inst,
            Self::DefMismatch { def, .. } => def.inst(),
            _ => None,
        }
    }

    /// The value the error is about, if any.
    #[must_use]
    pub const fn value(&self) -> Option<ValueId> {
        match *self {
            Self::ValueOutOfRange { value, .. }
            | Self::DefMismatch { value, .. }
            | Self::DefinedElsewhere { value, .. }
            | Self::ParamMismatch { value, .. }
            | Self::UseNotDominated { value, .. }
            | Self::UseAcrossCatchEdge { value, .. }
            | Self::UseBeforeDef { value, .. }
            | Self::PhiArgNotAvailable { value, .. }
            | Self::ExceptionHint { value, .. }
            | Self::UnknownHint { value }
            | Self::HintWithoutWidth { value, .. }
            | Self::WidthMismatch { value, .. }
            | Self::ResultOfVoid { value, .. }
            | Self::BindingUnknownValue { value, .. }
            | Self::BindingWidthMismatch { value, .. }
            | Self::TextHint { value, .. } => Some(value),
            Self::ReturnMismatch { value, .. } => value,
            _ => None,
        }
    }
}

/// `B3`, or `-` when there is no block.
struct Opt<T>(Option<T>);

impl<T: fmt::Display> fmt::Display for Opt<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Some(x) => x.fmt(f),
            None => f.write_str("-"),
        }
    }
}

fn edge_name(e: EdgeKind) -> String {
    match e {
        EdgeKind::Fallthrough => "fallthrough".into(),
        EdgeKind::Jump => "jump".into(),
        EdgeKind::IfTrue => "iftrue".into(),
        EdgeKind::IfFalse => "iffalse".into(),
        EdgeKind::Switch(k) => format!("case {k}"),
        EdgeKind::SwitchDefault => "default".into(),
        EdgeKind::Catch(Some(t)) => format!("catch type {}", t.0),
        EdgeKind::Catch(None) => "catch <any>".into(),
    }
}

fn edge(s: Option<Succ>) -> String {
    s.map_or_else(
        || "nothing".into(),
        |s| format!("{}({})", s.block, edge_name(s.edge)),
    )
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.invariant())?;
        match *self {
            Self::NoBlocks => f.write_str("the method has no block"),
            Self::EntryOutOfRange { entry, blocks } => {
                write!(f, "the entry {entry} does not exist ({blocks} blocks)")
            }
            Self::BlockOutOfRange {
                block,
                target,
                site,
            } => {
                write!(
                    f,
                    "the {site} of {block} name {target}, which does not exist"
                )
            }
            Self::SwitchTargetOutOfRange { table, target } => {
                write!(
                    f,
                    "switch table {table} names {target}, which does not exist"
                )
            }
            Self::SwitchOutOfRange { block, table } => {
                write!(
                    f,
                    "the switch of {block} names table {table}, which does not exist"
                )
            }
            Self::SwitchKeysNotAscending { table, index } => {
                write!(
                    f,
                    "the key of case {index} of switch table {table} is not above the one before"
                )
            }
            Self::BadArrayData {
                data,
                element_width,
                len,
            } => write!(
                f,
                "array payload {data} has element width {element_width} and {len} bytes of data"
            ),
            Self::InstOutOfRange { block, inst } => {
                write!(f, "{block} lists {inst}, which does not exist")
            }
            Self::InstListedTwice {
                inst,
                first,
                second,
            } => {
                write!(f, "{inst} is listed by {first} and again by {second}")
            }
            Self::InstNotListed { inst, block } => {
                write!(f, "{inst} (block field {block}) is listed by no block")
            }
            Self::InstInWrongBlock {
                inst,
                listed_in,
                block,
            } => {
                write!(
                    f,
                    "{inst} is listed by {listed_in} but its block field says {block}"
                )
            }
            Self::ValueOutOfRange { value, block, inst } => write!(
                f,
                "{value}, named by {} in {}, does not exist",
                inst.map_or_else(|| "the terminator or params".into(), |i| i.to_string()),
                Opt(block)
            ),
            Self::ArrayDataOutOfRange { block, inst, data } => {
                write!(
                    f,
                    "{inst} in {block} names array payload {data}, which does not exist"
                )
            }
            Self::IntegralOnlyOp {
                block,
                inst,
                op,
                kind,
            } => write!(
                f,
                "{inst} in {block} is binary {}.{}, which Dalvik has only for int and long",
                op.name(),
                kind.name()
            ),
            Self::InvokeTargetMismatch { block, inst, kind } => {
                write!(
                    f,
                    "the target of {inst} in {block} does not fit an invoke of kind {kind:?}"
                )
            }
            Self::UnknownSymbol { what, id } => {
                write!(f, "the symbol table has no {what} with id {id}")
            }
            Self::DefMismatch { value, def } => {
                write!(f, "{value}'s def is {def:?}, which does not define {value}")
            }
            Self::DefinedElsewhere {
                value,
                inst,
                block,
                def,
            } => write!(
                f,
                "{inst} in {block} defines {value}, whose def is {def:?}: {value} is defined twice"
            ),
            Self::ParamMismatch { index, value } => {
                write!(
                    f,
                    "params[{index}] is {value}, whose def is not Param({index})"
                )
            }
            Self::UseNotDominated {
                value,
                block,
                inst,
                def_block,
            } => write!(
                f,
                "{value}, used by {} in {block}, is defined in {def_block}, which does not dominate {block}",
                inst.map_or_else(|| "the terminator".into(), |i| i.to_string())
            ),
            Self::UseAcrossCatchEdge {
                value,
                block,
                inst,
                def_block,
            } => write!(
                f,
                "{value}, used by {} in {block}, is defined by an instruction of {def_block}, \
                 but a catch edge of {def_block} reaches {block} with the state at the entry of {def_block}",
                inst.map_or_else(|| "the terminator".into(), |i| i.to_string())
            ),
            Self::UseBeforeDef {
                value,
                block,
                inst,
                def,
            } => {
                write!(f, "{inst} in {block} uses {value} before {def} defines it")
            }
            Self::PhiArgNotAvailable {
                value,
                block,
                inst,
                pred,
                def_block,
            } => write!(
                f,
                "argument {value} of phi {inst} in {block} for the {} edge from {} is defined in {def_block} \
                 and is not available {} {}",
                edge_name(pred.edge),
                pred.block,
                if pred.edge.is_catch() {
                    "at the entry of"
                } else {
                    "at the end of"
                },
                pred.block
            ),
            Self::PhiAfterNonPhi { block, inst } => {
                write!(
                    f,
                    "phi {inst} in {block} comes after an instruction that is not a phi"
                )
            }
            Self::PhiWithoutPredecessors { block, inst } => {
                write!(
                    f,
                    "phi {inst} in {block} merges nothing: the block has no predecessors"
                )
            }
            Self::PhiArity {
                block,
                inst,
                args,
                preds,
            } => {
                write!(
                    f,
                    "phi {inst} in {block} has {args} arguments for {preds} predecessors"
                )
            }
            Self::ExceptionOutsideHandler { block, inst } => {
                write!(
                    f,
                    "exception {inst} is in {block}, which no catch edge enters"
                )
            }
            Self::ExceptionMisplaced {
                block,
                inst,
                position,
                phis,
            } => write!(
                f,
                "exception {inst} is at position {position} of {block}, but must be the only one, right after its {phis} phis"
            ),
            Self::ExceptionMissing { block } => {
                write!(f, "handler block {block} has no exception instruction")
            }
            Self::HandlerEnteredNormally { block, pred } => write!(
                f,
                "handler block {block} is entered by the {} edge from {}",
                edge_name(pred.edge),
                pred.block
            ),
            Self::ExceptionHint {
                block,
                inst,
                value,
                found,
                expected,
            } => write!(
                f,
                "exception {inst} in {block} defines {value} hinted {found:?}, but its catch edges call for {}",
                expected.map_or_else(
                    || "Exact(Ljava/lang/Throwable;)".into(),
                    |h| format!("{h:?}")
                )
            ),
            Self::PlaceholderTerminator { block } => {
                write!(f, "{block} still ends in the Unreachable placeholder")
            }
            Self::DuplicateCatch { block, index, ty } => write!(
                f,
                "catch {index} of {block} repeats {}",
                ty.map_or_else(|| "the catch-all".into(), |t| format!("type {}", t.0))
            ),
            Self::CatchAfterCatchAll { block, index } => {
                write!(f, "catch {index} of {block} comes after its catch-all")
            }
            Self::SuccsMismatch {
                block,
                index,
                expected,
                found,
            } => write!(
                f,
                "succs[{index}] of {block} is {}, but its terminator and catches imply {}",
                edge(found),
                edge(expected)
            ),
            Self::PredsMismatch {
                block,
                pred,
                expected,
                found,
            } => write!(
                f,
                "the preds of {block} hold the {} edge from {} {found} times, the succs {expected} times",
                edge_name(pred.edge),
                pred.block
            ),
            Self::EntryHasPreds { block, pred } => write!(
                f,
                "the entry {block} is entered by the {} edge from {}",
                edge_name(pred.edge),
                pred.block
            ),
            Self::UnreachableBlock { block } => {
                write!(f, "{block} is not reachable from the entry")
            }
            Self::OperandsOutOfPool {
                block,
                inst,
                operands,
                pool,
            } => write!(
                f,
                "the operands {}..+{} of {inst} in {block} lie outside the pool of {pool}",
                operands.start, operands.len
            ),
            Self::UnknownHint { value } => write!(f, "{value} is still hinted Unknown"),
            Self::HintWithoutWidth { value, hint } => {
                write!(
                    f,
                    "{value} is hinted {hint:?}, which names no register width"
                )
            }
            Self::WidthMismatch {
                value,
                block,
                inst,
                role,
                index,
                expected,
                found,
            } => write!(
                f,
                "{value} is a {} value, but {}{} of {} in {block} must be a {} value",
                found.name(),
                role,
                index.map_or_else(String::new, |i| format!(" {i}")),
                inst.map_or_else(|| "the terminator or parameters".into(), |i| i.to_string()),
                expected.name()
            ),
            Self::FieldKindMismatch {
                block,
                inst,
                field,
                kind,
            } => write!(
                f,
                "{inst} in {block} accesses field {} as {}, which does not fit the field's type",
                field.0,
                kind.name()
            ),
            Self::ParamCount {
                params,
                proto_params,
            } => write!(
                f,
                "the method has {params} params for a prototype of {proto_params} parameters"
            ),
            Self::InsMismatch { ins, param_words } => {
                write!(
                    f,
                    "the parameters take {param_words} registers but ins is {ins}"
                )
            }
            Self::InvokeArgCount {
                block,
                inst,
                args,
                expected,
            } => {
                write!(
                    f,
                    "invoke {inst} in {block} passes {args} arguments where {expected} are due"
                )
            }
            Self::ResultOfVoid { block, inst, value } => {
                write!(
                    f,
                    "invoke {inst} in {block} of a void method defines {value}"
                )
            }
            Self::ReturnMismatch {
                block,
                value: Some(v),
            } => {
                write!(f, "the void method returns {v} in {block}")
            }
            Self::ReturnMismatch { block, value: None } => {
                write!(
                    f,
                    "the method returns without a value in {block}, but is not void"
                )
            }
            Self::InstOutOfCode {
                block,
                inst,
                at,
                units,
            } => {
                write!(
                    f,
                    "{inst} in {block} is at {at}, outside the {units} code units"
                )
            }
            Self::TermOutOfCode { block, at, units } => {
                write!(
                    f,
                    "the terminator of {block} is at {at}, outside the {units} code units"
                )
            }
            Self::MissingTermPosition { block } => {
                write!(f, "the terminator of {block} has no position")
            }
            Self::BlockStartOutOfCode {
                block,
                start,
                units,
            } => {
                write!(
                    f,
                    "{block} starts at {start}, outside the {units} code units"
                )
            }
            Self::DuplicateStart {
                block,
                other,
                start,
            } => {
                write!(
                    f,
                    "{other} and {block} both start at {start}; only a block that covers no code \
                     and falls through to another block with that start may share it"
                )
            }
            Self::BindingUnknownLocal {
                binding,
                local,
                locals,
            } => write!(
                f,
                "local binding {binding} names {local}, but the method has {locals} local \
                 variable ranges"
            ),
            Self::BindingUnknownValue { binding, value } => {
                write!(
                    f,
                    "local binding {binding} names {value}, which does not exist"
                )
            }
            Self::BindingUntyped { binding, local } => write!(
                f,
                "local binding {binding} names {local}, whose debug info declares no type"
            ),
            Self::BindingOutsideRange {
                binding,
                local,
                at,
                start,
                end,
            } => write!(
                f,
                "local binding {binding} binds {local} at {at}, outside its range {start}..{end}"
            ),
            Self::BindingsUnsorted { binding } => write!(
                f,
                "local binding {binding} is not above the one before it in the order of local, \
                 position and value"
            ),
            Self::BindingWidthMismatch {
                binding,
                local,
                value,
                expected,
                found,
            } => write!(
                f,
                "local binding {binding} binds {value}, a {} value, to {local}, whose type takes \
                 a {}",
                found.name(),
                expected.name()
            ),
            Self::TooManyLocalsEnded { count, locals } => write!(
                f,
                "locals_ended counts {count} ranges, but the method has {locals} local variable \
                 ranges"
            ),
            Self::TextOutOfRange {
                block,
                inst,
                text,
                texts,
            } => write!(
                f,
                "{inst} in {block} names {text}, but the method has {texts} texts"
            ),
            Self::ExternOutOfRange {
                block,
                inst,
                id,
                externs,
            } => write!(
                f,
                "{inst} in {block} calls {id}, but the method has {externs} externs"
            ),
            Self::BadExtern { id, what } => write!(f, "extern {id}: {what}"),
            Self::ExternFieldOutOfRange {
                block,
                inst,
                id,
                fields,
            } => write!(
                f,
                "{inst} in {block} reads {id}, but the method has {fields} extern fields"
            ),
            Self::BadExternField { id, what } => write!(f, "extern field {id}: {what}"),
            Self::ExternFieldKindMismatch {
                block,
                inst,
                id,
                kind,
            } => write!(
                f,
                "{inst} in {block} reads extern field {id} as {}, which does not fit its \
                 descriptor",
                kind.name()
            ),
            Self::TextHint {
                block,
                inst,
                value,
                found,
            } => write!(
                f,
                "the text constant {inst} in {block} defines {value} hinted {found:?}, not a \
                 java.lang.String"
            ),
        }
    }
}

impl std::error::Error for VerifyError {}

/// Checks every invariant of `docs/IR.md` §4 on `ir` and reports the first broken one.
///
/// The checks run in this order, each assuming the ones before it: structure (every id,
/// table and slice names something that exists, every operation has a Dalvik form, and
/// every `TextId` and `ExternId` indexes its table, rule 9), definitions (1), edges (4),
/// phis and handlers (3), positions (7), widths (6), dominance (2) and local bindings (8).
/// Rule 5 holds by construction.
///
/// Rule 8: every local binding names a local range of `meta.locals` that declares a
/// type and a value of the method (every value of a method is live: rule 1 holds), at a
/// code unit inside the range, and the bindings strictly ascend by local, position and
/// value. Whether the value's width is the width of the local's type needs the symbol
/// table, so [`verify_with`](crate::verify_with) checks it. `locals_ended` does not
/// exceed the number of local ranges.
///
/// Dominance (rule 2) follows `docs/IR.md` §2: a catch edge from a block carries the
/// state at the block's entry. It is checked on a graph that splits each block in two,
/// its entry (phis and `Exception`) and the rest, with normal edges leaving the rest and
/// catch edges leaving the entry. A use needs its definition available where it reads:
/// an instruction or terminator at the rest of its block, a phi argument at the end of a
/// normal predecessor or at the entry of a catch predecessor. So a handler, and code
/// reached from it, cannot use a value an ordinary instruction of a block that throws
/// into it defines.
///
/// What this checks beyond the letter of §4, so that a lifter bug shows up with its
/// location:
/// - every instruction is listed by exactly one block, the one its `block` field names;
/// - `succs` equals what [`derive_succs`] gives, so a [`Goto`](Terminator::Goto) edge is
///   [`Jump`](EdgeKind::Jump) with a terminator position and
///   [`Fallthrough`](EdgeKind::Fallthrough) without, and every other terminator has a
///   position; `preds` holds the same edges as a multiset;
/// - a block's catch types are distinct and a catch-all comes last;
/// - the entry block has no phi, since it has no predecessor to take an argument from;
/// - the `Exception` of a handler is hinted as `docs/IR.md` §2 says: `Exact` of its one
///   catch type, `Ref` for several, `Exact` for catch-all only;
/// - no value is hinted [`TypeHint::Unknown`];
/// - switch keys strictly ascend, array payloads hold whole elements of width 1, 2, 4 or
///   8, an invoke's target fits its kind, and bitwise operations and shifts are integral.
///
/// Rule 7 reads as follows. A block covers code when it holds an instruction other than
/// phis and `Exception` or its terminator has a position. Every block start is unique,
/// except that a block that covers no code may share its start with the block it falls
/// through to: an entry the lifter adds when code unit 0 is a branch target, or a handler
/// entry that holds only the phis and `Exception` and falls through to code also reached
/// normally. Among the blocks with one start, exactly one is not such a block. A block
/// that covers no code but falls through to a block with another start (one that held
/// only moves or `nop`s) keeps a start of its own.
///
/// The checks take time near-linear in the size of the method, however many catches a
/// block has.
///
/// Widths are checked wherever the IR alone determines them; a value hinted
/// [`Exact`](TypeHint::Exact) has a width only through the symbol table, and invoke
/// arguments and results, returns and parameters follow prototypes.
/// [`verify_with`](crate::verify_with) checks those too.
pub fn verify(ir: &MethodIr) -> Result<(), VerifyError> {
    Checker::<NoNames>::new(ir, None).run()
}

/// [`verify`](crate::verify()), plus the width checks that need the symbol table:
/// `Exact` hints by their descriptor, invoke arguments and results against the target's
/// prototype (receiver first, except for static invokes; a call site's prototype is not
/// in the table, so `invoke-custom` is not checked; an `Extern` call's against its entry's
/// descriptor), returns and `params` against the method's prototype, the parameters'
/// registers against `meta.ins`, and each bound value against the declared type of its
/// local. Rule 9 adds that every entry of `externs` names a class type of the table, a
/// non-empty name and a well-formed method descriptor, and that every `Text` constant is
/// hinted `Exact(Ljava/lang/String;)`, or `Ref` as a `const-string` is when the program
/// does not intern `java.lang.String`. An id the table does not hold is
/// [`VerifyError::UnknownSymbol`].
pub fn verify_with<S: SymbolNames + ?Sized>(ir: &MethodIr, names: &S) -> Result<(), VerifyError> {
    Checker::new(ir, Some(names)).run()
}

/// The table [`verify`] passes: none.
struct NoNames;

impl SymbolNames for NoNames {
    fn string(&self, _: StringId) -> Option<&str> {
        None
    }
    fn type_desc(&self, _: TypeId) -> Option<&str> {
        None
    }
    fn proto(&self, _: ProtoId) -> Option<(TypeId, &[TypeId])> {
        None
    }
    fn field(&self, _: FieldId) -> Option<FieldSym> {
        None
    }
    fn method(&self, _: MethodId) -> Option<MethodSym> {
        None
    }
}

const NONE: u32 = u32::MAX;

struct Checker<'a, S: ?Sized> {
    ir: &'a MethodIr,
    names: Option<&'a S>,
    /// Per instruction: its position in its block's list.
    position: Vec<u32>,
    /// Per value: its width, `None` when the hint alone does not tell.
    widths: Vec<Option<RegWidth>>,
    /// Scratch for derived successors.
    succs: Vec<Succ>,
    /// Scratch for a block's catch types with their positions.
    catches: Vec<(Option<TypeId>, u32)>,
}

type Check = Result<(), VerifyError>;

impl<'a, S: SymbolNames + ?Sized> Checker<'a, S> {
    fn new(ir: &'a MethodIr, names: Option<&'a S>) -> Self {
        Self {
            ir,
            names,
            position: Vec::new(),
            widths: Vec::new(),
            succs: Vec::new(),
            catches: Vec::new(),
        }
    }

    fn run(mut self) -> Check {
        self.structure()?;
        self.externs()?;
        self.extern_fields()?;
        self.definitions()?;
        self.edges()?;
        self.phis_and_handlers()?;
        self.positions()?;
        self.widths()?;
        self.dominance()?;
        self.bindings()
    }

    fn has_value(&self, v: ValueId) -> bool {
        v.index() < self.ir.values.len()
    }

    fn has_block(&self, b: BlockId) -> bool {
        b.index() < self.ir.blocks.len()
    }

    /// The first of `blocks` that names no block.
    fn missing_block(&self, mut blocks: impl Iterator<Item = BlockId>) -> Option<BlockId> {
        blocks.find(|&t| !self.has_block(t))
    }

    // ---- structure ----

    fn structure(&mut self) -> Check {
        let ir = self.ir;
        if ir.blocks.is_empty() {
            return Err(VerifyError::NoBlocks);
        }
        if !self.has_block(ir.entry) {
            return Err(VerifyError::EntryOutOfRange {
                entry: ir.entry,
                blocks: ir.blocks.len(),
            });
        }
        for (t, table) in ir.switch_tables.iter().enumerate() {
            let table_id = SwitchId(t as u32);
            for (i, case) in table.cases.iter().enumerate() {
                if !self.has_block(case.target) {
                    return Err(VerifyError::SwitchTargetOutOfRange {
                        table: table_id,
                        target: case.target,
                    });
                }
                let prev = i.checked_sub(1).and_then(|p| table.cases.get(p));
                if prev.is_some_and(|p| p.key >= case.key) {
                    return Err(VerifyError::SwitchKeysNotAscending {
                        table: table_id,
                        index: i,
                    });
                }
            }
        }
        for (d, data) in ir.array_data.iter().enumerate() {
            let w = data.element_width;
            if !matches!(w, 1 | 2 | 4 | 8) || data.data.len() % usize::from(w) != 0 {
                return Err(VerifyError::BadArrayData {
                    data: ArrayDataId(d as u32),
                    element_width: w,
                    len: data.data.len(),
                });
            }
        }
        for (b, blk) in blocks(self.ir) {
            let targets: [Option<BlockId>; 2] = match blk.term {
                Terminator::Goto(t) => [Some(t), None],
                Terminator::If { then_, else_, .. } => [Some(then_), Some(else_)],
                Terminator::Switch { default, table, .. } => {
                    if ir.switch_table(table).is_none() {
                        return Err(VerifyError::SwitchOutOfRange { block: b, table });
                    }
                    [Some(default), None]
                }
                Terminator::Return(_) | Terminator::Throw(_) | Terminator::Unreachable => {
                    [None, None]
                }
            };
            let missing = [
                (
                    "terminator",
                    self.missing_block(targets.iter().flatten().copied()),
                ),
                (
                    "catches",
                    self.missing_block(blk.catches.iter().map(|c| c.handler)),
                ),
                (
                    "succs",
                    self.missing_block(blk.succs.iter().map(|s| s.block)),
                ),
                (
                    "preds",
                    self.missing_block(blk.preds.iter().map(|p| p.block)),
                ),
            ];
            if let Some((site, target)) = missing.into_iter().find_map(|(s, t)| Some((s, t?))) {
                return Err(VerifyError::BlockOutOfRange {
                    block: b,
                    target,
                    site,
                });
            }
            if let Some(value) = blk
                .term
                .uses()
                .into_iter()
                .flatten()
                .find(|&v| !self.has_value(v))
            {
                return Err(VerifyError::ValueOutOfRange {
                    value,
                    block: Some(b),
                    inst: None,
                });
            }
        }

        // Every instruction listed exactly once, by the block it names.
        let mut listed_by = vec![NONE; ir.insts.len()];
        self.position = vec![NONE; ir.insts.len()];
        for (b, blk) in blocks(self.ir) {
            for (pos, &i) in blk.insts.iter().enumerate() {
                let Some(inst) = ir.inst(i) else {
                    return Err(VerifyError::InstOutOfRange { block: b, inst: i });
                };
                match listed_by.get_mut(i.index()) {
                    Some(slot) if *slot == NONE => *slot = b.0,
                    Some(slot) => {
                        return Err(VerifyError::InstListedTwice {
                            inst: i,
                            first: BlockId(*slot),
                            second: b,
                        });
                    }
                    None => {}
                }
                if let Some(slot) = self.position.get_mut(i.index()) {
                    *slot = pos as u32;
                }
                if inst.block != b {
                    return Err(VerifyError::InstInWrongBlock {
                        inst: i,
                        listed_in: b,
                        block: inst.block,
                    });
                }
            }
        }
        if let Some((i, inst)) = ir
            .insts
            .iter()
            .enumerate()
            .find(|&(i, _)| listed_by.get(i) == Some(&NONE))
        {
            return Err(VerifyError::InstNotListed {
                inst: InstId(i as u32),
                block: inst.block,
            });
        }

        // Operands, payloads and operation forms.
        for (b, blk) in blocks(self.ir) {
            for (i, inst) in listed(self.ir, blk) {
                let out_of_range = |value| VerifyError::ValueOutOfRange {
                    value,
                    block: Some(b),
                    inst: Some(i),
                };
                for v in inst
                    .op
                    .dst()
                    .into_iter()
                    .chain(inst.op.fixed_uses().into_iter().flatten())
                {
                    if !self.has_value(v) {
                        return Err(out_of_range(v));
                    }
                }
                if let Some(ops) = inst.op.list() {
                    let Some(list) = ops.range().and_then(|r| ir.operands.get(r)) else {
                        return Err(VerifyError::OperandsOutOfPool {
                            block: b,
                            inst: i,
                            operands: ops,
                            pool: ir.operands.len(),
                        });
                    };
                    if let Some(&v) = list.iter().find(|&&v| !self.has_value(v)) {
                        return Err(out_of_range(v));
                    }
                }
                match inst.op {
                    Op::FillArrayData { data, .. } if ir.array_data_at(data).is_none() => {
                        return Err(VerifyError::ArrayDataOutOfRange {
                            block: b,
                            inst: i,
                            data,
                        });
                    }
                    Op::Binary { op, kind, .. }
                        if op.is_integral_only()
                            && matches!(kind, NumKind::Float | NumKind::Double) =>
                    {
                        return Err(VerifyError::IntegralOnlyOp {
                            block: b,
                            inst: i,
                            op,
                            kind,
                        });
                    }
                    Op::Invoke { kind, target, .. } => {
                        let fits = match target {
                            InvokeTarget::Polymorphic { .. } => kind == InvokeKind::Polymorphic,
                            InvokeTarget::CallSite(_) => kind == InvokeKind::Custom,
                            InvokeTarget::Method(_) | InvokeTarget::Extern(_) => {
                                !matches!(kind, InvokeKind::Polymorphic | InvokeKind::Custom)
                            }
                        };
                        if !fits {
                            return Err(VerifyError::InvokeTargetMismatch {
                                block: b,
                                inst: i,
                                kind,
                            });
                        }
                        if let InvokeTarget::Extern(id) = target {
                            if ir.extern_method(id).is_none() {
                                return Err(VerifyError::ExternOutOfRange {
                                    block: b,
                                    inst: i,
                                    id,
                                    externs: ir.externs.len(),
                                });
                            }
                        }
                    }
                    Op::StaticGet {
                        field: FieldTarget::Extern(id),
                        ..
                    } if ir.extern_field(id).is_none() => {
                        return Err(VerifyError::ExternFieldOutOfRange {
                            block: b,
                            inst: i,
                            id,
                            fields: ir.extern_fields.len(),
                        });
                    }
                    Op::Const {
                        value: ConstValue::Text(text),
                        ..
                    } if ir.text(text).is_none() => {
                        return Err(VerifyError::TextOutOfRange {
                            block: b,
                            inst: i,
                            text,
                            texts: ir.texts.len(),
                        });
                    }
                    _ => {}
                }
            }
        }
        if let Some(&value) = ir.params.iter().find(|&&v| !self.has_value(v)) {
            return Err(VerifyError::ValueOutOfRange {
                value,
                block: None,
                inst: None,
            });
        }
        Ok(())
    }

    // ---- 9: texts and externs ----

    /// With symbols: every entry of `externs` names a class type, a name and a well-formed
    /// method descriptor (rule 9; the indices are checked with the structure).
    fn externs(&self) -> Check {
        let Some(names) = self.names else {
            return Ok(());
        };
        for (k, e) in self.ir.externs.iter().enumerate() {
            let id = ExternId(k as u32);
            let desc = names.type_desc(e.class).ok_or(VerifyError::UnknownSymbol {
                what: "type",
                id: e.class.0,
            })?;
            if !(desc.len() > 2 && desc.starts_with('L') && desc.ends_with(';')) {
                return Err(VerifyError::BadExtern {
                    id,
                    what: "class is not a class type",
                });
            }
            if e.name.is_empty() {
                return Err(VerifyError::BadExtern {
                    id,
                    what: "empty name",
                });
            }
            if split_method_descriptor(&e.descriptor).is_none() {
                return Err(VerifyError::BadExtern {
                    id,
                    what: "malformed descriptor",
                });
            }
        }
        Ok(())
    }

    /// With symbols: every entry of `extern_fields` names a class type, a name and a
    /// well-formed field descriptor (rule 9; the indices are checked with the structure).
    fn extern_fields(&self) -> Check {
        let Some(names) = self.names else {
            return Ok(());
        };
        for (k, e) in self.ir.extern_fields.iter().enumerate() {
            let id = ExternFieldId(k as u32);
            let desc = names.type_desc(e.class).ok_or(VerifyError::UnknownSymbol {
                what: "type",
                id: e.class.0,
            })?;
            if !(desc.len() > 2 && desc.starts_with('L') && desc.ends_with(';')) {
                return Err(VerifyError::BadExternField {
                    id,
                    what: "class is not a class type",
                });
            }
            if e.name.is_empty() {
                return Err(VerifyError::BadExternField {
                    id,
                    what: "empty name",
                });
            }
            if !e.descriptor_is_well_formed() {
                return Err(VerifyError::BadExternField {
                    id,
                    what: "malformed descriptor",
                });
            }
        }
        Ok(())
    }

    // ---- 1: definitions ----

    fn definitions(&self) -> Check {
        let ir = self.ir;
        for (v, value) in ir.values.iter().enumerate() {
            let v = ValueId(v as u32);
            let ok = match value.def {
                Def::Param(k) => ir.params.get(usize::from(k)) == Some(&v),
                Def::Inst(i) | Def::Phi(i) | Def::Exception(i) => ir.inst(i).is_some_and(|inst| {
                    expected_def(i, &inst.op) == Some(value.def) && inst.op.dst() == Some(v)
                }),
            };
            if !ok {
                return Err(VerifyError::DefMismatch {
                    value: v,
                    def: value.def,
                });
            }
        }
        for (i, inst) in ir.insts.iter().enumerate() {
            let i = InstId(i as u32);
            if let (Some(dst), Some(def)) = (inst.op.dst(), expected_def(i, &inst.op)) {
                let found = ir.value(dst).map(|v| v.def);
                if found != Some(def) {
                    return Err(VerifyError::DefinedElsewhere {
                        value: dst,
                        inst: i,
                        block: inst.block,
                        def: found.unwrap_or(def),
                    });
                }
            }
        }
        for (k, &v) in ir.params.iter().enumerate() {
            let ok =
                u16::try_from(k).is_ok_and(|k| ir.value(v).map(|x| x.def) == Some(Def::Param(k)));
            if !ok {
                return Err(VerifyError::ParamMismatch { index: k, value: v });
            }
        }
        Ok(())
    }

    // ---- 4: edges ----

    fn edges(&mut self) -> Check {
        let ir = self.ir;
        let mut succs = core::mem::take(&mut self.succs);
        for (b, blk) in blocks(self.ir) {
            if blk.term == Terminator::Unreachable {
                return Err(VerifyError::PlaceholderTerminator { block: b });
            }
            self.catch_order(b, blk)?;
            succs.clear();
            if let Err(table) = derive_succs(
                &blk.term,
                blk.term_at,
                &blk.catches,
                &ir.switch_tables,
                &mut succs,
            ) {
                return Err(VerifyError::SwitchOutOfRange { block: b, table });
            }
            let len = succs.len().max(blk.succs.len());
            if let Some(index) = (0..len).find(|&i| succs.get(i) != blk.succs.get(i)) {
                return Err(VerifyError::SuccsMismatch {
                    block: b,
                    index,
                    expected: succs.get(index).copied(),
                    found: blk.succs.get(index).copied(),
                });
            }
        }
        self.succs = succs;

        // `preds` is the transpose of `succs`, compared as multisets.
        let mut expected: Vec<Vec<Pred>> = vec![Vec::new(); ir.blocks.len()];
        for (b, blk) in blocks(self.ir) {
            for s in &blk.succs {
                if let Some(list) = expected.get_mut(s.block.index()) {
                    list.push(Pred {
                        block: b,
                        edge: s.edge,
                    });
                }
            }
        }
        for ((b, blk), mut want) in blocks(self.ir).zip(expected) {
            let mut have = blk.preds.clone();
            want.sort_by_key(|p| pred_key(*p));
            have.sort_by_key(|p| pred_key(*p));
            if want != have {
                let first = want.iter().zip(&have).find(|(w, h)| w != h).map_or_else(
                    || {
                        if want.len() > have.len() {
                            want.get(have.len())
                        } else {
                            have.get(want.len())
                        }
                    },
                    |(w, h)| Some(if pred_key(*w) < pred_key(*h) { w } else { h }),
                );
                if let Some(&pred) = first {
                    return Err(VerifyError::PredsMismatch {
                        block: b,
                        pred,
                        expected: want.iter().filter(|&&p| p == pred).count(),
                        found: have.iter().filter(|&&p| p == pred).count(),
                    });
                }
            }
        }
        if let Some(&pred) = ir.block(ir.entry).and_then(|e| e.preds.first()) {
            return Err(VerifyError::EntryHasPreds {
                block: ir.entry,
                pred,
            });
        }

        let mut seen = vec![false; ir.blocks.len()];
        let mut stack = vec![ir.entry];
        if let Some(s) = seen.get_mut(ir.entry.index()) {
            *s = true;
        }
        while let Some(b) = stack.pop() {
            for s in ir.block(b).map_or(&[][..], |blk| blk.succs.as_slice()) {
                if let Some(flag) = seen.get_mut(s.block.index()) {
                    if !*flag {
                        *flag = true;
                        stack.push(s.block);
                    }
                }
            }
        }
        if let Some(b) = seen.iter().position(|&s| !s) {
            return Err(VerifyError::UnreachableBlock {
                block: BlockId(b as u32),
            });
        }
        Ok(())
    }

    /// The catches of `blk` have distinct types and a catch-all only at the end. The
    /// first broken position is reported, a repeated type before a catch after the
    /// catch-all at the same position; a sorted copy finds repeats in `O(K log K)`.
    fn catch_order(&mut self, b: BlockId, blk: &Block) -> Check {
        let catches = &blk.catches;
        work::tick(catches.len());
        let scratch = &mut self.catches;
        scratch.clear();
        scratch.extend(catches.iter().enumerate().map(|(i, c)| (c.ty, i as u32)));
        scratch.sort_unstable();
        // The first position whose type an earlier catch already has.
        let repeat = scratch
            .windows(2)
            .filter_map(|w| match w {
                [(t, _), (u, i)] if t == u => Some((*i as usize, *u)),
                _ => None,
            })
            .min_by_key(|&(i, _)| i);
        let after_all = catches
            .iter()
            .position(|c| c.ty.is_none())
            .map(|a| a + 1)
            .filter(|&k| k < catches.len());
        match (repeat, after_all) {
            (Some((index, ty)), Some(k)) if index <= k => Err(VerifyError::DuplicateCatch {
                block: b,
                index,
                ty,
            }),
            (_, Some(index)) => Err(VerifyError::CatchAfterCatchAll { block: b, index }),
            (Some((index, ty)), None) => Err(VerifyError::DuplicateCatch {
                block: b,
                index,
                ty,
            }),
            (None, None) => Ok(()),
        }
    }

    // ---- 3: phis and handlers ----

    fn phis_and_handlers(&self) -> Check {
        let ir = self.ir;
        for (b, blk) in blocks(self.ir) {
            let is_handler = blk.preds.iter().any(|p| p.edge.is_catch());
            let mut phis = 0usize;
            let mut seen_other = false;
            let mut exception: Option<(InstId, &Inst)> = None;
            for (pos, (i, inst)) in listed(self.ir, blk).enumerate() {
                if let Op::Phi { args, .. } = inst.op {
                    if seen_other {
                        return Err(VerifyError::PhiAfterNonPhi { block: b, inst: i });
                    }
                    if blk.preds.is_empty() {
                        return Err(VerifyError::PhiWithoutPredecessors { block: b, inst: i });
                    }
                    phis += 1;
                    if args.len() != blk.preds.len() {
                        return Err(VerifyError::PhiArity {
                            block: b,
                            inst: i,
                            args: args.len(),
                            preds: blk.preds.len(),
                        });
                    }
                    continue;
                }
                seen_other = true;
                if inst.op.is_exception() {
                    if !is_handler {
                        return Err(VerifyError::ExceptionOutsideHandler { block: b, inst: i });
                    }
                    if pos != phis || exception.is_some() {
                        return Err(VerifyError::ExceptionMisplaced {
                            block: b,
                            inst: i,
                            position: pos,
                            phis,
                        });
                    }
                    exception = Some((i, inst));
                }
            }
            if !is_handler {
                continue;
            }
            if let Some(&pred) = blk.preds.iter().find(|p| !p.edge.is_catch()) {
                return Err(VerifyError::HandlerEnteredNormally { block: b, pred });
            }
            let Some((i, inst)) = exception else {
                return Err(VerifyError::ExceptionMissing { block: b });
            };
            let Some(value) = inst.op.dst() else { continue };
            let found = ir.value(value).map_or(TypeHint::Unknown, |v| v.hint);
            let first = blk
                .preds
                .iter()
                .find_map(|p| match p.edge {
                    EdgeKind::Catch(t) => Some(t),
                    _ => None,
                })
                .flatten();
            let single = blk.preds.iter().all(|p| p.edge == EdgeKind::Catch(first));
            let expected = match (single, first) {
                (false, _) => Some(TypeHint::Ref),
                (true, Some(t)) => Some(TypeHint::Exact(t)),
                (true, None) => None,
            };
            let ok = match expected {
                Some(h) => found == h,
                None => match found {
                    TypeHint::Exact(t) => self
                        .names
                        .is_none_or(|n| n.type_desc(t) == Some("Ljava/lang/Throwable;")),
                    _ => false,
                },
            };
            if !ok {
                return Err(VerifyError::ExceptionHint {
                    block: b,
                    inst: i,
                    value,
                    found,
                    expected,
                });
            }
        }
        Ok(())
    }

    // ---- 7: positions ----

    fn positions(&self) -> Check {
        let ir = self.ir;
        let units = ir.meta.units;
        // Per block: its start, its id and whether it leads into another block with the
        // same start (covers no code and falls through to it).
        let mut starts: Vec<(u32, BlockId, bool)> = Vec::with_capacity(ir.blocks.len());
        for (b, blk) in blocks(self.ir) {
            if blk.start.0 >= units {
                return Err(VerifyError::BlockStartOutOfCode {
                    block: b,
                    start: blk.start,
                    units,
                });
            }
            if blk.term_at.is_none() && !matches!(blk.term, Terminator::Goto(_)) {
                return Err(VerifyError::MissingTermPosition { block: b });
            }
            if let Some(at) = blk.term_at {
                if at.0 >= units {
                    return Err(VerifyError::TermOutOfCode {
                        block: b,
                        at,
                        units,
                    });
                }
            }
            let mut covers_code = blk.term_at.is_some();
            for (i, inst) in listed(self.ir, blk) {
                if inst.at.0 >= units {
                    return Err(VerifyError::InstOutOfCode {
                        block: b,
                        inst: i,
                        at: inst.at,
                        units,
                    });
                }
                covers_code |= !inst.op.is_phi() && !inst.op.is_exception();
            }
            let leads = !covers_code
                && match blk.term {
                    Terminator::Goto(t) => {
                        t != b && ir.block(t).is_some_and(|target| target.start == blk.start)
                    }
                    _ => false,
                };
            starts.push((blk.start.0, b, leads));
        }
        starts.sort_unstable_by_key(|&(start, b, _)| (start, b));
        // Among the blocks with one start, exactly one does not lead into another.
        for group in starts.chunk_by(|x, y| x.0 == y.0) {
            let mut last = group.iter().filter(|x| !x.2);
            let pair = match (last.next(), last.next()) {
                (Some(a), Some(b)) => Some((a, b)),
                (None, _) => group.first().zip(group.get(1)),
                (Some(_), None) => None,
            };
            if let Some((&(start, other, _), &(_, block, _))) = pair {
                return Err(VerifyError::DuplicateStart {
                    block,
                    other,
                    start: CodeUnit(start),
                });
            }
        }
        Ok(())
    }

    // ---- 6: widths ----

    fn width_of_type(&self, t: TypeId) -> Result<Option<RegWidth>, VerifyError> {
        match self.names {
            None => Ok(None),
            Some(n) => {
                let desc = n.type_desc(t).ok_or(VerifyError::UnknownSymbol {
                    what: "type",
                    id: t.0,
                })?;
                Ok(RegWidth::of_descriptor(desc))
            }
        }
    }

    fn widths(&mut self) -> Check {
        let ir = self.ir;
        let mut widths = Vec::with_capacity(ir.values.len());
        for (v, value) in ir.values.iter().enumerate() {
            let v = ValueId(v as u32);
            let w = match value.hint {
                TypeHint::Unknown => return Err(VerifyError::UnknownHint { value: v }),
                TypeHint::Exact(t) => match (self.names, self.width_of_type(t)?) {
                    (Some(_), None) => {
                        return Err(VerifyError::HintWithoutWidth {
                            value: v,
                            hint: value.hint,
                        });
                    }
                    (_, w) => w,
                },
                hint => match hint.width() {
                    Some(w) => Some(w),
                    None => return Err(VerifyError::HintWithoutWidth { value: v, hint }),
                },
            };
            widths.push(w);
        }
        self.widths = widths;

        for (b, blk) in blocks(self.ir) {
            for (i, inst) in listed(self.ir, blk) {
                self.inst_widths(b, i, inst)?;
            }
            let at = |v: ValueId, role| (v, role, RegWidth::Single);
            let single: [Option<(ValueId, &'static str, RegWidth)>; 2] = match blk.term {
                Terminator::If { lhs, rhs, .. } => {
                    [Some(at(lhs, "lhs")), rhs.map(|r| at(r, "rhs"))]
                }
                Terminator::Switch { key, .. } => [Some(at(key, "key")), None],
                Terminator::Throw(v) => [Some(at(v, "thrown")), None],
                Terminator::Return(_) | Terminator::Goto(_) | Terminator::Unreachable => {
                    [None, None]
                }
            };
            for (v, role, w) in single.into_iter().flatten() {
                self.expect(v, w, b, None, role, None)?;
            }
            if let Terminator::Return(value) = blk.term {
                self.return_width(b, value)?;
            }
        }
        self.param_widths()
    }

    fn width(&self, v: ValueId) -> Option<RegWidth> {
        self.widths.get(v.index()).copied().flatten()
    }

    fn expect(
        &self,
        value: ValueId,
        expected: RegWidth,
        block: BlockId,
        inst: Option<InstId>,
        role: &'static str,
        index: Option<u32>,
    ) -> Check {
        match self.width(value) {
            Some(found) if found != expected => Err(VerifyError::WidthMismatch {
                value,
                block,
                inst,
                role,
                index,
                expected,
                found,
            }),
            _ => Ok(()),
        }
    }

    fn inst_widths(&self, b: BlockId, i: InstId, inst: &Inst) -> Check {
        use RegWidth::{Pair, Single};
        let e =
            |v: ValueId, w: RegWidth, role: &'static str| self.expect(v, w, b, Some(i), role, None);
        match inst.op {
            Op::Const {
                dst,
                value: ConstValue::Text(_),
            } => {
                self.text_hint(b, i, dst)?;
                e(dst, Single, "dst")
            }
            Op::Const { dst, value } => e(dst, value.width(), "dst"),
            Op::Phi { dst, args } => {
                let list = self.ir.operands_of(args);
                let reference = self
                    .width(dst)
                    .or_else(|| list.iter().find_map(|&a| self.width(a)));
                if let Some(w) = reference {
                    e(dst, w, "dst")?;
                    for (k, &a) in list.iter().enumerate() {
                        self.expect(a, w, b, Some(i), "phi arg", Some(k as u32))?;
                    }
                }
                Ok(())
            }
            Op::Unary { dst, op, src } => {
                e(
                    src,
                    RegWidth::of_prim(op.operand()).unwrap_or(Single),
                    "src",
                )?;
                e(dst, RegWidth::of_prim(op.result()).unwrap_or(Single), "dst")
            }
            Op::Binary {
                dst,
                op,
                kind,
                lhs,
                rhs,
            } => {
                e(lhs, kind.width(), "lhs")?;
                e(
                    rhs,
                    if op.is_shift() { Single } else { kind.width() },
                    "rhs",
                )?;
                e(dst, kind.width(), "dst")
            }
            Op::Compare { dst, op, lhs, rhs } => {
                let w = RegWidth::of_prim(op.operand()).unwrap_or(Pair);
                e(lhs, w, "lhs")?;
                e(rhs, w, "rhs")?;
                e(dst, Single, "dst")
            }
            Op::InstanceOf { dst, obj, .. } | Op::CheckCast { dst, obj, .. } => {
                e(obj, Single, "obj")?;
                e(dst, Single, "dst")
            }
            Op::ArrayLength { dst, array } => {
                e(array, Single, "array")?;
                e(dst, Single, "dst")
            }
            Op::Exception { dst } | Op::NewInstance { dst, .. } => e(dst, Single, "dst"),
            Op::NewArray { dst, len, .. } => {
                e(len, Single, "len")?;
                e(dst, Single, "dst")
            }
            Op::FilledNewArray { dst, elems, .. } => {
                for (k, &v) in self.ir.operands_of(elems).iter().enumerate() {
                    self.expect(v, Single, b, Some(i), "elem", Some(k as u32))?;
                }
                dst.map_or(Ok(()), |d| e(d, Single, "dst"))
            }
            Op::FillArrayData { array, .. } => e(array, Single, "array"),
            Op::ArrayGet {
                dst,
                kind,
                array,
                index,
            } => {
                e(array, Single, "array")?;
                e(index, Single, "index")?;
                e(dst, kind.width(), "dst")
            }
            Op::ArrayPut {
                kind,
                array,
                index,
                value,
            } => {
                e(array, Single, "array")?;
                e(index, Single, "index")?;
                e(value, kind.width(), "value")
            }
            Op::InstanceGet {
                dst,
                kind,
                obj,
                field,
            } => {
                self.field_kind(b, i, field, kind)?;
                e(obj, Single, "obj")?;
                e(dst, kind.width(), "dst")
            }
            Op::InstancePut {
                kind,
                obj,
                field,
                value,
            } => {
                self.field_kind(b, i, field, kind)?;
                e(obj, Single, "obj")?;
                e(value, kind.width(), "value")
            }
            Op::StaticGet { dst, kind, field } => {
                match field {
                    FieldTarget::Field(field) => self.field_kind(b, i, field, kind)?,
                    FieldTarget::Extern(id) => self.extern_field_kind(b, i, id, kind)?,
                }
                e(dst, kind.width(), "dst")
            }
            Op::StaticPut { kind, field, value } => {
                self.field_kind(b, i, field, kind)?;
                e(value, kind.width(), "value")
            }
            Op::Invoke {
                dst,
                kind,
                target,
                args,
            } => self.invoke_widths(b, i, dst, kind, target, args),
            Op::MonitorEnter { obj } | Op::MonitorExit { obj } => e(obj, Single, "obj"),
        }
    }

    /// With symbols: field `field` exists and an access of kind `kind` fits its type, by
    /// category as ART's verifier and the lifter check it: wide for `J` and `D`, object
    /// for a class or array, narrow for the other primitives.
    fn field_kind(&self, b: BlockId, i: InstId, field: FieldId, kind: ElemKind) -> Check {
        let Some(names) = self.names else {
            return Ok(());
        };
        let sym = names.field(field).ok_or(VerifyError::UnknownSymbol {
            what: "field",
            id: field.0,
        })?;
        let desc = names.type_desc(sym.ty).ok_or(VerifyError::UnknownSymbol {
            what: "type",
            id: sym.ty.0,
        })?;
        let fits = match desc.as_bytes().first() {
            Some(b'J' | b'D') => kind == ElemKind::Wide,
            Some(b'L' | b'[') => kind == ElemKind::Object,
            Some(b'Z' | b'B' | b'S' | b'C' | b'I' | b'F') => {
                !matches!(kind, ElemKind::Wide | ElemKind::Object)
            }
            _ => false,
        };
        if fits {
            return Ok(());
        }
        Err(VerifyError::FieldKindMismatch {
            block: b,
            inst: i,
            field,
            kind,
        })
    }

    /// With symbols: an extern field read's kind fits its entry's descriptor, as
    /// [`field_kind`](Self::field_kind) checks a field's.
    fn extern_field_kind(&self, b: BlockId, i: InstId, id: ExternFieldId, kind: ElemKind) -> Check {
        if self.names.is_none() {
            return Ok(());
        }
        let Some(e) = self.ir.extern_field(id) else {
            return Ok(());
        };
        let fits = match e.descriptor.as_bytes().first() {
            Some(b'J' | b'D') => kind == ElemKind::Wide,
            Some(b'L' | b'[') => kind == ElemKind::Object,
            Some(b'Z' | b'B' | b'S' | b'C' | b'I' | b'F') => {
                !matches!(kind, ElemKind::Wide | ElemKind::Object)
            }
            _ => false,
        };
        if fits {
            return Ok(());
        }
        Err(VerifyError::ExternFieldKindMismatch {
            block: b,
            inst: i,
            id,
            kind,
        })
    }

    /// With symbols: a `Text` constant's value is hinted `Exact(Ljava/lang/String;)` or
    /// `Ref` (rule 9).
    fn text_hint(&self, b: BlockId, i: InstId, dst: ValueId) -> Check {
        let Some(names) = self.names else {
            return Ok(());
        };
        let Some(value) = self.ir.value(dst) else {
            return Ok(());
        };
        let ok = match value.hint {
            TypeHint::Ref => true,
            TypeHint::Exact(t) => names.type_desc(t) == Some("Ljava/lang/String;"),
            _ => false,
        };
        if ok {
            return Ok(());
        }
        Err(VerifyError::TextHint {
            block: b,
            inst: i,
            value: dst,
            found: value.hint,
        })
    }

    /// With symbols: an `Extern` call's arguments and result against its entry's
    /// descriptor, a receiver first unless the call is static.
    fn extern_widths(
        &self,
        b: BlockId,
        i: InstId,
        dst: Option<ValueId>,
        kind: InvokeKind,
        id: ExternId,
        args: Operands,
    ) -> Check {
        let Some(e) = self.ir.extern_method(id) else {
            return Ok(());
        };
        let Some((params, ret)) = split_method_descriptor(&e.descriptor) else {
            return Err(VerifyError::BadExtern {
                id,
                what: "malformed descriptor",
            });
        };
        let receiver = kind != InvokeKind::Static;
        let list = self.ir.operands_of(args);
        let expected = params.len() + usize::from(receiver);
        if list.len() != expected {
            return Err(VerifyError::InvokeArgCount {
                block: b,
                inst: i,
                args: list.len(),
                expected,
            });
        }
        let mut list = list.iter().enumerate();
        if receiver {
            if let Some((k, &v)) = list.next() {
                self.expect(v, RegWidth::Single, b, Some(i), "arg", Some(k as u32))?;
            }
        }
        for ((k, &v), p) in list.zip(params) {
            if let Some(w) = RegWidth::of_descriptor(p) {
                self.expect(v, w, b, Some(i), "arg", Some(k as u32))?;
            }
        }
        if let Some(d) = dst {
            match RegWidth::of_descriptor(ret) {
                Some(w) => self.expect(d, w, b, Some(i), "dst", None)?,
                None => {
                    return Err(VerifyError::ResultOfVoid {
                        block: b,
                        inst: i,
                        value: d,
                    });
                }
            }
        }
        Ok(())
    }

    fn invoke_widths(
        &self,
        b: BlockId,
        i: InstId,
        dst: Option<ValueId>,
        kind: InvokeKind,
        target: InvokeTarget,
        args: Operands,
    ) -> Check {
        let Some(names) = self.names else {
            return Ok(());
        };
        let (proto, receiver) = match target {
            InvokeTarget::Method(m) => (method_proto_of(names, m)?, kind != InvokeKind::Static),
            InvokeTarget::Polymorphic { method, proto } => {
                method_proto_of(names, method)?;
                (proto, true)
            }
            InvokeTarget::CallSite(_) => return Ok(()),
            InvokeTarget::Extern(id) => return self.extern_widths(b, i, dst, kind, id, args),
        };
        let (ret, params) = proto_of(names, proto)?;
        let list = self.ir.operands_of(args);
        let expected = params.len() + usize::from(receiver);
        if list.len() != expected {
            return Err(VerifyError::InvokeArgCount {
                block: b,
                inst: i,
                args: list.len(),
                expected,
            });
        }
        let mut list = list.iter().enumerate();
        if receiver {
            if let Some((k, &v)) = list.next() {
                self.expect(v, RegWidth::Single, b, Some(i), "arg", Some(k as u32))?;
            }
        }
        for ((k, &v), &p) in list.zip(params) {
            if let Some(w) = self.width_of_type(p)? {
                self.expect(v, w, b, Some(i), "arg", Some(k as u32))?;
            }
        }
        if let Some(d) = dst {
            match self.width_of_type(ret)? {
                Some(w) => self.expect(d, w, b, Some(i), "dst", None)?,
                None => {
                    return Err(VerifyError::ResultOfVoid {
                        block: b,
                        inst: i,
                        value: d,
                    });
                }
            }
        }
        Ok(())
    }

    fn return_width(&self, b: BlockId, value: Option<ValueId>) -> Check {
        let Some(names) = self.names else {
            return Ok(());
        };
        let (ret, _) = proto_of(names, method_proto_of(names, self.ir.method)?)?;
        match (self.width_of_type(ret)?, value) {
            (None, None) => Ok(()),
            (Some(w), Some(v)) => self.expect(v, w, b, None, "returned", None),
            (_, value) => Err(VerifyError::ReturnMismatch { block: b, value }),
        }
    }

    fn param_widths(&self) -> Check {
        let Some(names) = self.names else {
            return Ok(());
        };
        let ir = self.ir;
        let (_, proto_params) = proto_of(names, method_proto_of(names, ir.method)?)?;
        let n = proto_params.len();
        let has_this = match ir.params.len() {
            p if p == n => false,
            p if Some(p) == n.checked_add(1) => true,
            p => {
                return Err(VerifyError::ParamCount {
                    params: p,
                    proto_params: n,
                });
            }
        };
        let mut expected: Vec<RegWidth> = Vec::with_capacity(ir.params.len());
        if has_this {
            expected.push(RegWidth::Single);
        }
        for &p in proto_params {
            expected.push(self.width_of_type(p)?.unwrap_or(RegWidth::Single));
        }
        let mut words = 0u32;
        for (k, (&v, &w)) in ir.params.iter().zip(&expected).enumerate() {
            self.expect(v, w, ir.entry, None, "param", Some(k as u32))?;
            words += u32::from(w.registers());
        }
        if words != u32::from(ir.meta.ins) {
            return Err(VerifyError::InsMismatch {
                ins: ir.meta.ins,
                param_words: words,
            });
        }
        Ok(())
    }

    // ---- 2: dominance ----

    // ---- 8: local bindings ----

    fn bindings(&self) -> Check {
        let ir = self.ir;
        let locals = &ir.meta.locals;
        if usize::try_from(ir.locals_ended).map_or(true, |n| n > locals.len()) {
            return Err(VerifyError::TooManyLocalsEnded {
                count: ir.locals_ended,
                locals: locals.len(),
            });
        }
        let mut previous = None;
        for (binding, b) in ir.local_bindings.iter().enumerate() {
            work::tick(1);
            let range = locals
                .get(b.local.index())
                .ok_or(VerifyError::BindingUnknownLocal {
                    binding,
                    local: b.local,
                    locals: locals.len(),
                })?;
            if !self.has_value(b.value) {
                return Err(VerifyError::BindingUnknownValue {
                    binding,
                    value: b.value,
                });
            }
            if previous.is_some_and(|p| p >= b.key()) {
                return Err(VerifyError::BindingsUnsorted { binding });
            }
            previous = Some(b.key());
            let ty = range.ty.ok_or(VerifyError::BindingUntyped {
                binding,
                local: b.local,
            })?;
            if b.at < range.start || b.at >= range.end {
                return Err(VerifyError::BindingOutsideRange {
                    binding,
                    local: b.local,
                    at: b.at,
                    start: range.start,
                    end: range.end,
                });
            }
            if self.names.is_none() {
                continue;
            }
            let Some(expected) = self.width_of_type(ty)? else {
                return Err(VerifyError::BindingUntyped {
                    binding,
                    local: b.local,
                });
            };
            if let Some(found) = self.width(b.value) {
                if found != expected {
                    return Err(VerifyError::BindingWidthMismatch {
                        binding,
                        local: b.local,
                        value: b.value,
                        expected,
                        found,
                    });
                }
            }
        }
        Ok(())
    }

    fn dominance(&self) -> Check {
        let ir = self.ir;
        // The half-block graph of the type docs: node `entry_of(b)` holds b's phis and
        // Exception and leaves by b's catch edges, node `rest_of(b)` holds the rest and
        // leaves by b's other edges.
        let mut graph = Graph::new();
        for (b, blk) in blocks(ir) {
            work::tick(blk.succs.len());
            graph.edge(rest_of(b));
            for s in blk.succs.iter().filter(|s| s.edge.is_catch()) {
                graph.edge(entry_of(s.block));
            }
            graph.close_node();
            for s in blk.succs.iter().filter(|s| !s.edge.is_catch()) {
                graph.edge(entry_of(s.block));
            }
            graph.close_node();
        }
        let dom = DomTree::of_graph(entry_of(ir.entry), &graph);
        for (b, blk) in blocks(self.ir) {
            for (i, inst) in listed(self.ir, blk) {
                let pos = self.position.get(i.index()).copied().unwrap_or(NONE);
                if let Op::Phi { args, .. } = inst.op {
                    for (&arg, &pred) in ir.operands_of(args).iter().zip(&blk.preds) {
                        self.phi_arg(&dom, b, i, arg, pred)?;
                    }
                    continue;
                }
                for v in ir.uses_of(inst) {
                    self.use_at(&dom, v, b, pos, Some(i))?;
                }
            }
            for v in blk.term.uses().into_iter().flatten() {
                self.use_at(&dom, v, b, NONE, None)?;
            }
        }
        Ok(())
    }

    /// The block and position of `v`'s defining instruction, `None` for a parameter.
    fn def_site(&self, v: ValueId) -> Option<(InstId, BlockId, u32)> {
        let i = self.ir.value(v)?.def.inst()?;
        let block = self.ir.inst(i)?.block;
        Some((
            i,
            block,
            self.position.get(i.index()).copied().unwrap_or(NONE),
        ))
    }

    /// The node of the half-block graph where the instruction `def` of `block` defines
    /// its value: the block's entry for a phi or `Exception`, its rest otherwise.
    fn def_node(&self, def: InstId, block: BlockId) -> BlockId {
        let at_entry = self
            .ir
            .inst(def)
            .is_some_and(|d| d.op.is_phi() || d.op.is_exception());
        if at_entry {
            entry_of(block)
        } else {
            rest_of(block)
        }
    }

    fn use_at(
        &self,
        dom: &DomTree,
        v: ValueId,
        b: BlockId,
        pos: u32,
        inst: Option<InstId>,
    ) -> Check {
        let Some((def, def_block, def_pos)) = self.def_site(v) else {
            return Ok(());
        };
        if def_block == b {
            if def_pos < pos {
                return Ok(());
            }
            return Err(VerifyError::UseBeforeDef {
                value: v,
                block: b,
                inst: inst.unwrap_or(def),
                def,
            });
        }
        if dom.dominates(self.def_node(def, def_block), rest_of(b)) {
            return Ok(());
        }
        // The definition's block dominates the use's exactly when its entry dominates the
        // use's entry; then the path that misses the definition leaves through a catch
        // edge of the definition's block.
        if dom.dominates(entry_of(def_block), entry_of(b)) {
            return Err(VerifyError::UseAcrossCatchEdge {
                value: v,
                block: b,
                inst,
                def_block,
            });
        }
        Err(VerifyError::UseNotDominated {
            value: v,
            block: b,
            inst,
            def_block,
        })
    }

    fn phi_arg(&self, dom: &DomTree, b: BlockId, phi: InstId, v: ValueId, pred: Pred) -> Check {
        let Some((def, def_block, _)) = self.def_site(v) else {
            return Ok(());
        };
        let p = pred.block;
        let at = if pred.edge.is_catch() {
            entry_of(p)
        } else {
            rest_of(p)
        };
        if dom.dominates(self.def_node(def, def_block), at) {
            return Ok(());
        }
        Err(VerifyError::PhiArgNotAvailable {
            value: v,
            block: b,
            inst: phi,
            pred,
            def_block,
        })
    }
}

/// The node of the half-block graph that holds `b`'s phis and `Exception`.
fn entry_of(b: BlockId) -> BlockId {
    BlockId(b.0.saturating_mul(2))
}

/// The node of the half-block graph that holds `b`'s other instructions and terminator.
fn rest_of(b: BlockId) -> BlockId {
    BlockId(b.0.saturating_mul(2).saturating_add(1))
}

/// The return type and parameter types of prototype `p`.
fn proto_of<S: SymbolNames + ?Sized>(
    names: &S,
    p: ProtoId,
) -> Result<(TypeId, &[TypeId]), VerifyError> {
    names.proto(p).ok_or(VerifyError::UnknownSymbol {
        what: "proto",
        id: p.0,
    })
}

/// The prototype of method `m`.
fn method_proto_of<S: SymbolNames + ?Sized>(
    names: &S,
    m: MethodId,
) -> Result<ProtoId, VerifyError> {
    names
        .method(m)
        .map(|s| s.proto)
        .ok_or(VerifyError::UnknownSymbol {
            what: "method",
            id: m.0,
        })
}

/// Every block with its id.
fn blocks(ir: &MethodIr) -> impl Iterator<Item = (BlockId, &Block)> {
    ir.blocks
        .iter()
        .enumerate()
        .map(|(b, blk)| (BlockId(b as u32), blk))
}

/// The instructions `blk` lists that exist, with their ids.
fn listed<'a>(ir: &'a MethodIr, blk: &'a Block) -> impl Iterator<Item = (InstId, &'a Inst)> + 'a {
    blk.insts
        .iter()
        .filter_map(move |&i| ir.inst(i).map(|inst| (i, inst)))
}

/// The definition an instruction gives its destination.
fn expected_def(i: InstId, op: &Op) -> Option<Def> {
    op.dst()?;
    Some(match op {
        Op::Phi { .. } => Def::Phi(i),
        Op::Exception { .. } => Def::Exception(i),
        _ => Def::Inst(i),
    })
}

/// A total order on edges, for comparing predecessor lists as multisets.
fn pred_key(p: Pred) -> (u32, u8, i64) {
    let (tag, payload) = match p.edge {
        EdgeKind::Fallthrough => (0, 0),
        EdgeKind::Jump => (1, 0),
        EdgeKind::IfTrue => (2, 0),
        EdgeKind::IfFalse => (3, 0),
        EdgeKind::Switch(k) => (4, i64::from(k)),
        EdgeKind::SwitchDefault => (5, 0),
        EdgeKind::Catch(None) => (6, -1),
        EdgeKind::Catch(Some(t)) => (6, i64::from(t.0)),
    };
    (p.block.0, tag, payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::IrBuilder;
    use crate::meta::MethodMeta;
    use crate::op::ConstValue;

    fn meta(units: u32) -> MethodMeta {
        MethodMeta {
            units,
            ..MethodMeta::default()
        }
    }

    #[test]
    fn many_catches_on_one_block_take_linear_steps() {
        let k = 65_536u32;
        let mut b = IrBuilder::new(MethodId(0), meta(8));
        let blk = b.new_block(CodeUnit(0));
        let h = b.new_block(CodeUnit(4));
        b.set_term(blk, Terminator::Return(None), Some(CodeUnit(0)));
        for t in 0..k {
            b.add_catch(blk, Some(TypeId(t)), h);
        }
        let exc = b.new_value(TypeHint::Ref);
        b.push_inst(h, Op::Exception { dst: exc }, CodeUnit(4));
        b.set_term(h, Terminator::Throw(exc), Some(CodeUnit(4)));
        let mut ir = b.finish().unwrap();
        work::take();
        verify(&ir).unwrap();
        let steps = work::take();
        assert!(steps <= 8 * u64::from(k), "{steps} steps for {k} catches");
        // A repeat far into the list is still found, at its position.
        ir.blocks[0].catches[60_000].ty = Some(TypeId(17));
        assert_eq!(
            verify(&ir),
            Err(VerifyError::DuplicateCatch {
                block: BlockId(0),
                index: 60_000,
                ty: Some(TypeId(17))
            })
        );
    }

    #[test]
    fn a_long_try_range_verifies_in_linear_steps() {
        // B0 -> ... -> B(n-1) -> R, each Bi defining a constant and throwing into H.
        let n = 32_000u32;
        let mut b = IrBuilder::new(MethodId(0), meta(2 * n + 4));
        let blocks: Vec<BlockId> = (0..n).map(|i| b.new_block(CodeUnit(2 * i))).collect();
        let ret = b.new_block(CodeUnit(2 * n));
        let h = b.new_block(CodeUnit(2 * n + 2));
        let mut last = None;
        for (i, &blk) in blocks.iter().enumerate() {
            let v = b.new_value(TypeHint::Int32);
            let op = Op::Const {
                dst: v,
                value: ConstValue::I32(i as i32),
            };
            b.push_inst(blk, op, CodeUnit(2 * i as u32));
            b.add_catch(blk, None, h);
            let next = blocks.get(i + 1).copied().unwrap_or(ret);
            b.set_term(
                blk,
                Terminator::Goto(next),
                Some(CodeUnit(2 * i as u32 + 1)),
            );
            last = Some(v);
        }
        b.set_term(ret, Terminator::Return(last), Some(CodeUnit(2 * n)));
        // Catch-all only: the caught value is a Throwable.
        let exc = b.new_value(TypeHint::Exact(TypeId(0)));
        b.push_inst(h, Op::Exception { dst: exc }, CodeUnit(2 * n + 2));
        b.set_term(h, Terminator::Throw(exc), Some(CodeUnit(2 * n + 2)));
        let ir = b.finish().unwrap();
        work::take();
        verify(&ir).unwrap();
        let steps = work::take();
        assert!(steps <= 32 * u64::from(n), "{steps} steps for {n} blocks");
    }
}
