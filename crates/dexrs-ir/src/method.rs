//! The IR of one method.

use dexrs_insn::CodeUnit;
use dexrs_model::MethodId;

use crate::block::Block;
use crate::ids::{ArrayDataId, BlockId, InstId, LocalRangeId, SwitchId, ValueId};
use crate::meta::{LocalRange, MethodMeta};
use crate::op::{ArrayData, Inst, Operands, SwitchTable};
use crate::value::Value;

/// The SSA form of one method: one arena of blocks, instructions, values and operand
/// lists, all addressed by dense ids.
///
/// There are no pointers: every reference is an index into one of the vectors here or
/// into a side table computed from them ([`DomTree`](crate::DomTree),
/// [`Loops`](crate::Loops)). [`IrBuilder`](crate::IrBuilder) builds a method and
/// [`verify`](crate::verify()) checks the invariants of `docs/IR.md` §4 on it. Passes
/// never change its shape; they key side tables by its ids.
///
/// The accessors return `None` (or an empty slice) for an id the method does not hold,
/// so code that walks an unverified method does not panic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MethodIr {
    /// The method, as a program-wide id of `dexrs-model`.
    pub method: MethodId,
    /// The entry block, which has no predecessors.
    pub entry: BlockId,
    /// The blocks; a [`BlockId`] indexes this.
    pub blocks: Vec<Block>,
    /// The instructions; an [`InstId`] indexes this. Every instruction is listed by
    /// exactly one block.
    pub insts: Vec<Inst>,
    /// The SSA values; a [`ValueId`] indexes this.
    pub values: Vec<Value>,
    /// The operand pool that [`Operands`] slice.
    pub operands: Vec<ValueId>,
    /// The switch tables; a [`SwitchId`] indexes this.
    pub switch_tables: Vec<SwitchTable>,
    /// The `fill-array-data` payloads; an [`ArrayDataId`] indexes this.
    pub array_data: Vec<ArrayData>,
    /// The incoming values in declaration order, `this` first for an instance method.
    /// Entry `k` is the value whose definition is [`Def::Param(k)`](crate::Def::Param).
    pub params: Vec<ValueId>,
    /// Registers, ins, outs, code length, try ranges and debug tables.
    pub meta: MethodMeta,
    /// The values the debug info's local variables hold: for each range of
    /// [`meta.locals`](MethodMeta::locals), the values it acquires, each with the code
    /// unit where it acquires it (`docs/IR.md` §6). Sorted by local, then position, then
    /// value; every value is live and has the width of its local's declared type.
    pub local_bindings: Vec<LocalBinding>,
    /// How many local ranges a write to their register, or to a register overlapping it,
    /// ended before their end because the value written cannot be bound to them
    /// (`docs/IR.md` §6). The method report shows it.
    pub locals_ended: u32,
}

/// A value that a local variable of the debug info holds: local `local` acquires `value`
/// at code unit `at`.
///
/// `at` is the start of the local's range for the value its register holds there, the
/// end of the instruction that writes the value into the register, or the start of the
/// block whose phi merges the value (`docs/IR.md` §6). One value may be bound to several
/// locals (a `move` renames, so `Object k = h;` binds `h`'s value to `k` too), and one
/// local to several values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LocalBinding {
    /// The local variable range.
    pub local: LocalRangeId,
    /// The value it holds from `at` on.
    pub value: ValueId,
    /// Where it acquires the value.
    pub at: CodeUnit,
}

impl LocalBinding {
    /// The order of [`MethodIr::local_bindings`]: by local, then position, then value.
    #[must_use]
    pub const fn key(&self) -> (LocalRangeId, CodeUnit, ValueId) {
        (self.local, self.at, self.value)
    }
}

impl MethodIr {
    /// Block `id`.
    #[must_use]
    pub fn block(&self, id: BlockId) -> Option<&Block> {
        self.blocks.get(id.index())
    }

    /// Instruction `id`.
    #[must_use]
    pub fn inst(&self, id: InstId) -> Option<&Inst> {
        self.insts.get(id.index())
    }

    /// Value `id`.
    #[must_use]
    pub fn value(&self, id: ValueId) -> Option<&Value> {
        self.values.get(id.index())
    }

    /// Switch table `id`.
    #[must_use]
    pub fn switch_table(&self, id: SwitchId) -> Option<&SwitchTable> {
        self.switch_tables.get(id.index())
    }

    /// Array payload `id`.
    #[must_use]
    pub fn array_data_at(&self, id: ArrayDataId) -> Option<&ArrayData> {
        self.array_data.get(id.index())
    }

    /// The values of the pool slice `ops`; empty when the slice does not lie inside the
    /// pool, which [`verify`](crate::verify()) rejects.
    #[must_use]
    pub fn operands_of(&self, ops: Operands) -> &[ValueId] {
        ops.range()
            .and_then(|r| self.operands.get(r))
            .unwrap_or(&[])
    }

    /// Local variable range `id` of the debug info.
    #[must_use]
    pub fn local(&self, id: LocalRangeId) -> Option<&LocalRange> {
        self.meta.locals.get(id.index())
    }

    /// The bindings of local `id`, in position order; empty when it has none.
    #[must_use]
    pub fn bindings_of(&self, id: LocalRangeId) -> &[LocalBinding] {
        let all = self.local_bindings.as_slice();
        let start = all.partition_point(|b| b.local < id);
        let len = all
            .get(start..)
            .map_or(0, |rest| rest.partition_point(|b| b.local == id));
        all.get(start..start + len).unwrap_or(&[])
    }

    /// Every block id, in order.
    pub fn block_ids(&self) -> impl ExactSizeIterator<Item = BlockId> + DoubleEndedIterator {
        (0..self.blocks.len()).map(|i| BlockId(i as u32))
    }

    /// The instructions of block `id` with their ids, in order; empty for a block the
    /// method does not hold, and without the ids that name no instruction.
    pub fn insts_of(&self, id: BlockId) -> impl Iterator<Item = (InstId, &Inst)> + '_ {
        self.block(id)
            .map_or(&[][..], |b| b.insts.as_slice())
            .iter()
            .filter_map(|&i| self.inst(i).map(|inst| (i, inst)))
    }

    /// Every value instruction `inst` reads: its fixed operands, then its pool operands.
    pub fn uses_of<'a>(&'a self, inst: &'a Inst) -> impl Iterator<Item = ValueId> + 'a {
        let list = inst.op.list().map_or(&[][..], |ops| self.operands_of(ops));
        inst.op
            .fixed_uses()
            .into_iter()
            .flatten()
            .chain(list.iter().copied())
    }
}
