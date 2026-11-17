//! The IR of one method.

use std::borrow::Cow;

use dexrs_insn::CodeUnit;
use dexrs_model::{MethodId, Symbols};

use crate::block::Block;
use crate::ids::{
    ArrayDataId, BlockId, ExternFieldId, ExternId, InstId, LocalRangeId, SwitchId, TextId, ValueId,
};
use crate::meta::{LocalRange, MethodMeta};
use crate::op::{
    ArrayData, ConstValue, ExternField, ExternMethod, Inst, Op, Operands, SwitchTable,
};
use crate::value::{Def, Value};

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
    /// The strings the program's pool does not hold, as UTF-16 code units with lone
    /// surrogates kept; a [`TextId`] indexes this and
    /// [`ConstValue::Text`] names an entry. Empty unless the deobfuscation stage made the
    /// IR (`docs/DEOBF.md` §2.1).
    pub texts: Vec<Box<[u16]>>,
    /// The framework methods without a `MethodId` that
    /// [`InvokeTarget::Extern`](crate::InvokeTarget::Extern) calls; an [`ExternId`]
    /// indexes this. Empty unless the deobfuscation stage made the IR.
    pub externs: Vec<ExternMethod>,
    /// The framework static fields without a `FieldId` that
    /// [`FieldTarget::Extern`](crate::FieldTarget::Extern) reads; an [`ExternFieldId`]
    /// indexes this. Empty unless the deobfuscation stage made the IR.
    pub extern_fields: Vec<ExternField>,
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

    /// Text `id`: its UTF-16 code units.
    #[must_use]
    pub fn text(&self, id: TextId) -> Option<&[u16]> {
        self.texts.get(id.index()).map(|t| &t[..])
    }

    /// Extern method `id`.
    #[must_use]
    pub fn extern_method(&self, id: ExternId) -> Option<&ExternMethod> {
        self.externs.get(id.index())
    }

    /// Extern field `id`.
    #[must_use]
    pub fn extern_field(&self, id: ExternFieldId) -> Option<&ExternField> {
        self.extern_fields.get(id.index())
    }

    /// The UTF-16 code units of value `v` when an instruction of this method defines it as
    /// a string constant: a [`ConstValue::String`] of the program's pool (decoded from its
    /// Modified UTF-8, lone surrogates kept) or a [`ConstValue::Text`] of
    /// [`texts`](Self::texts) alike. `None` for any other value, or an id this method or
    /// `symbols` does not hold.
    ///
    /// Every reader of string constants in the IR goes through this, so that a string the
    /// deobfuscation stage folded reads as the pool string it stands for
    /// (`docs/DEOBF.md` §2.2). A pool string whose bytes are not well-formed Modified UTF-8
    /// reads as its lossy decoding, U+FFFD for each malformed sequence, as the printer
    /// writes it.
    #[must_use]
    pub fn const_string<'a>(&'a self, symbols: &Symbols, v: ValueId) -> Option<Cow<'a, [u16]>> {
        let Def::Inst(i) = self.value(v)?.def else {
            return None;
        };
        let Op::Const { dst, value } = self.inst(i)?.op else {
            return None;
        };
        if dst != v {
            return None;
        }
        match value {
            ConstValue::Text(t) => self.text(t).map(Cow::Borrowed),
            ConstValue::String(s) => {
                let bytes = symbols.get_string_mutf8(s)?;
                Some(Cow::Owned(mutf8_units(bytes).unwrap_or_else(|| {
                    symbols.get_string(s).unwrap_or("").encode_utf16().collect()
                })))
            }
            _ => None,
        }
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

/// The UTF-16 code units of Modified UTF-8 `bytes` (the DEX string encoding), also
/// accepting the 4-byte UTF-8 form of a supplementary character that some tools write;
/// `None` when the bytes are not well formed. The same decoding as `dexrs_ast::JString`'s
/// `from_mutf8`, so a pool string reads the same here as where the printer writes it.
fn mutf8_units(bytes: &[u8]) -> Option<Vec<u16>> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while let Some(&b0) = bytes.get(i) {
        let b0 = u32::from(b0);
        let cont = |k: usize| -> Option<u32> {
            let b = u32::from(*bytes.get(i.checked_add(k)?)?);
            (b & 0xC0 == 0x80).then_some(b & 0x3F)
        };
        let len = if b0 < 0x80 {
            if b0 == 0 {
                return None;
            }
            out.push(b0 as u16);
            1
        } else if b0 & 0xE0 == 0xC0 {
            out.push((((b0 & 0x1F) << 6) | cont(1)?) as u16);
            2
        } else if b0 & 0xF0 == 0xE0 {
            out.push((((b0 & 0x0F) << 12) | (cont(1)? << 6) | cont(2)?) as u16);
            3
        } else if b0 & 0xF8 == 0xF0 {
            let c = ((b0 & 0x07) << 18) | (cont(1)? << 12) | (cont(2)? << 6) | cont(3)?;
            let mut buf = [0u16; 2];
            out.extend_from_slice(char::from_u32(c)?.encode_utf16(&mut buf));
            4
        } else {
            return None;
        };
        i = i.checked_add(len)?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modified_utf8_decodes_to_utf16_with_lone_surrogates() {
        assert_eq!(mutf8_units(b"ab"), Some(vec![0x61, 0x62]));
        // A lone high surrogate U+D800 in Modified UTF-8, and NUL as C0 80.
        assert_eq!(
            mutf8_units(&[0xED, 0xA0, 0x80, 0xC0, 0x80]),
            Some(vec![0xD800, 0])
        );
        // The 4-byte UTF-8 form of U+1F600.
        assert_eq!(
            mutf8_units(&[0xF0, 0x9F, 0x98, 0x80]),
            Some(vec![0xD83D, 0xDE00])
        );
        assert_eq!(mutf8_units(&[0]), None);
        assert_eq!(mutf8_units(&[0xC3]), None);
        assert_eq!(mutf8_units(&[0xFF]), None);
    }
}
