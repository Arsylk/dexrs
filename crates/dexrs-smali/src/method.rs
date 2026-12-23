//! One method in smali syntax: the header, `.registers`, `.param` and the
//! method annotations, then the body as baksmali lays it out.
//!
//! baksmali turns a method body into a list of items, each at a code
//! address with a sort order, and prints them sorted by address and then
//! order. At one address the order is: `.prologue` and `.epilogue` (both
//! printed as `.prologue`), `.source`, `.line`, the local directives in
//! the order they were emitted, labels (sorted by their prefix), the
//! synthetic accessor comment, the instruction, the `:try_end_` label of a
//! try block whose last instruction this is, its `.catch` directives, and
//! the empty line that follows every instruction but the last. The
//! `:try_end_` label sits after the last instruction a try block covers,
//! and `.catch` comes right after it.
//!
//! Labels are interned by address, order and prefix, and with sequential
//! labels each prefix is numbered from 0 in that order, in hex. A switch
//! payload that a second switch also refers to is printed again at the end
//! of the method for that switch, as baksmali does, and a payload no switch
//! refers to is printed commented out with relative targets.
//!
//! The instructions are already in address order, so only the other items
//! are collected and sorted, and they are merged with the instructions as
//! the text is written. The items of a method are therefore one per label,
//! debug event, accessor comment and try block (whose `.catch` lines are
//! read from its handler as they are written), and the time and memory a
//! method takes grow with its size and its text, never with their product.

use std::collections::HashMap;
use std::fmt::{self, Write as _};

use dexrs_format::{
    AnnotationSet, AnnotationSetRefList, CallSiteIdx, ClassDefIdx, ClassDefItem, Code,
    DebugEventKind, Dex, EncodedArray, EncodedMethod, EncodedValue, MethodHandleIdx,
    MethodHandleKind, MethodIdx, Offset, ProtoIdx, StringIdx, TypeIdx,
};
use dexrs_insn::{Format, Insn, Opcode, RefKind};

use crate::Printer;
use crate::accessor;
use crate::code::{ArrayData, Ins, OdexFormat, OdexInsn, Op, Packed, Sparse, sweep};
use crate::error::{Error, Result};
use crate::number::{
    write_double_comment, write_double_comment_with_offset, write_float_comment,
    write_float_comment_with_offset,
};
use crate::out::Out;
use crate::text::{
    write_escaped, write_field_ref, write_hex, write_int_or_long, write_method_ref, write_proto,
    write_quoted, write_simple_name, write_type, write_type_lenient,
};
use crate::value::{write_annotation_set, write_method_handle, write_value};

/// The label prefixes, in the order baksmali sorts labels at one address
/// (Java's `String.compareTo` of the prefixes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum LabelKind {
    Array,
    Catch,
    Catchall,
    Cond,
    Goto,
    Pswitch,
    PswitchData,
    Sswitch,
    SswitchData,
    TryEnd,
    TryStart,
}

impl LabelKind {
    const fn prefix(self) -> &'static str {
        match self {
            Self::Array => "array_",
            Self::Catch => "catch_",
            Self::Catchall => "catchall_",
            Self::Cond => "cond_",
            Self::Goto => "goto_",
            Self::Pswitch => "pswitch_",
            Self::PswitchData => "pswitch_data_",
            Self::Sswitch => "sswitch_",
            Self::SswitchData => "sswitch_data_",
            Self::TryEnd => "try_end_",
            Self::TryStart => "try_start_",
        }
    }

    /// The item order of the label: `:try_end_` labels follow the
    /// instruction they are attached to, every other label precedes it.
    const fn order(self) -> Order {
        match self {
            Self::TryEnd => Order::TryEnd,
            _ => Order::Label,
        }
    }
}

/// baksmali's sort orders of the items at one address, ascending. The
/// instruction (`Insn`) is not an item but sits at its place in this
/// order, and the empty line after it comes after every item at its
/// address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Order {
    Prologue,
    Source,
    Line,
    Local,
    Label,
    Accessor,
    Insn,
    TryEnd,
    Catch,
}

/// One interned label.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Label {
    /// Where the label item sits.
    addr: i64,
    kind: LabelKind,
    /// The address the label names when labels are not sequential (the end
    /// of the try block for `:try_end_`).
    target: i64,
    /// The sequential number.
    seq: u32,
}

/// The name, type and signature of a local, as dexlib2 hands them to
/// `LocalFormatter`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Local<'a> {
    name: Name,
    type_: Option<TypeIdx>,
    sig: Sig<'a>,
}

#[derive(Clone, Copy, Debug, Default)]
enum Name {
    #[default]
    None,
    Str(StringIdx),
    /// The string `this`.
    This,
}

#[derive(Clone, Copy, Debug, Default)]
enum Sig<'a> {
    #[default]
    None,
    Str(StringIdx),
    /// The concatenated strings of a parameter's `Signature` annotation.
    Concat(EncodedArray<'a>),
}

impl Local<'_> {
    const fn is_empty(&self) -> bool {
        matches!(self.name, Name::None) && self.type_.is_none() && matches!(self.sig, Sig::None)
    }
}

/// A slot of dexlib2's per-register local table.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Slot<'a> {
    Empty,
    This,
    /// Parameter `i`, resolved when an end or restart needs it.
    Param(u32),
    Info {
        local: Local<'a>,
        ended: bool,
    },
}

#[derive(Clone, Copy, Debug)]
enum DebugItem<'a> {
    Prologue,
    Source(StringIdx),
    Line(u32),
    StartLocal { reg: u16, local: Local<'a> },
    EndLocal { reg: u16, local: Local<'a> },
    RestartLocal { reg: u16, local: Local<'a> },
}

/// An accessed member of a synthetic accessor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Member {
    Field(u32),
    Method(u32),
}

/// A recognised synthetic accessor: its kind and what it accesses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Accessor {
    kind: i32,
    member: Member,
}

/// What an item is. The larger data sit in side tables of [`Scratch`], so
/// that an item stays small.
#[derive(Clone, Copy, Debug)]
enum What {
    /// Label `i` of `Scratch::labels`.
    Label(u32),
    /// The `.catch` and `.catchall` lines of try block `i` of
    /// `Scratch::tries`.
    Catches(u32),
    /// The accessor comment for an invoke of method `m`, a synthetic
    /// accessor in `Printer::accessors`.
    Accessor(u32),
    /// Debug item `i` of `Scratch::debug`.
    Debug(u32),
}

/// Something printed at a code address besides the instruction there.
#[derive(Clone, Copy, Debug)]
struct Item {
    addr: i64,
    seq: u32,
    order: Order,
    tie: Option<LabelKind>,
    what: What,
}

/// A try block that has at least one handler, as its `.catch` lines need
/// it.
#[derive(Clone, Copy, Debug)]
struct TryBlock {
    /// The `:try_start_` label.
    start: u32,
    /// The `:try_end_` label.
    end: u32,
    /// The handler, by its offset in the handler list.
    handler_off: u16,
}

/// One instruction of the method as baksmali prints it: an instruction of
/// the code, possibly retargeted, or a copy of a shared payload.
#[derive(Clone, Copy, Debug)]
struct Eff {
    /// The instruction in the sweep.
    ins: u32,
    /// The new relative target of a switch whose payload is printed again.
    retarget: Option<i32>,
}

/// Buffers reused from method to method.
#[derive(Debug, Default)]
pub(crate) struct Scratch<'a> {
    insns: Vec<Ins>,
    /// The payloads printed again at the end of the method, by their index
    /// in `insns`: the instructions baksmali prints are `insns` and then
    /// these.
    copies: Vec<u32>,
    /// The new relative target of each switch, by its index in `insns`,
    /// whose payload is printed again for it.
    retargets: HashMap<u32, i32>,
    labels: Vec<Label>,
    label_index: HashMap<(i64, LabelKind), u32>,
    /// The labels in sort order, for numbering them.
    label_order: Vec<u32>,
    items: Vec<Item>,
    tries: Vec<TryBlock>,
    /// Whether each handler seen so far, by offset, has a handler at all.
    handlers: HashMap<u16, bool>,
    debug: Vec<DebugItem<'a>>,
    /// The switch that refers to each packed-switch payload, by the
    /// payload's address: `payload address -> switch address`.
    packed: HashMap<i64, i64>,
    /// The same for sparse-switch payloads.
    sparse: HashMap<i64, i64>,
    slots: Vec<Slot<'a>>,
    names: Vec<StringIdx>,
    accessor_insns: Vec<Ins>,
    /// The code item of the method being printed, for error offsets.
    code_off: Offset,
}

/// The methods with code of the classes searched for synthetic accessors,
/// indexed on first use of each class.
#[derive(Debug, Default)]
pub(crate) struct AccessorIndex {
    /// The first method with code of each name and prototype, by class, in
    /// class-data order (direct methods, then virtual ones).
    methods: HashMap<(ClassDefIdx, StringIdx, ProtoIdx), (EncodedMethod, Offset)>,
    /// The classes indexed so far, with the error that stopped the walk of
    /// their class data, if one did.
    classes: HashMap<ClassDefIdx, Option<dexrs_format::Error>>,
}

/// What a method needs from its class.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MethodContext<'a> {
    pub(crate) def: ClassDefItem,
    pub(crate) method: EncodedMethod,
    pub(crate) hidden: Option<u32>,
    pub(crate) annotations: Option<AnnotationSet<'a>>,
    pub(crate) parameters: Option<AnnotationSetRefList<'a>>,
}

/// Register names as baksmali's `RegisterFormatter` writes them: `pN` for
/// the parameter registers at the end of the frame, `vN` for the rest.
#[derive(Clone, Copy, Debug)]
struct Regs {
    /// The first parameter register (may be negative in a malformed frame).
    base: i64,
}

impl Regs {
    fn write(self, out: &mut dyn fmt::Write, reg: i64) -> fmt::Result {
        if reg >= self.base {
            write!(out, "p{}", reg - self.base)
        } else {
            write!(out, "v{reg}")
        }
    }

    fn write_range(self, out: &mut dyn fmt::Write, first: i64, count: i64) -> fmt::Result {
        if count == 0 {
            return out.write_str("{}");
        }
        let last = first + count - 1;
        if first >= self.base {
            write!(out, "{{p{} .. p{}}}", first - self.base, last - self.base)
        } else {
            write!(out, "{{v{first} .. v{last}}}")
        }
    }

    fn write_list(self, out: &mut dyn fmt::Write, regs: &[u16]) -> fmt::Result {
        out.write_char('{')?;
        for (i, &r) in regs.iter().enumerate() {
            if i > 0 {
                out.write_str(", ")?;
            }
            self.write(out, i64::from(r))?;
        }
        out.write_char('}')
    }
}

fn is_wide(dex: &Dex<'_>, t: TypeIdx) -> Result<bool> {
    Ok(matches!(
        dex.type_desc(t)?.as_bytes().first(),
        Some(b'J' | b'D')
    ))
}

/// Reads the debug info of `code`, treating the offsets dexlib2 ignores
/// (`0xffffffff`, others with the top bit set, and those past the end of
/// the file) as no debug info.
fn debug_info<'a>(dex: &Dex<'a>, code: &Code<'_>) -> Result<Option<dexrs_format::DebugInfo<'a>>> {
    let Some(off) = code.debug_info_off else {
        return Ok(None);
    };
    if off.0 >= 0x8000_0000 || off.as_usize() >= dex.bytes().len() {
        return Ok(None);
    }
    Ok(Some(dex.debug_info(off)?))
}

impl<'a> Printer<'_, 'a> {
    /// Writes one method.
    pub(crate) fn write_method_block(
        &mut self,
        out: &mut Out<'_>,
        ctx: &MethodContext<'a>,
    ) -> Result<()> {
        let dex = self.dex;
        let method = ctx.method;
        let id = dex.method(method.method_idx)?;
        let proto = dex.proto(id.proto)?;
        let is_static = method.access.is_static();
        let code = method.code_off.map(|off| dex.code(off)).transpose()?;
        out.write_str(".method ")?;
        for keyword in method.access.fmt_method().keywords() {
            out.write_str(keyword)?;
            out.write_char(' ')?;
        }
        write_hidden(out, ctx.hidden)?;
        write_simple_name(out, &dex.string(id.name)?)?;
        out.write_char('(')?;
        let mut param_regs = i64::from(!is_static);
        for t in &proto.params {
            write_type(out, dex, t)?;
            param_regs += if is_wide(dex, t)? { 2 } else { 1 };
        }
        out.write_char(')')?;
        // baksmali's writeEmptyMethodTo writes the return type of a method
        // without code as it is, but only after the duplicate check has
        // formatted the method's descriptor with writeType, which refuses a
        // malformed one; so the type is checked here for every method.
        write_type(out, dex, proto.return_type)?;
        out.write_char('\n')?;
        out.indent(4);
        let info = match &code {
            Some(c) => debug_info(dex, c)?,
            None => None,
        };
        if let Some(code) = &code {
            writeln!(out, ".registers {}", code.registers_size)?;
        }
        self.write_parameters(out, ctx, &proto.params, info.as_ref())?;
        if let Some(set) = &ctx.annotations {
            write_annotation_set(out, dex, set)?;
        }
        if let Some(code) = &code {
            out.write_char('\n')?;
            let regs = Regs {
                base: i64::from(code.registers_size) - param_regs,
            };
            self.write_body(out, ctx, code, info.as_ref(), regs, &proto.params)?;
        }
        out.deindent(4);
        out.write_str(".end method\n")?;
        Ok(())
    }

    /// The annotations of parameter `i`, if any.
    fn parameter_annotations(
        &self,
        list: Option<&AnnotationSetRefList<'a>>,
        i: u32,
    ) -> Result<Option<AnnotationSet<'a>>> {
        let Some(list) = list else {
            return Ok(None);
        };
        match list.entry(i) {
            Some(Some(off)) => Ok(Some(self.dex.annotation_set(off)?)),
            _ => Ok(None),
        }
    }

    /// Writes the `.param` lines, as baksmali's `writeParameters` does.
    fn write_parameters(
        &self,
        out: &mut Out<'_>,
        ctx: &MethodContext<'a>,
        params: &dexrs_format::TypeList<'_>,
        info: Option<&dexrs_format::DebugInfo<'a>>,
    ) -> Result<()> {
        let dex = self.dex;
        let mut names = info.map(dexrs_format::DebugInfo::parameter_names);
        let mut reg = u64::from(!ctx.method.access.is_static());
        for (i, t) in params.iter().enumerate() {
            let i = u32::try_from(i).unwrap_or(u32::MAX);
            let name = names
                .as_mut()
                .and_then(Iterator::next)
                .filter(|n| n.is_some());
            let set = self
                .parameter_annotations(ctx.parameters.as_ref(), i)?
                .filter(|s| !s.is_empty());
            let show_name = self.options.debug_info && name.is_some();
            if show_name || set.is_some() {
                write!(out, ".param p{reg}")?;
                if let (true, Some(name)) = (show_name, name) {
                    out.write_str(", ")?;
                    write_quoted(out, &dex.string(name)?)?;
                }
                out.write_str("    # ")?;
                write_type(out, dex, t)?;
                out.write_char('\n')?;
                if let Some(set) = &set {
                    out.indent(4);
                    write_annotation_set(out, dex, set)?;
                    out.deindent(4);
                    out.write_str(".end param\n")?;
                }
            }
            reg += if is_wide(dex, t)? { 2 } else { 1 };
        }
        Ok(())
    }

    /// Interns a label, returning its index.
    fn label(&mut self, addr: i64, kind: LabelKind, target: i64) -> u32 {
        let s = &mut self.scratch;
        if let Some(&i) = s.label_index.get(&(addr, kind)) {
            return i;
        }
        let i = u32::try_from(s.labels.len()).unwrap_or(u32::MAX);
        s.labels.push(Label {
            addr,
            kind,
            target,
            seq: 0,
        });
        s.label_index.insert((addr, kind), i);
        i
    }

    fn push(&mut self, addr: i64, order: Order, what: What) {
        let s = &mut self.scratch;
        let seq = u32::try_from(s.items.len()).unwrap_or(u32::MAX);
        s.items.push(Item {
            addr,
            seq,
            order,
            tie: None,
            what,
        });
    }

    /// How many instructions baksmali prints: the code's, then the copies
    /// of shared payloads.
    fn effective_len(&self) -> usize {
        self.scratch.insns.len() + self.scratch.copies.len()
    }

    /// Instruction `k` of those baksmali prints.
    fn eff(&self, k: usize) -> Option<Eff> {
        let s = &self.scratch;
        match k.checked_sub(s.insns.len()) {
            None => {
                let ins = u32::try_from(k).ok()?;
                let retarget = if s.retargets.is_empty() {
                    None
                } else {
                    s.retargets.get(&ins).copied()
                };
                Some(Eff { ins, retarget })
            }
            Some(copy) => Some(Eff {
                ins: *s.copies.get(copy)?,
                retarget: None,
            }),
        }
    }

    /// The index of the instruction that starts at `addr`.
    fn insn_at(&self, addr: i64) -> Option<usize> {
        let addr = u32::try_from(addr).ok()?;
        self.scratch
            .insns
            .binary_search_by_key(&addr, |i| i.at)
            .ok()
    }

    /// dexlib2's `findPayloadOffset`: the payload of `kind` at `target`, or
    /// right after a `nop` there.
    fn find_payload(&self, target: i64, kind: Opcode) -> Option<usize> {
        let i = self.insn_at(target)?;
        let ins = self.scratch.insns.get(i)?;
        if ins.is_payload(kind) {
            return Some(i);
        }
        if ins.is_nop() {
            let next = self.scratch.insns.get(i + 1)?;
            if next.is_payload(kind) {
                return Some(i + 1);
            }
        }
        None
    }

    /// Builds the instruction list baksmali prints: the code's
    /// instructions, with a second switch that shares a payload pointed at
    /// a copy of it appended at the end.
    fn build_effective(&mut self, code_size: i64) {
        let s = &mut self.scratch;
        s.copies.clear();
        s.retargets.clear();
        s.packed.clear();
        s.sparse.clear();
        let mut end = code_size;
        for i in 0..self.scratch.insns.len() {
            let Some(insn) = self.scratch.insns.get(i).and_then(Ins::insn) else {
                continue;
            };
            let payload_kind = match insn.opcode() {
                Opcode::PackedSwitch => Opcode::PackedSwitchPayload,
                Opcode::SparseSwitch => Opcode::SparseSwitchPayload,
                _ => continue,
            };
            let at = i64::from(insn.at().0);
            let target = at + i64::from(insn.target());
            let Some(j) = self.find_payload(target, payload_kind) else {
                continue;
            };
            let s = &mut self.scratch;
            let payload = s.insns.get(j).copied();
            let mut key = payload.map_or(target, |p| i64::from(p.at));
            let map = if payload_kind == Opcode::PackedSwitchPayload {
                &mut s.packed
            } else {
                &mut s.sparse
            };
            if map.contains_key(&key) {
                s.retargets
                    .insert(u32::try_from(i).unwrap_or(u32::MAX), (end - at) as i32);
                s.copies.push(u32::try_from(j).unwrap_or(u32::MAX));
                key = end;
                end += payload.map_or(0, |p| i64::from(p.units));
            }
            let map = if payload_kind == Opcode::PackedSwitchPayload {
                &mut s.packed
            } else {
                &mut s.sparse
            };
            map.insert(key, at);
        }
    }

    /// Writes the body of a method with code.
    fn write_body(
        &mut self,
        out: &mut Out<'_>,
        ctx: &MethodContext<'a>,
        code: &Code<'a>,
        info: Option<&dexrs_format::DebugInfo<'a>>,
        regs: Regs,
        params: &dexrs_format::TypeList<'a>,
    ) -> Result<()> {
        let dex = self.dex;
        let code_off = ctx.method.code_off.unwrap_or(Offset(0));
        self.scratch.code_off = code_off;
        let mut insns = std::mem::take(&mut self.scratch.insns);
        let swept = sweep(code.insns, dex.version().number(), code_off, &mut insns);
        self.scratch.insns = insns;
        swept?;
        let Some(&last) = self.scratch.insns.last() else {
            return Err(Error::Malformed {
                at: code_off,
                what: "code item without instructions",
            });
        };
        let code_size = i64::from(last.at) + i64::from(last.units);
        let s = &mut self.scratch;
        s.labels.clear();
        s.label_index.clear();
        s.items.clear();
        s.tries.clear();
        s.handlers.clear();
        s.debug.clear();
        self.build_effective(code_size);
        self.add_instructions(code)?;
        self.add_tries(code, code_off, code_size)?;
        if self.options.debug_info {
            if let Some(info) = info {
                let last_start = i64::from(code.insns_size()) - i64::from(last.units);
                self.add_debug(ctx, code, info, params, last_start)?;
            }
        }
        self.number_labels();
        let s = &mut self.scratch;
        for (i, label) in s.labels.iter().enumerate() {
            let seq = u32::try_from(s.items.len()).unwrap_or(u32::MAX);
            s.items.push(Item {
                addr: label.addr,
                seq,
                order: label.kind.order(),
                tie: Some(label.kind),
                what: What::Label(u32::try_from(i).unwrap_or(u32::MAX)),
            });
        }
        s.items
            .sort_unstable_by_key(|item| (item.addr, item.order, item.tie, item.seq));
        let items = std::mem::take(&mut self.scratch.items);
        let result = self.write_items(out, code, regs, &items);
        self.scratch.items = items;
        result
    }

    /// Writes the instructions in order, each with the items at its
    /// address around it as their order says, the items at addresses
    /// between instructions where they fall, and an empty line after every
    /// instruction's items but the last's.
    fn write_items(
        &mut self,
        out: &mut Out<'_>,
        code: &Code<'a>,
        regs: Regs,
        items: &[Item],
    ) -> Result<()> {
        let mut rest = items.iter().peekable();
        let mut current = 0i64;
        let count = self.effective_len();
        for k in 0..count {
            let Some(eff) = self.eff(k) else {
                continue;
            };
            let Some(ins) = self.scratch.insns.get(eff.ins as usize).copied() else {
                continue;
            };
            while let Some(item) = rest.next_if(|i| (i.addr, i.order) < (current, Order::Insn)) {
                self.write_item(out, code, regs, item)?;
            }
            self.write_insn(out, code, regs, eff, current)?;
            out.write_char('\n')?;
            while let Some(item) = rest.next_if(|i| i.addr == current) {
                self.write_item(out, code, regs, item)?;
            }
            if k + 1 != count {
                out.write_char('\n')?;
            }
            current += i64::from(ins.units);
        }
        for item in rest {
            self.write_item(out, code, regs, item)?;
        }
        Ok(())
    }

    /// Writes one item and the newline after it.
    fn write_item(
        &self,
        out: &mut Out<'_>,
        code: &Code<'a>,
        regs: Regs,
        item: &Item,
    ) -> Result<()> {
        match item.what {
            What::Label(l) => self.write_label(out, l)?,
            What::Catches(t) => return self.write_catches(out, code, t),
            What::Accessor(m) => {
                if let Some(&Some(a)) = self.accessors.get(&m) {
                    out.write_str("# ")?;
                    out.write_str(accessor::comment(a.kind).unwrap_or_default())?;
                    match a.member {
                        Member::Field(f) => {
                            write_field_ref(out, self.dex, dexrs_format::FieldIdx(f))?;
                        }
                        Member::Method(m) => write_method_ref(out, self.dex, MethodIdx(m))?,
                    }
                }
            }
            What::Debug(d) => {
                if let Some(d) = self.scratch.debug.get(d as usize) {
                    self.write_debug(out, regs, d)?;
                }
            }
        }
        out.write_char('\n')?;
        Ok(())
    }

    /// Writes the `.catch` and `.catchall` lines of try block `t`, one per
    /// handler, each with its newline.
    fn write_catches(&self, out: &mut Out<'_>, code: &Code<'a>, t: u32) -> Result<()> {
        let Some(block) = self.scratch.tries.get(t as usize).copied() else {
            return Ok(());
        };
        let handler = code.catch_handlers().handler(block.handler_off)?;
        let catches = handler
            .catches()
            .map(|(ty, addr)| (Some(ty), addr))
            .chain(handler.catch_all().map(|addr| (None, addr)));
        for (exception, addr) in catches {
            let kind = if let Some(t) = exception {
                out.write_str(".catch ")?;
                write_type_lenient(out, self.dex, t)?;
                LabelKind::Catch
            } else {
                out.write_str(".catchall")?;
                LabelKind::Catchall
            };
            out.write_str(" {")?;
            self.write_label(out, block.start)?;
            out.write_str(" .. ")?;
            self.write_label(out, block.end)?;
            out.write_str("} ")?;
            let handler_label = self
                .scratch
                .label_index
                .get(&(i64::from(addr.0), kind))
                .copied()
                .unwrap_or(u32::MAX);
            self.write_label(out, handler_label)?;
            out.write_char('\n')?;
        }
        Ok(())
    }

    /// Numbers the labels of each prefix in address order, when labels are
    /// sequential.
    fn number_labels(&mut self) {
        if !self.options.sequential_labels {
            return;
        }
        let s = &mut self.scratch;
        let labels = &mut s.labels;
        let order = &mut s.label_order;
        order.clear();
        order.extend(0..u32::try_from(labels.len()).unwrap_or(u32::MAX));
        order.sort_unstable_by_key(|&i| {
            labels
                .get(i as usize)
                .map(|l| (l.addr, l.kind.order(), l.kind))
        });
        let mut next = [0u32; 11];
        for &i in order.iter() {
            if let Some(label) = labels.get_mut(i as usize) {
                if let Some(n) = next.get_mut(label.kind as usize) {
                    label.seq = *n;
                    *n += 1;
                }
            }
        }
    }

    fn write_label(&self, out: &mut dyn fmt::Write, l: u32) -> Result<()> {
        let Some(label) = self.scratch.labels.get(l as usize) else {
            return Ok(());
        };
        out.write_char(':')?;
        out.write_str(label.kind.prefix())?;
        if self.options.sequential_labels {
            write!(out, "{:x}", label.seq)?;
        } else {
            // baksmali widens the int address to a long before printing it
            // as unsigned hex.
            write!(out, "{:x}", i64::from(label.target as i32) as u64)?;
        }
        Ok(())
    }

    /// Adds the labels the instructions refer to and the accessor comments.
    fn add_instructions(&mut self, code: &Code<'a>) -> Result<()> {
        let mut current = 0i64;
        for k in 0..self.effective_len() {
            let Some(eff) = self.eff(k) else {
                continue;
            };
            let Some(ins) = self.scratch.insns.get(eff.ins as usize).copied() else {
                continue;
            };
            if let Op::Insn(insn) = ins.op {
                self.add_insn_labels(code, current, &insn, eff);
                if self.options.accessor_comments {
                    if let Some(m) = self.accessor_comment(&insn)? {
                        self.push(current, Order::Accessor, What::Accessor(m));
                    }
                }
            }
            current += i64::from(ins.units);
        }
        Ok(())
    }

    /// The label an offset instruction at `at` refers to, as the key it is
    /// interned under.
    fn branch_target(insn: &Insn, eff: Eff, at: i64) -> Option<(i64, LabelKind)> {
        let kind = match insn.format() {
            Format::F10t | Format::F20t | Format::F30t => LabelKind::Goto,
            Format::F21t | Format::F22t => LabelKind::Cond,
            Format::F31t => match insn.opcode() {
                Opcode::FillArrayData => LabelKind::Array,
                Opcode::PackedSwitch => LabelKind::PswitchData,
                _ => LabelKind::SswitchData,
            },
            _ => return None,
        };
        Some((
            at + i64::from(eff.retarget.unwrap_or_else(|| insn.target())),
            kind,
        ))
    }

    /// The label an offset instruction at `at` refers to.
    fn branch_label(&self, insn: &Insn, eff: Eff, at: i64) -> u32 {
        Self::branch_target(insn, eff, at)
            .and_then(|key| self.scratch.label_index.get(&key).copied())
            .unwrap_or(u32::MAX)
    }

    /// The address of the switch that refers to the switch payload at
    /// `at`, which the payload's targets are relative to, and the prefix of
    /// their labels; `None` when no switch refers to it.
    fn switch_base(&self, insn: &Insn, at: i64) -> Option<(i64, LabelKind)> {
        match insn.opcode() {
            Opcode::PackedSwitchPayload => self
                .scratch
                .packed
                .get(&at)
                .map(|&base| (base, LabelKind::Pswitch)),
            Opcode::SparseSwitchPayload => self
                .scratch
                .sparse
                .get(&at)
                .map(|&base| (base, LabelKind::Sswitch)),
            _ => None,
        }
    }

    /// Creates the label an offset instruction refers to, or the target
    /// labels of a switch payload some switch refers to.
    fn add_insn_labels(&mut self, code: &Code<'a>, at: i64, insn: &Insn, eff: Eff) {
        if let Some((target, kind)) = Self::branch_target(insn, eff, at) {
            self.label(target, kind, target);
            return;
        }
        let Some((base, kind)) = self.switch_base(insn, at) else {
            return;
        };
        let pos = insn.at().0;
        if kind == LabelKind::Pswitch {
            if let Some(p) = Packed::read(code.insns, pos) {
                for i in 0..p.len {
                    let Some(t) = p.target(i) else { break };
                    let target = base + i64::from(t);
                    self.label(target, kind, target);
                }
            }
        } else if let Some(sp) = Sparse::read(code.insns, pos) {
            for i in 0..sp.len {
                let Some((_, t)) = sp.entry(i) else { break };
                let target = base + i64::from(t);
                self.label(target, kind, target);
            }
        }
    }

    /// Adds the `.catch` items and the try labels, as baksmali's `addTries`.
    fn add_tries(&mut self, code: &Code<'a>, code_off: Offset, code_size: i64) -> Result<()> {
        let handlers = code.catch_handlers();
        for t in code.tries() {
            let start = i64::from(t.start.0);
            let end = start + i64::from(t.insn_count);
            if start >= code_size {
                return Err(Error::Malformed {
                    at: code_off,
                    what: "try block starts past the end of the code",
                });
            }
            if end > code_size {
                return Err(Error::Malformed {
                    at: code_off,
                    what: "try block ends past the end of the code",
                });
            }
            let last_covered = u32::try_from(end - 1)
                .ok()
                .and_then(|last| {
                    let insns = &self.scratch.insns;
                    let idx = insns.partition_point(|i| i.at <= last);
                    idx.checked_sub(1).and_then(|i| insns.get(i))
                })
                .map(|i| i64::from(i.at))
                .ok_or(Error::Malformed {
                    at: code_off,
                    what: "try block covers no instruction",
                })?;
            // The labels of a handler's addresses are the same for every try
            // block that shares it, so each handler is read once here.
            let has_handlers = if let Some(&has) = self.scratch.handlers.get(&t.handler_off) {
                has
            } else {
                let has = self.add_handler_labels(&handlers, t.handler_off, code_off, code_size)?;
                self.scratch.handlers.insert(t.handler_off, has);
                has
            };
            if !has_handlers {
                continue;
            }
            let block = TryBlock {
                start: self.label(start, LabelKind::TryStart, start),
                end: self.label(last_covered, LabelKind::TryEnd, end),
                handler_off: t.handler_off,
            };
            let i = u32::try_from(self.scratch.tries.len()).unwrap_or(u32::MAX);
            self.scratch.tries.push(block);
            self.push(last_covered, Order::Catch, What::Catches(i));
        }
        Ok(())
    }

    /// Creates the labels of the addresses of the handler at `handler_off`,
    /// and says whether it has any.
    fn add_handler_labels(
        &mut self,
        handlers: &dexrs_format::CatchHandlerList<'a>,
        handler_off: u16,
        code_off: Offset,
        code_size: i64,
    ) -> Result<bool> {
        let handler = handlers.handler(handler_off)?;
        let catches = handler
            .catches()
            .map(|(_, addr)| (LabelKind::Catch, addr))
            .chain(handler.catch_all().map(|addr| (LabelKind::Catchall, addr)));
        let mut any = false;
        for (kind, addr) in catches {
            let addr = i64::from(addr.0);
            if addr >= code_size {
                return Err(Error::Malformed {
                    at: code_off,
                    what: "exception handler past the end of the code",
                });
            }
            self.label(addr, kind, addr);
            any = true;
        }
        Ok(any)
    }

    /// The `Signature` of parameter `i`, as dexlib2's `getSignature`: the
    /// strings of the `value` array of a `dalvik.annotation.Signature`
    /// annotation on the parameter, concatenated.
    fn parameter_signature(&self, ctx: &MethodContext<'a>, i: u32) -> Result<Sig<'a>> {
        let dex = self.dex;
        let Some(set) = self.parameter_annotations(ctx.parameters.as_ref(), i)? else {
            return Ok(Sig::None);
        };
        let Some(a) = set.find(dex, dexrs_format::annotations::system::SIGNATURE)? else {
            return Ok(Sig::None);
        };
        for element in a.annotation.elements() {
            let element = element?;
            if dex.string(element.name)? != "value" {
                continue;
            }
            let EncodedValue::Array(array) = element.value else {
                return Ok(Sig::None);
            };
            for v in &array {
                if !matches!(v?, EncodedValue::String(_)) {
                    return Ok(Sig::None);
                }
            }
            return Ok(Sig::Concat(array));
        }
        Ok(Sig::None)
    }

    /// The local info a slot holds, as an end or restart reads it.
    fn resolve(
        &self,
        slot: Slot<'a>,
        ctx: &MethodContext<'a>,
        names: &[StringIdx],
        params: &dexrs_format::TypeList<'a>,
    ) -> Result<Local<'a>> {
        Ok(match slot {
            Slot::Empty => Local::default(),
            Slot::This => Local {
                name: Name::This,
                type_: Some(ctx.def.class),
                sig: Sig::None,
            },
            Slot::Param(i) => Local {
                name: names
                    .get(i as usize)
                    .copied()
                    .filter(|n| n.is_some())
                    .map_or(Name::None, Name::Str),
                type_: params.get(i),
                sig: self.parameter_signature(ctx, i)?,
            },
            Slot::Info { local, .. } => local,
        })
    }

    /// Adds the debug items, as dexlib2's `DebugInfo` produces them.
    fn add_debug(
        &mut self,
        ctx: &MethodContext<'a>,
        code: &Code<'a>,
        info: &dexrs_format::DebugInfo<'a>,
        params: &dexrs_format::TypeList<'a>,
        last_start: i64,
    ) -> Result<()> {
        let code_off = ctx.method.code_off.unwrap_or(Offset(0));
        let count = usize::from(code.registers_size);
        // The parameter names, at most one per parameter, kept for the
        // locals of the parameter registers.
        let mut names = std::mem::take(&mut self.scratch.names);
        names.clear();
        names.extend(info.parameter_names().take(params.len() as usize));
        let mut slots = std::mem::take(&mut self.scratch.slots);
        slots.clear();
        slots.resize(count, Slot::Empty);
        let setup = self.setup_slots(ctx, params, &mut slots, code_off);
        let result = setup
            .and_then(|()| self.debug_events(ctx, info, params, &names, &mut slots, last_start));
        self.scratch.slots = slots;
        self.scratch.names = names;
        result
    }

    /// Places `this` and the parameters in the last registers, as dexlib2
    /// does before it reads the events.
    fn setup_slots(
        &self,
        ctx: &MethodContext<'a>,
        params: &dexrs_format::TypeList<'a>,
        slots: &mut [Slot<'a>],
        code_off: Offset,
    ) -> Result<()> {
        let too_many = Error::Malformed {
            at: code_off,
            what: "more parameters than registers",
        };
        let mut n = 0usize;
        if !ctx.method.access.is_static() {
            *slots.get_mut(0).ok_or(too_many)? = Slot::This;
            n = 1;
        }
        for i in 0..params.len() {
            let slot = slots.get_mut(n).ok_or(Error::Malformed {
                at: code_off,
                what: "more parameters than registers",
            })?;
            *slot = Slot::Param(i);
            n += 1;
        }
        if n < slots.len() {
            let mut local = slots.len() - 1;
            while n > 0 {
                n -= 1;
                let current = slots.get(n).copied().unwrap_or(Slot::Empty);
                let wide = match current {
                    Slot::Param(i) => match params.get(i) {
                        Some(t) => matches!(self.dex.type_desc(t)?.as_bytes(), b"J" | b"D"),
                        None => false,
                    },
                    _ => false,
                };
                if wide {
                    if local == 0 {
                        break;
                    }
                    local -= 1;
                    if local == n {
                        break;
                    }
                }
                if let Some(slot) = slots.get_mut(local) {
                    *slot = current;
                }
                if let Some(slot) = slots.get_mut(n) {
                    *slot = Slot::Empty;
                }
                if local == 0 {
                    break;
                }
                local -= 1;
            }
        }
        Ok(())
    }

    fn debug_events(
        &mut self,
        ctx: &MethodContext<'a>,
        info: &dexrs_format::DebugInfo<'a>,
        params: &dexrs_format::TypeList<'a>,
        names: &[StringIdx],
        slots: &mut [Slot<'a>],
        last_start: i64,
    ) -> Result<()> {
        let mut events = info.events();
        loop {
            let event = match events.next() {
                None => break,
                Some(Ok(event)) => event,
                // dexlib2 stops reading once the address is past the last
                // instruction, so it never sees what follows.
                Some(Err(_)) if i64::from(events.address().0 as i32) > last_start => break,
                Some(Err(e)) => return Err(e.into()),
            };
            let addr = i64::from(event.address.0 as i32);
            if addr > last_start {
                break;
            }
            let (order, item) = match event.kind {
                DebugEventKind::Position => (Order::Line, DebugItem::Line(event.line)),
                DebugEventKind::PrologueEnd | DebugEventKind::EpilogueBegin => {
                    (Order::Prologue, DebugItem::Prologue)
                }
                DebugEventKind::SetFile(name) => (Order::Source, DebugItem::Source(name)),
                DebugEventKind::StartLocal {
                    reg,
                    name,
                    type_,
                    signature,
                } => {
                    let local = Local {
                        name: if name.is_some() {
                            Name::Str(name)
                        } else {
                            Name::None
                        },
                        type_: type_.is_some().then_some(type_),
                        sig: if signature.is_some() {
                            Sig::Str(signature)
                        } else {
                            Sig::None
                        },
                    };
                    if let Some(slot) = slots.get_mut(usize::from(reg)) {
                        *slot = Slot::Info {
                            local,
                            ended: false,
                        };
                    }
                    (Order::Local, DebugItem::StartLocal { reg, local })
                }
                DebugEventKind::EndLocal { reg } => {
                    let (local, replace) = match slots.get(usize::from(reg)).copied() {
                        Some(Slot::Info { ended: true, .. }) | None => (Local::default(), false),
                        Some(slot) => (self.resolve(slot, ctx, names, params)?, true),
                    };
                    if replace {
                        if let Some(slot) = slots.get_mut(usize::from(reg)) {
                            *slot = Slot::Info { local, ended: true };
                        }
                    }
                    (Order::Local, DebugItem::EndLocal { reg, local })
                }
                DebugEventKind::RestartLocal { reg } => {
                    let local = match slots.get(usize::from(reg)).copied() {
                        Some(slot) => self.resolve(slot, ctx, names, params)?,
                        None => Local::default(),
                    };
                    if let Some(slot) = slots.get_mut(usize::from(reg)) {
                        *slot = Slot::Info {
                            local,
                            ended: false,
                        };
                    }
                    (Order::Local, DebugItem::RestartLocal { reg, local })
                }
            };
            let i = u32::try_from(self.scratch.debug.len()).unwrap_or(u32::MAX);
            self.scratch.debug.push(item);
            self.push(addr, order, What::Debug(i));
        }
        Ok(())
    }

    /// Writes `"name":type, "signature"` as baksmali's `LocalFormatter`.
    fn write_local(&self, out: &mut dyn fmt::Write, local: &Local<'a>) -> Result<()> {
        let dex = self.dex;
        match local.name {
            Name::None => out.write_str("null")?,
            Name::Str(s) => write_quoted(out, &dex.string(s)?)?,
            Name::This => out.write_str("\"this\"")?,
        }
        out.write_char(':')?;
        match local.type_ {
            Some(t) => write_type(out, dex, t)?,
            None => out.write_char('V')?,
        }
        match local.sig {
            Sig::None => {}
            Sig::Str(s) => {
                out.write_str(", ")?;
                write_quoted(out, &dex.string(s)?)?;
            }
            Sig::Concat(array) => {
                out.write_str(", ")?;
                self.write_concat(out, &array)?;
            }
        }
        Ok(())
    }

    /// Writes the strings of `array` as one quoted string.
    fn write_concat(&self, out: &mut dyn fmt::Write, array: &EncodedArray<'a>) -> Result<()> {
        out.write_char('"')?;
        for v in array {
            if let EncodedValue::String(s) = v? {
                write_escaped(out, &self.dex.string(s)?)?;
            }
        }
        out.write_char('"')?;
        Ok(())
    }

    fn write_debug(&self, out: &mut Out<'_>, regs: Regs, item: &DebugItem<'a>) -> Result<()> {
        match *item {
            DebugItem::Prologue => out.write_str(".prologue")?,
            DebugItem::Source(name) => {
                out.write_str(".source")?;
                if name.is_some() {
                    out.write_char(' ')?;
                    write_quoted(out, &self.dex.string(name)?)?;
                }
            }
            DebugItem::Line(line) => write!(out, ".line {line}")?,
            DebugItem::StartLocal { reg, local } => {
                out.write_str(".local ")?;
                regs.write(out, i64::from(reg))?;
                if !local.is_empty() {
                    out.write_str(", ")?;
                    self.write_local(out, &local)?;
                }
            }
            DebugItem::EndLocal { reg, local } | DebugItem::RestartLocal { reg, local } => {
                out.write_str(if matches!(item, DebugItem::EndLocal { .. }) {
                    ".end local "
                } else {
                    ".restart local "
                })?;
                regs.write(out, i64::from(reg))?;
                if !local.is_empty() {
                    out.write_str("    # ")?;
                    self.write_local(out, &local)?;
                }
            }
        }
        Ok(())
    }

    /// The method an invoke calls when it is a synthetic accessor of this
    /// file that baksmali would comment, as its index in
    /// [`Printer::accessors`](crate::Printer).
    fn accessor_comment(&mut self, insn: &Insn) -> Result<Option<u32>> {
        let Some((RefKind::Method, idx)) = insn.index() else {
            return Ok(None);
        };
        let dex = self.dex;
        if idx >= dex.method_ids().len() {
            return Ok(None);
        }
        let found = if let Some(&cached) = self.accessors.get(&idx) {
            cached
        } else {
            let found = self.find_accessor(MethodIdx(idx))?;
            self.accessors.insert(idx, found);
            found
        };
        Ok(found.map(|_| idx))
    }

    /// The first method with code of class `class` named `name` with
    /// prototype `proto`, in class-data order, as a walk of the class data
    /// that stops at the first match finds it. The class's methods are
    /// indexed on its first lookup (reading the class data is itself linear
    /// in the class's members), so that every later lookup costs the same
    /// however many methods the class has; a lookup the index cannot answer
    /// because reading the class stopped at an error gets that error, as the
    /// walk would have.
    fn class_method(
        &mut self,
        class: ClassDefIdx,
        name: StringIdx,
        proto: ProtoIdx,
    ) -> Result<Option<(EncodedMethod, Offset)>> {
        if !self.accessor_index.classes.contains_key(&class) {
            let error = self.index_class_methods(class).err();
            self.accessor_index.classes.insert(class, error);
        }
        if let Some(&found) = self.accessor_index.methods.get(&(class, name, proto)) {
            return Ok(Some(found));
        }
        match self.accessor_index.classes.get(&class) {
            Some(Some(e)) => Err(e.clone().into()),
            _ => Ok(None),
        }
    }

    /// Adds the methods with code of class `class` to the accessor index,
    /// up to the first one that cannot be read.
    fn index_class_methods(&mut self, class: ClassDefIdx) -> dexrs_format::Result<()> {
        let dex = self.dex;
        let def = dex.class_def(class)?;
        let Some(data) = dex.class_data(&def)? else {
            return Ok(());
        };
        let methods = &mut self.accessor_index.methods;
        for method in data.direct_methods().chain(data.virtual_methods()) {
            let method = method?;
            let Some(code_off) = method.code_off else {
                continue;
            };
            let id = dex.method(method.method_idx)?;
            methods
                .entry((class, id.name, id.proto))
                .or_insert((method, code_off));
        }
        Ok(())
    }

    /// dexlib2's `SyntheticAccessorResolver.getAccessedMember`.
    fn find_accessor(&mut self, m: MethodIdx) -> Result<Option<Accessor>> {
        let dex = self.dex;
        let id = dex.method(m)?;
        if !dex.string(id.name)?.as_bytes().starts_with(b"access$") {
            return Ok(None);
        }
        let Some(class) = self.class_of_type(id.class) else {
            return Ok(None);
        };
        let Some((method, code_off)) = self.class_method(class, id.name, id.proto)? else {
            return Ok(None);
        };
        if !method.access.is_synthetic() {
            return Ok(None);
        }
        let code = dex.code(code_off)?;
        let mut insns = std::mem::take(&mut self.scratch.accessor_insns);
        let swept = sweep(code.insns, dex.version().number(), code_off, &mut insns);
        let kind = accessor::test(&insns);
        let first = insns.first().and_then(Ins::insn);
        self.scratch.accessor_insns = insns;
        swept?;
        if kind < 0 {
            return Ok(None);
        }
        let member = match first.and_then(Insn::index) {
            Some((RefKind::Field, f)) => Member::Field(f),
            Some((RefKind::Method, m)) => Member::Method(m),
            _ => return Ok(None),
        };
        Ok(Some(Accessor { kind, member }))
    }

    /// Whether an index operand names an item that exists, as dexlib2's
    /// `validateReference` checks it, with the text it prints for the
    /// reference otherwise. `Some(message)` is the comment baksmali writes
    /// before the instruction it comments out.
    fn invalid_reference(&self, kind: RefKind, idx: u32) -> Option<&'static str> {
        let dex = self.dex;
        let len = match kind {
            RefKind::String => dex.string_ids().len(),
            RefKind::Type => dex.type_ids().len(),
            RefKind::Field => dex.field_ids().len(),
            RefKind::Method => dex.method_ids().len(),
            RefKind::Proto => dex.proto_ids().len(),
            RefKind::CallSite => dex.call_site_ids().len(),
            RefKind::MethodHandle => dex.method_handles().len(),
            RefKind::None => return None,
        };
        if idx >= len {
            return Some("Invalid reference");
        }
        if kind == RefKind::MethodHandle {
            let defined = dex
                .method_handle(MethodHandleIdx(idx))
                .is_ok_and(|h| !matches!(h.kind, MethodHandleKind::Unknown(_)));
            if !defined {
                return Some(
                    "com.android.tools.smali.util.ExceptionWithContext: Invalid method handle type",
                );
            }
        }
        None
    }

    /// Writes the reference an instruction operand names.
    fn write_reference(&self, out: &mut Out<'_>, kind: RefKind, idx: u32) -> Result<()> {
        let dex = self.dex;
        match kind {
            RefKind::String => write_quoted(out, &dex.string(StringIdx(idx))?),
            RefKind::Type => write_type(out, dex, TypeIdx(idx)),
            RefKind::Field => write_field_ref(out, dex, dexrs_format::FieldIdx(idx)),
            RefKind::Method => write_method_ref(out, dex, MethodIdx(idx)),
            RefKind::Proto => write_proto(out, dex, ProtoIdx(idx)),
            RefKind::MethodHandle => write_method_handle(out, dex, MethodHandleIdx(idx)),
            RefKind::CallSite => self.write_call_site(out, CallSiteIdx(idx)),
            RefKind::None => Ok(()),
        }
    }

    /// Writes `call_site_N("name", (proto), args...)@linker`, as baksmali's
    /// `writeCallSite`.
    fn write_call_site(&self, out: &mut Out<'_>, idx: CallSiteIdx) -> Result<()> {
        let dex = self.dex;
        let site = dex.call_site(idx)?;
        write!(out, "call_site_{}(", idx.0)?;
        write_quoted(out, &dex.string(site.method_name)?)?;
        out.write_str(", ")?;
        write_proto(out, dex, site.proto)?;
        for arg in site.extra_args() {
            out.write_str(", ")?;
            write_value(out, dex, &arg?)?;
        }
        out.write_str(")@")?;
        let handle = dex.method_handle(site.method_handle)?;
        match (handle.kind, handle.method()) {
            (MethodHandleKind::InvokeStatic, Some(m)) => write_method_ref(out, dex, m),
            _ => Err(Error::Malformed {
                at: site.offset(),
                what: "call site linker is not an invoke-static method handle",
            }),
        }
    }

    /// Writes one instruction, printed at `addr`.
    fn write_insn(
        &mut self,
        out: &mut Out<'_>,
        code: &Code<'a>,
        regs: Regs,
        eff: Eff,
        addr: i64,
    ) -> Result<()> {
        let Some(ins) = self.scratch.insns.get(eff.ins as usize).copied() else {
            return Ok(());
        };
        match ins.op {
            Op::Unknown(original) => {
                write!(out, "#unknown opcode: 0x{original:x}\nnop")?;
                if self.options.offsets {
                    write!(out, "    # @0x{:x}", ins.at)?;
                }
                Ok(())
            }
            Op::Odex(o) => {
                out.write_str("#disallowed odex opcode\n#")?;
                write_odex(out, regs, &o)?;
                out.write_str("\nnop")?;
                if self.options.offsets {
                    write!(out, "    # @0x{:x}", ins.at)?;
                }
                Ok(())
            }
            Op::Insn(insn) if insn.is_payload() => self.write_payload(out, code, &insn, addr),
            Op::Insn(insn) => self.write_regular(out, regs, &insn, eff, addr),
        }
    }

    fn write_regular(
        &mut self,
        out: &mut Out<'_>,
        regs: Regs,
        insn: &Insn,
        eff: Eff,
        addr: i64,
    ) -> Result<()> {
        let mut comment_out = false;
        let mut invalid = None;
        if let Some((kind, idx)) = insn.index() {
            if let Some(message) = self.invalid_reference(kind, idx) {
                out.write_char('#')?;
                out.write_str(message)?;
                if kind == RefKind::MethodHandle && message.starts_with("com.") {
                    let code = self
                        .dex
                        .method_handle(MethodHandleIdx(idx))
                        .map_or(0, |h| h.kind.code());
                    write!(out, ": {code}")?;
                }
                out.write_char('\n')?;
                comment_out = true;
                invalid = Some((kind, idx));
            }
        }
        if let Some(p) = insn.proto_index() {
            if self.invalid_reference(RefKind::Proto, p).is_some() {
                // baksmali fails on the second reference of
                // invoke-polymorphic when it does not exist.
                return Err(Error::Malformed {
                    at: self.scratch.code_off,
                    what: "invoke-polymorphic prototype index out of range",
                });
            }
        }
        if insn.format() == Format::F31t && !self.payload_is_valid(insn, eff, addr) {
            out.write_str("#invalid payload reference\n")?;
            comment_out = true;
        }
        if comment_out {
            out.write_char('#')?;
        }
        out.write_str(insn.name())?;
        let reference = |p: &Self, out: &mut Out<'_>| -> Result<()> {
            match (invalid, insn.index()) {
                (Some((kind, idx)), _) => {
                    write!(out, "{}@{}", invalid_name(kind), idx as i32)?;
                    Ok(())
                }
                (None, Some((kind, idx))) => p.write_reference(out, kind, idx),
                (None, None) => Ok(()),
            }
        };
        let mut wrote_offset = false;
        let va = i64::from(insn.va());
        let vb = i64::from(insn.vb());
        match insn.format() {
            Format::F10t | Format::F20t | Format::F30t => {
                out.write_char(' ')?;
                self.write_label(out, self.branch_label(insn, eff, addr))?;
            }
            Format::F11n => {
                out.write_char(' ')?;
                regs.write(out, va)?;
                out.write_str(", ")?;
                write_int_or_long(out, insn.literal())?;
            }
            Format::F11x => {
                out.write_char(' ')?;
                regs.write(out, va)?;
            }
            Format::F12x | Format::F22x | Format::F32x => {
                out.write_char(' ')?;
                regs.write(out, va)?;
                out.write_str(", ")?;
                regs.write(out, vb)?;
            }
            Format::F21c | Format::F31c => {
                out.write_char(' ')?;
                regs.write(out, va)?;
                out.write_str(", ")?;
                reference(self, out)?;
            }
            Format::F21h | Format::F21s | Format::F31i | Format::F51l => {
                out.write_char(' ')?;
                regs.write(out, va)?;
                out.write_str(", ")?;
                write_int_or_long(out, insn.literal())?;
                let off = (self.options.offsets && !comment_out).then_some(insn.at().0);
                if insn.is_wide_dest() {
                    write_double_comment_with_offset(out, insn.literal(), off)?;
                } else {
                    write_float_comment_with_offset(out, insn.literal() as i32, off)?;
                }
                wrote_offset = off.is_some();
            }
            Format::F21t | Format::F31t => {
                out.write_char(' ')?;
                regs.write(out, va)?;
                out.write_str(", ")?;
                self.write_label(out, self.branch_label(insn, eff, addr))?;
            }
            Format::F22b | Format::F22s => {
                out.write_char(' ')?;
                regs.write(out, va)?;
                out.write_str(", ")?;
                regs.write(out, vb)?;
                out.write_str(", ")?;
                write_int_or_long(out, insn.literal())?;
            }
            Format::F22c | Format::F22cs => {
                out.write_char(' ')?;
                regs.write(out, va)?;
                out.write_str(", ")?;
                regs.write(out, vb)?;
                out.write_str(", ")?;
                reference(self, out)?;
            }
            Format::F22t => {
                out.write_char(' ')?;
                regs.write(out, va)?;
                out.write_str(", ")?;
                regs.write(out, vb)?;
                out.write_str(", ")?;
                self.write_label(out, self.branch_label(insn, eff, addr))?;
            }
            Format::F23x => {
                out.write_char(' ')?;
                regs.write(out, va)?;
                out.write_str(", ")?;
                regs.write(out, vb)?;
                out.write_str(", ")?;
                regs.write(out, i64::from(insn.vc()))?;
            }
            Format::F35c | Format::F35ms | Format::F35mi => {
                out.write_char(' ')?;
                regs.write_list(out, insn.regs())?;
                out.write_str(", ")?;
                reference(self, out)?;
            }
            Format::F3rc | Format::F3rms | Format::F3rmi => {
                out.write_char(' ')?;
                let (first, count) = insn.register_range().unwrap_or((0, 0));
                regs.write_range(out, i64::from(first), i64::from(count))?;
                out.write_str(", ")?;
                reference(self, out)?;
            }
            Format::F45cc => {
                out.write_char(' ')?;
                regs.write_list(out, insn.regs())?;
                out.write_str(", ")?;
                reference(self, out)?;
                out.write_str(", ")?;
                write_proto(out, self.dex, ProtoIdx(insn.proto_index().unwrap_or(0)))?;
            }
            Format::F4rcc => {
                out.write_char(' ')?;
                let (first, count) = insn.register_range().unwrap_or((0, 0));
                regs.write_range(out, i64::from(first), i64::from(count))?;
                out.write_str(", ")?;
                reference(self, out)?;
                out.write_str(", ")?;
                write_proto(out, self.dex, ProtoIdx(insn.proto_index().unwrap_or(0)))?;
            }
            Format::F10x | Format::F20bc | Format::Payload => {}
        }
        if comment_out {
            out.write_str("\nnop")?;
            if self.options.offsets {
                write!(out, "    # @0x{:x}", insn.at().0)?;
            }
        } else if self.options.offsets && !wrote_offset {
            write!(out, "    # @0x{:x}", insn.at().0)?;
        }
        Ok(())
    }

    /// Whether a `31t` instruction refers to a payload baksmali accepts.
    fn payload_is_valid(&self, insn: &Insn, eff: Eff, addr: i64) -> bool {
        let target = addr + i64::from(eff.retarget.unwrap_or_else(|| insn.target()));
        match insn.opcode() {
            Opcode::PackedSwitch => self.scratch.packed.contains_key(&target),
            Opcode::SparseSwitch => self.scratch.sparse.contains_key(&target),
            _ => self
                .find_payload(target, Opcode::FillArrayDataPayload)
                .is_some(),
        }
    }

    /// Writes a payload printed at `addr`: with labels when a switch refers
    /// to it, commented out with relative targets otherwise.
    fn write_payload(
        &self,
        out: &mut Out<'_>,
        code: &Code<'a>,
        insn: &Insn,
        addr: i64,
    ) -> Result<()> {
        let pos = insn.at().0;
        let base = self.switch_base(insn, addr);
        let target_label = |target: Option<i32>| -> u32 {
            match (base, target) {
                (Some((base, kind)), Some(t)) => self
                    .scratch
                    .label_index
                    .get(&(base + i64::from(t), kind))
                    .copied()
                    .unwrap_or(u32::MAX),
                _ => u32::MAX,
            }
        };
        let bad = || Error::Insn {
            code: self.scratch.code_off,
            source: dexrs_insn::Error::Truncated {
                at: insn.at(),
                need: insn.units(),
                have: 0,
            },
        };
        match insn.opcode() {
            Opcode::PackedSwitchPayload => {
                let p = Packed::read(code.insns, pos).ok_or_else(bad)?;
                let referenced = base.is_some();
                if !referenced {
                    out.begin_comment();
                }
                out.write_str(".packed-switch ")?;
                write_hex(out, if p.len > 0 { i64::from(p.first_key) } else { 0 }, "")?;
                if self.options.offsets {
                    write!(out, "    # @0x{pos:x}")?;
                }
                out.indent(4);
                out.write_char('\n')?;
                for i in 0..p.len {
                    if referenced {
                        self.write_label(out, target_label(p.target(i)))?;
                    } else {
                        write_offset(out, p.target(i).unwrap_or(0))?;
                    }
                    out.write_char('\n')?;
                }
                out.deindent(4);
                out.write_str(".end packed-switch")?;
                if !referenced {
                    out.end_comment();
                }
            }
            Opcode::SparseSwitchPayload => {
                let s = Sparse::read(code.insns, pos).ok_or_else(bad)?;
                let referenced = base.is_some();
                if !referenced {
                    out.begin_comment();
                }
                out.write_str(".sparse-switch")?;
                if self.options.offsets {
                    write!(out, "    # @0x{pos:x}")?;
                }
                out.write_char('\n')?;
                out.indent(4);
                for i in 0..s.len {
                    let entry = s.entry(i);
                    let (key, target) = entry.unwrap_or((0, 0));
                    write_hex(out, i64::from(key), "")?;
                    out.write_str(" -> ")?;
                    if referenced {
                        self.write_label(out, target_label(entry.map(|(_, t)| t)))?;
                    } else {
                        write_offset(out, target)?;
                    }
                    out.write_char('\n')?;
                }
                out.deindent(4);
                out.write_str(".end sparse-switch")?;
                if !referenced {
                    out.end_comment();
                }
            }
            _ => {
                let a = ArrayData::read(code.insns, pos).ok_or_else(bad)?;
                // dexlib2 reads a width of zero as an empty array of bytes.
                let (width, count) = if a.width == 0 {
                    (1, 0)
                } else {
                    (a.width, a.count)
                };
                if count > 0 && !matches!(width, 1 | 2 | 4 | 8) {
                    // No array takes such elements and `smali` cannot write them, so the bytes
                    // go in a comment: packers append such payloads, which no instruction
                    // refers to, to make tools reject the class.
                    out.begin_comment();
                    write!(out, ".array-data {width}")?;
                    if self.options.offsets {
                        write!(out, "    # @0x{pos:x}")?;
                    }
                    out.write_char('\n')?;
                    out.indent(4);
                    for element in a.raw_elements() {
                        for byte in element {
                            write!(out, "{byte:02x}")?;
                        }
                        out.write_char('\n')?;
                    }
                    out.deindent(4);
                    out.write_str(".end array-data")?;
                    out.end_comment();
                    return Ok(());
                }
                write!(out, ".array-data {width}")?;
                if self.options.offsets {
                    write!(out, "    # @0x{pos:x}")?;
                }
                out.write_char('\n')?;
                out.indent(4);
                let suffix = match width {
                    1 => "t",
                    2 => "s",
                    _ => "",
                };
                for i in 0..count {
                    let v = a.element(i).unwrap_or(0);
                    write_int_or_long(out, v)?;
                    out.write_str(suffix)?;
                    if width == 8 {
                        write_double_comment(out, v)?;
                    } else if width == 4 {
                        write_float_comment(out, v as i32)?;
                    }
                    out.write_char('\n')?;
                }
                out.deindent(4);
                out.write_str(".end array-data")?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
impl Printer<'_, '_> {
    /// How many items the last method with code collected.
    pub(crate) fn item_count(&self) -> usize {
        self.scratch.items.len()
    }
}

/// The name dexlib2 gives an invalid reference of `kind`.
const fn invalid_name(kind: RefKind) -> &'static str {
    match kind {
        RefKind::String => "string",
        RefKind::Type => "type",
        RefKind::Field => "field",
        RefKind::Method => "method",
        RefKind::Proto => "proto",
        RefKind::CallSite => "callsite",
        RefKind::MethodHandle => "methodhandle",
        RefKind::None => "reference",
    }
}

/// Writes a relative target of a payload no switch refers to: `+N` or `-N`.
fn write_offset(out: &mut dyn fmt::Write, t: i32) -> fmt::Result {
    if t >= 0 {
        out.write_char('+')?;
    }
    write!(out, "{t}")
}

/// Writes an optimized-only instruction as baksmali would print it.
fn write_odex(out: &mut Out<'_>, regs: Regs, o: &OdexInsn) -> fmt::Result {
    out.write_str(o.name)?;
    match o.format {
        OdexFormat::F10x => {}
        OdexFormat::F22cs => {
            out.write_char(' ')?;
            regs.write(out, i64::from(o.regs[0]))?;
            out.write_str(", ")?;
            regs.write(out, i64::from(o.regs[1]))?;
            write!(out, ", field@0x{:x}", o.index)?;
        }
        OdexFormat::F35ms => {
            out.write_char(' ')?;
            let regs_used = if o.count <= 5 { o.count as usize } else { 0 };
            regs.write_list(out, o.regs.get(..regs_used).unwrap_or_default())?;
            write!(out, ", vtable@{}", o.index)?;
        }
        OdexFormat::F3rms => {
            out.write_char(' ')?;
            regs.write_range(out, i64::from(o.first), i64::from(o.count))?;
            write!(out, ", vtable@{}", o.index)?;
        }
    }
    Ok(())
}

/// Writes the hidden-API keywords of a member, as dexlib2's
/// `HiddenApiRestriction` names them, each followed by a space.
pub(crate) fn write_hidden(out: &mut dyn fmt::Write, flags: Option<u32>) -> fmt::Result {
    const NAMES: [&str; 7] = [
        "whitelist",
        "greylist",
        "blacklist",
        "greylist-max-o",
        "greylist-max-p",
        "greylist-max-q",
        "greylist-max-r",
    ];
    let Some(value) = flags else {
        return Ok(());
    };
    // 7 is dexlib2's "no restrictions".
    if value == 7 {
        return Ok(());
    }
    if let Some(name) = NAMES.get((value & 7) as usize) {
        out.write_str(name)?;
        out.write_char(' ')?;
    }
    if value & 8 != 0 {
        out.write_str("core-platform-api ")?;
    }
    if value & 16 != 0 {
        out.write_str("test-api ")?;
    }
    Ok(())
}
