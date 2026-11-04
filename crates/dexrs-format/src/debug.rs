//! `debug_info_item`: parameter names, the line table and local variables.
//!
//! A debug info item is a header (the first line number and the parameter
//! names) followed by a byte-coded state machine. The machine keeps an
//! address in code units and a line number; every opcode either moves them
//! or emits an entry at the current position. [`DebugInfo::events`] runs the
//! machine and yields one [`DebugEvent`] per emitting opcode with the state
//! applied, so a consumer never sees the raw `ADVANCE_PC` and `ADVANCE_LINE`
//! steps. [`DebugInfo::local_variables`] folds the events into the table of
//! local-variable ranges that a disassembler prints and a decompiler reads,
//! the way the ART runtime computes it for its debugger.
//!
//! Lines and addresses are 32-bit unsigned and wrap, as they do in ART:
//! nothing in the format bounds them, ART's verifier accepts any
//! `DBG_ADVANCE_PC`, and its decoder adds with `uint32_t` arithmetic. An
//! address past the method's `insns_size` is therefore not an error here;
//! a consumer that maps addresses to instructions checks them against the
//! code item.
//!
//! `DBG_SET_PROLOGUE_END` and `DBG_SET_EPILOGUE_BEGIN` set flags that the
//! format attaches to the next position entry. [`DebugInfo::events`] reports
//! them where they occur, as [`DebugEventKind::PrologueEnd`] and
//! [`DebugEventKind::EpilogueBegin`] at the opcode's address (which is where
//! baksmali prints `.prologue` and `.epilogue`); a line-table consumer that
//! wants the specification's meaning applies the flag to the next
//! [`Position`](DebugEventKind::Position) event.

use std::fmt;

use crate::Dex;
use crate::bytes::{Cursor, off, read_u8, uleb128p1};
use crate::class_data::EncodedMethod;
use crate::code::Code;
use crate::error::{Error, Result};
use crate::ids::{CodeUnit, Offset, StringIdx, TypeIdx};
use crate::types::TypeList;

/// `DBG_END_SEQUENCE`: the end of the item.
pub const DBG_END_SEQUENCE: u8 = 0x00;
/// `DBG_ADVANCE_PC`: adds a ULEB128 to the address.
pub const DBG_ADVANCE_PC: u8 = 0x01;
/// `DBG_ADVANCE_LINE`: adds an SLEB128 to the line.
pub const DBG_ADVANCE_LINE: u8 = 0x02;
/// `DBG_START_LOCAL`: a local starts in a register.
pub const DBG_START_LOCAL: u8 = 0x03;
/// `DBG_START_LOCAL_EXTENDED`: a local with a generic signature starts.
pub const DBG_START_LOCAL_EXTENDED: u8 = 0x04;
/// `DBG_END_LOCAL`: the local in a register goes out of scope.
pub const DBG_END_LOCAL: u8 = 0x05;
/// `DBG_RESTART_LOCAL`: the last local of a register comes back in scope.
pub const DBG_RESTART_LOCAL: u8 = 0x06;
/// `DBG_SET_PROLOGUE_END`: the next position entry ends the method prologue.
pub const DBG_SET_PROLOGUE_END: u8 = 0x07;
/// `DBG_SET_EPILOGUE_BEGIN`: the next position entry begins the method epilogue.
pub const DBG_SET_EPILOGUE_BEGIN: u8 = 0x08;
/// `DBG_SET_FILE`: the source file changes.
pub const DBG_SET_FILE: u8 = 0x09;
/// The first special opcode; `0x0a` to `0xff` each move the address and the
/// line and emit a position.
pub const DBG_FIRST_SPECIAL: u8 = 0x0a;
/// The most parameter names a `debug_info_item` may declare: a method has
/// at most 65536 parameters, and ART's verifier rejects a larger
/// `parameters_size`.
pub const MAX_PARAMETER_NAMES: u32 = 0x1_0000;
/// The smallest line change a special opcode encodes.
pub const DBG_LINE_BASE: i32 = -4;
/// The number of line changes a special opcode can encode.
pub const DBG_LINE_RANGE: u8 = 15;

fn malformed(at: usize, what: &'static str) -> Error {
    Error::Malformed { at: off(at), what }
}

/// A `debug_info_item`.
///
/// Parsing validates the header; the state machine is decoded by
/// [`events`](Self::events).
#[derive(Clone, Copy)]
pub struct DebugInfo<'a> {
    file: &'a [u8],
    at: Offset,
    line_start: u32,
    parameters_size: u32,
    names_at: usize,
    events_at: usize,
}

impl<'a> DebugInfo<'a> {
    /// Parses the header of the item at `at` in `file`: `line_start`,
    /// `parameters_size` and the parameter names. More than
    /// [`MAX_PARAMETER_NAMES`] names is [`Error::Malformed`], checked before
    /// any name is read, as ART's verifier checks it.
    pub fn parse(file: &'a [u8], at: Offset) -> Result<Self> {
        let mut c = Cursor::new(file, at.as_usize());
        let line_start = c.uleb128()?;
        let parameters_size = c.uleb128()?;
        if parameters_size > MAX_PARAMETER_NAMES {
            return Err(Error::Malformed {
                at,
                what: "more than 65536 debug parameter names",
            });
        }
        let names_at = c.pos();
        for _ in 0..parameters_size {
            c.uleb128()?;
        }
        Ok(Self {
            file,
            at,
            line_start,
            parameters_size,
            names_at,
            events_at: c.pos(),
        })
    }

    /// Where the item starts.
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }

    /// `line_start`: the line number the state machine starts from.
    #[must_use]
    pub const fn line_start(&self) -> u32 {
        self.line_start
    }

    /// `parameters_size`: the number of parameter names.
    #[must_use]
    pub const fn parameters_size(&self) -> u32 {
        self.parameters_size
    }

    /// Where the state machine's bytes start.
    #[must_use]
    pub fn events_offset(&self) -> Offset {
        off(self.events_at)
    }

    /// The parameter names, one per method parameter in order, not counting
    /// `this`; [`StringIdx::NONE`] for a parameter without a name.
    #[must_use]
    pub const fn parameter_names(&self) -> ParameterNames<'a> {
        ParameterNames {
            file: self.file,
            pos: self.names_at,
            remaining: self.parameters_size,
        }
    }

    /// Runs the state machine, yielding every emitting opcode as an event.
    #[must_use]
    pub const fn events(&self) -> DebugEvents<'a> {
        DebugEvents {
            file: self.file,
            pos: self.events_at,
            address: CodeUnit(0),
            line: self.line_start,
            done: false,
        }
    }

    /// The line table: the [`Position`](DebugEventKind::Position) events only.
    #[must_use]
    pub const fn positions(&self) -> Positions<'a> {
        Positions {
            events: self.events(),
        }
    }

    /// Computes the local-variable table of the method into `table`, the
    /// way the ART runtime does for its debugger: `this` and the parameters
    /// occupy the last `ins_size` registers from address 0, a local that
    /// starts in a live register ends the previous one (which is dropped
    /// when that happens at address 0, the empty range javac leaves when it
    /// restarts a parameter with a generic signature), ending a dead
    /// register is ignored, restarting a live one is ignored, and the locals
    /// still live at `DBG_END_SEQUENCE` end at `insns_size`. The entries are
    /// in the order the ranges close.
    ///
    /// `dex` resolves parameter types, because `long` and `double` take two
    /// registers. Fails when a register lies outside the frame or the
    /// number of parameter names differs from the prototype's parameter
    /// count, as ART then refuses to decode the item.
    pub fn local_variables(
        &self,
        dex: &Dex<'_>,
        frame: &DebugFrame<'_>,
        table: &mut LocalVarTable,
    ) -> Result<()> {
        let at = self.at.as_usize();
        let registers = usize::from(frame.registers_size);
        table.clear();
        table.live.extend((0..registers).map(|reg| {
            (
                LocalVar {
                    reg: reg as u16,
                    ..LocalVar::EMPTY
                },
                false,
            )
        }));
        if frame.ins_size > frame.registers_size {
            return Err(malformed(at, "ins_size exceeds registers_size"));
        }
        let mut arg_reg = registers - usize::from(frame.ins_size);
        let mut place = |reg: usize, name: LocalName, type_: TypeIdx| -> Result<()> {
            let Some(slot) = table.live.get_mut(reg) else {
                return Err(malformed(at, "parameter register outside the frame"));
            };
            *slot = (
                LocalVar {
                    reg: reg as u16,
                    name,
                    type_,
                    signature: StringIdx::NONE,
                    start: CodeUnit(0),
                    end: CodeUnit(0),
                },
                true,
            );
            Ok(())
        };
        if let Some(this) = frame.this {
            place(arg_reg, LocalName::This, this)?;
            arg_reg += 1;
        }
        if self.parameters_size != frame.params.len() {
            return Err(malformed(
                at,
                "debug info parameter count differs from the prototype",
            ));
        }
        for (name, type_) in self.parameter_names().zip(frame.params.iter()) {
            place(arg_reg, LocalName::from_idx(name), type_)?;
            let wide = matches!(dex.type_desc(type_)?.as_bytes(), [b'J' | b'D']);
            arg_reg += if wide { 2 } else { 1 };
        }
        for event in self.events() {
            let event = event?;
            let (reg, kind) = match event.kind {
                DebugEventKind::StartLocal { reg, .. }
                | DebugEventKind::EndLocal { reg }
                | DebugEventKind::RestartLocal { reg } => (usize::from(reg), event.kind),
                _ => continue,
            };
            let Some((var, live)) = table.live.get_mut(reg) else {
                return Err(malformed(at, "debug register outside the frame"));
            };
            match kind {
                DebugEventKind::StartLocal {
                    name,
                    type_,
                    signature,
                    ..
                } => {
                    // ART drops the empty range an implicit parameter
                    // leaves when a local restarts it at address 0, as
                    // javac does to attach a generic signature; a range
                    // that is empty elsewhere is kept, as ART keeps it.
                    if *live && event.address != CodeUnit(0) {
                        var.end = event.address;
                        table.vars.push(*var);
                    }
                    *var = LocalVar {
                        reg: reg as u16,
                        name: LocalName::from_idx(name),
                        type_,
                        signature,
                        start: event.address,
                        end: event.address,
                    };
                    *live = true;
                }
                DebugEventKind::EndLocal { .. } if *live => {
                    var.end = event.address;
                    table.vars.push(*var);
                    *live = false;
                }
                DebugEventKind::RestartLocal { .. } if !*live => {
                    var.start = event.address;
                    *live = true;
                }
                _ => {}
            }
        }
        for (var, live) in &mut table.live {
            if *live {
                var.end = CodeUnit(frame.insns_size);
                table.vars.push(*var);
                *live = false;
            }
        }
        Ok(())
    }
}

impl fmt::Debug for DebugInfo<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DebugInfo")
            .field("at", &self.at)
            .field("line_start", &self.line_start)
            .field("parameters_size", &self.parameters_size)
            .finish()
    }
}

/// Iterator over the parameter names of a [`DebugInfo`].
#[derive(Clone)]
pub struct ParameterNames<'a> {
    file: &'a [u8],
    pos: usize,
    remaining: u32,
}

impl Iterator for ParameterNames<'_> {
    type Item = StringIdx;

    fn next(&mut self) -> Option<StringIdx> {
        if self.remaining == 0 {
            return None;
        }
        // The names were validated when the item was parsed.
        let (idx, n) = uleb128p1(self.file, self.pos).ok()?;
        self.pos += n;
        self.remaining -= 1;
        Some(StringIdx(idx))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining as usize, Some(self.remaining as usize))
    }
}

impl ExactSizeIterator for ParameterNames<'_> {}

impl std::iter::FusedIterator for ParameterNames<'_> {}

impl fmt::Debug for ParameterNames<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.clone()).finish()
    }
}

/// What a debug event records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DebugEventKind {
    /// A line-table entry: the event's address starts the event's line. A
    /// [`PrologueEnd`](Self::PrologueEnd) or
    /// [`EpilogueBegin`](Self::EpilogueBegin) since the previous position
    /// applies to this one.
    Position,
    /// A local variable starts in `reg` (`DBG_START_LOCAL` and
    /// `DBG_START_LOCAL_EXTENDED`).
    StartLocal {
        /// The register.
        reg: u16,
        /// The name, or [`StringIdx::NONE`].
        name: StringIdx,
        /// The type, or [`TypeIdx::NONE`].
        type_: TypeIdx,
        /// The generic signature, or [`StringIdx::NONE`] (always for the
        /// non-extended opcode).
        signature: StringIdx,
    },
    /// The local in `reg` goes out of scope.
    EndLocal {
        /// The register.
        reg: u16,
    },
    /// The local that last lived in `reg` comes back in scope.
    RestartLocal {
        /// The register.
        reg: u16,
    },
    /// `DBG_SET_PROLOGUE_END`, reported at the opcode's address. The format
    /// means that the next [`Position`](Self::Position) event ends the
    /// method prologue (a place for a method breakpoint); the flag stays
    /// pending until that event.
    PrologueEnd,
    /// `DBG_SET_EPILOGUE_BEGIN`, reported at the opcode's address. The
    /// format means that the next [`Position`](Self::Position) event
    /// begins the method epilogue; the flag stays pending until that event.
    EpilogueBegin,
    /// The source file changes to the string, or to none for
    /// [`StringIdx::NONE`].
    SetFile(StringIdx),
}

/// One emitting step of the debug state machine, with the address and line
/// in force when it was emitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DebugEvent {
    /// The address, in code units from the start of the instructions.
    pub address: CodeUnit,
    /// The line number.
    pub line: u32,
    /// What happened.
    pub kind: DebugEventKind,
}

/// Iterator over the events of a [`DebugInfo`]. It ends at
/// `DBG_END_SEQUENCE` or after the first error.
#[derive(Clone)]
pub struct DebugEvents<'a> {
    file: &'a [u8],
    pos: usize,
    address: CodeUnit,
    line: u32,
    done: bool,
}

impl DebugEvents<'_> {
    /// Where the next opcode is.
    #[must_use]
    pub fn offset(&self) -> Offset {
        off(self.pos)
    }

    /// The address the machine is at.
    #[must_use]
    pub const fn address(&self) -> CodeUnit {
        self.address
    }

    /// The line the machine is at.
    #[must_use]
    pub const fn line(&self) -> u32 {
        self.line
    }

    /// Whether `DBG_END_SEQUENCE` or an error has been reached.
    #[must_use]
    pub const fn is_done(&self) -> bool {
        self.done
    }

    /// Decodes opcodes until one emits an event, or `DBG_END_SEQUENCE`
    /// (`Ok(None)`).
    fn step(&mut self) -> Result<Option<DebugEvent>> {
        loop {
            let at = self.pos;
            let opcode = read_u8(self.file, at)?;
            let mut c = Cursor::new(self.file, at + 1);
            let register = |c: &mut Cursor<'_>| -> Result<u16> {
                u16::try_from(c.uleb128()?)
                    .map_err(|_| malformed(at, "debug register not below 65536"))
            };
            let kind = match opcode {
                DBG_END_SEQUENCE => {
                    self.pos = c.pos();
                    return Ok(None);
                }
                DBG_ADVANCE_PC => {
                    let delta = c.uleb128()?;
                    self.address = CodeUnit(self.address.0.wrapping_add(delta));
                    self.pos = c.pos();
                    continue;
                }
                DBG_ADVANCE_LINE => {
                    let delta = c.sleb128()?;
                    self.line = self.line.wrapping_add_signed(delta);
                    self.pos = c.pos();
                    continue;
                }
                DBG_START_LOCAL | DBG_START_LOCAL_EXTENDED => {
                    let reg = register(&mut c)?;
                    let name = StringIdx(c.uleb128p1()?);
                    let type_ = TypeIdx(c.uleb128p1()?);
                    let signature = if opcode == DBG_START_LOCAL_EXTENDED {
                        StringIdx(c.uleb128p1()?)
                    } else {
                        StringIdx::NONE
                    };
                    DebugEventKind::StartLocal {
                        reg,
                        name,
                        type_,
                        signature,
                    }
                }
                DBG_END_LOCAL => DebugEventKind::EndLocal {
                    reg: register(&mut c)?,
                },
                DBG_RESTART_LOCAL => DebugEventKind::RestartLocal {
                    reg: register(&mut c)?,
                },
                DBG_SET_PROLOGUE_END => DebugEventKind::PrologueEnd,
                DBG_SET_EPILOGUE_BEGIN => DebugEventKind::EpilogueBegin,
                DBG_SET_FILE => DebugEventKind::SetFile(StringIdx(c.uleb128p1()?)),
                special => {
                    let adjusted = u32::from(special - DBG_FIRST_SPECIAL);
                    let advance = adjusted / u32::from(DBG_LINE_RANGE);
                    self.address = CodeUnit(self.address.0.wrapping_add(advance));
                    let line_delta = DBG_LINE_BASE + (adjusted % u32::from(DBG_LINE_RANGE)) as i32;
                    self.line = self.line.wrapping_add_signed(line_delta);
                    DebugEventKind::Position
                }
            };
            self.pos = c.pos();
            return Ok(Some(DebugEvent {
                address: self.address,
                line: self.line,
                kind,
            }));
        }
    }
}

impl Iterator for DebugEvents<'_> {
    type Item = Result<DebugEvent>;

    fn next(&mut self) -> Option<Result<DebugEvent>> {
        if self.done {
            return None;
        }
        match self.step() {
            Ok(Some(event)) => Some(Ok(event)),
            Ok(None) => {
                self.done = true;
                None
            }
            Err(e) => {
                self.done = true;
                Some(Err(e))
            }
        }
    }
}

impl std::iter::FusedIterator for DebugEvents<'_> {}

impl fmt::Debug for DebugEvents<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DebugEvents")
            .field("at", &off(self.pos))
            .field("address", &self.address)
            .field("line", &self.line)
            .field("done", &self.done)
            .finish()
    }
}

/// Iterator over the line table of a [`DebugInfo`]: the events whose kind
/// is [`Position`](DebugEventKind::Position).
#[derive(Clone, Debug)]
pub struct Positions<'a> {
    events: DebugEvents<'a>,
}

impl Iterator for Positions<'_> {
    type Item = Result<DebugEvent>;

    fn next(&mut self) -> Option<Result<DebugEvent>> {
        loop {
            match self.events.next()? {
                Ok(event) if event.kind != DebugEventKind::Position => {}
                item => return Some(item),
            }
        }
    }
}

impl std::iter::FusedIterator for Positions<'_> {}

/// The name of a local variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LocalName {
    /// The implicit `this` of an instance method, which has no string.
    This,
    /// A named local or parameter.
    Named(StringIdx),
    /// A local or parameter without a name.
    Anonymous,
}

impl LocalName {
    /// `Named`, or `Anonymous` for [`StringIdx::NONE`].
    #[must_use]
    pub const fn from_idx(idx: StringIdx) -> Self {
        if idx.is_none() {
            Self::Anonymous
        } else {
            Self::Named(idx)
        }
    }

    /// The name string, if the name is one.
    #[must_use]
    pub const fn as_idx(self) -> Option<StringIdx> {
        match self {
            Self::Named(idx) => Some(idx),
            Self::This | Self::Anonymous => None,
        }
    }
}

/// One range of a local-variable table: a register holds the variable from
/// `start` up to but not including `end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LocalVar {
    /// The register.
    pub reg: u16,
    /// The name.
    pub name: LocalName,
    /// The type, or [`TypeIdx::NONE`] when the item gives none.
    pub type_: TypeIdx,
    /// The generic signature, or [`StringIdx::NONE`].
    pub signature: StringIdx,
    /// First code unit of the range.
    pub start: CodeUnit,
    /// First code unit after the range.
    pub end: CodeUnit,
}

impl LocalVar {
    const EMPTY: Self = Self {
        reg: 0,
        name: LocalName::Anonymous,
        type_: TypeIdx::NONE,
        signature: StringIdx::NONE,
        start: CodeUnit(0),
        end: CodeUnit(0),
    };

    /// Whether `address` lies inside the range.
    #[must_use]
    pub fn contains(&self, address: CodeUnit) -> bool {
        self.start <= address && address < self.end
    }
}

/// What the local-variable table needs to know about a method's frame.
#[derive(Clone, Copy, Debug)]
pub struct DebugFrame<'a> {
    /// `registers_size` of the code item.
    pub registers_size: u16,
    /// `ins_size` of the code item.
    pub ins_size: u16,
    /// `insns_size` of the code item, where the last ranges end.
    pub insns_size: u32,
    /// The class of `this` for an instance method, `None` for a static one.
    pub this: Option<TypeIdx>,
    /// The parameter types, from the prototype.
    pub params: TypeList<'a>,
}

impl<'a> DebugFrame<'a> {
    /// The frame of `code` with the given `this` type and parameters.
    #[must_use]
    pub fn new(code: &Code<'_>, this: Option<TypeIdx>, params: TypeList<'a>) -> Self {
        Self {
            registers_size: code.registers_size,
            ins_size: code.ins_size,
            insns_size: code.insns_size(),
            this,
            params,
        }
    }
}

/// A local-variable table, reusable across methods so that a walk over many
/// methods allocates a bounded number of times.
#[derive(Clone, Debug, Default)]
pub struct LocalVarTable {
    vars: Vec<LocalVar>,
    /// Per register: the variable it holds and whether it is in scope.
    live: Vec<(LocalVar, bool)>,
}

impl LocalVarTable {
    /// An empty table.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            vars: Vec::new(),
            live: Vec::new(),
        }
    }

    /// Empties the table, keeping its buffers.
    pub fn clear(&mut self) {
        self.vars.clear();
        self.live.clear();
    }

    /// The ranges, in the order they closed.
    #[must_use]
    pub fn vars(&self) -> &[LocalVar] {
        &self.vars
    }

    /// Iterates over the ranges.
    pub fn iter(&self) -> std::slice::Iter<'_, LocalVar> {
        self.vars.iter()
    }

    /// Number of ranges.
    #[must_use]
    pub fn len(&self) -> usize {
        self.vars.len()
    }

    /// Whether there are no ranges.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.vars.is_empty()
    }

    /// The variable that `reg` holds at `address`, if any.
    #[must_use]
    pub fn find(&self, reg: u16, address: CodeUnit) -> Option<&LocalVar> {
        self.vars
            .iter()
            .find(|v| v.reg == reg && v.contains(address))
    }
}

impl<'t> IntoIterator for &'t LocalVarTable {
    type Item = &'t LocalVar;
    type IntoIter = std::slice::Iter<'t, LocalVar>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> Dex<'a> {
    /// The `debug_info_item` at `at`.
    pub fn debug_info(&self, at: Offset) -> Result<DebugInfo<'a>> {
        DebugInfo::parse(self.bytes(), at)
    }

    /// The frame of `method`, whose code item is `code`, for
    /// [`DebugInfo::local_variables`]: `this` is the method's class for an
    /// instance method, and the parameters come from its prototype.
    pub fn debug_frame(&self, method: &EncodedMethod, code: &Code<'_>) -> Result<DebugFrame<'a>> {
        let id = self.method(method.method_idx)?;
        let this = if method.access.is_static() {
            None
        } else {
            Some(id.class)
        };
        Ok(DebugFrame::new(code, this, self.proto(id.proto)?.params))
    }

    /// Computes the local-variable table of `method`, whose code item is
    /// `code`, into `table`. Returns `false`, with an empty table, when the
    /// code item has no debug info.
    pub fn local_variables(
        &self,
        method: &EncodedMethod,
        code: &Code<'_>,
        table: &mut LocalVarTable,
    ) -> Result<bool> {
        let Some(at) = code.debug_info_off else {
            table.clear();
            return Ok(false);
        };
        let info = self.debug_info(at)?;
        let frame = self.debug_frame(method, code)?;
        info.local_variables(self, &frame, table)?;
        Ok(true)
    }
}

/// Encoders for building test input.
#[cfg(test)]
pub(crate) mod build {
    use super::{
        DBG_ADVANCE_LINE, DBG_ADVANCE_PC, DBG_END_LOCAL, DBG_END_SEQUENCE, DBG_FIRST_SPECIAL,
        DBG_LINE_BASE, DBG_LINE_RANGE, DBG_RESTART_LOCAL, DBG_SET_EPILOGUE_BEGIN, DBG_SET_FILE,
        DBG_SET_PROLOGUE_END, DBG_START_LOCAL, DBG_START_LOCAL_EXTENDED,
    };
    use crate::bytes::{encode_sleb128, encode_uleb128, encode_uleb128p1};

    /// The header: `line_start` and the parameter names (`u32::MAX` for none).
    pub(crate) fn header(line_start: u32, names: &[u32]) -> Vec<u8> {
        let mut out = Vec::new();
        encode_uleb128(line_start, &mut out);
        encode_uleb128(names.len() as u32, &mut out);
        for &n in names {
            encode_uleb128p1(n, &mut out);
        }
        out
    }

    pub(crate) fn advance_pc(delta: u32) -> Vec<u8> {
        let mut out = vec![DBG_ADVANCE_PC];
        encode_uleb128(delta, &mut out);
        out
    }

    pub(crate) fn advance_line(delta: i32) -> Vec<u8> {
        let mut out = vec![DBG_ADVANCE_LINE];
        encode_sleb128(delta, &mut out);
        out
    }

    pub(crate) fn start_local(reg: u32, name: u32, type_: u32) -> Vec<u8> {
        let mut out = vec![DBG_START_LOCAL];
        encode_uleb128(reg, &mut out);
        encode_uleb128p1(name, &mut out);
        encode_uleb128p1(type_, &mut out);
        out
    }

    pub(crate) fn start_local_extended(reg: u32, name: u32, type_: u32, sig: u32) -> Vec<u8> {
        let mut out = vec![DBG_START_LOCAL_EXTENDED];
        encode_uleb128(reg, &mut out);
        encode_uleb128p1(name, &mut out);
        encode_uleb128p1(type_, &mut out);
        encode_uleb128p1(sig, &mut out);
        out
    }

    pub(crate) fn end_local(reg: u32) -> Vec<u8> {
        let mut out = vec![DBG_END_LOCAL];
        encode_uleb128(reg, &mut out);
        out
    }

    pub(crate) fn restart_local(reg: u32) -> Vec<u8> {
        let mut out = vec![DBG_RESTART_LOCAL];
        encode_uleb128(reg, &mut out);
        out
    }

    pub(crate) fn prologue_end() -> Vec<u8> {
        vec![DBG_SET_PROLOGUE_END]
    }

    pub(crate) fn epilogue_begin() -> Vec<u8> {
        vec![DBG_SET_EPILOGUE_BEGIN]
    }

    pub(crate) fn set_file(name: u32) -> Vec<u8> {
        let mut out = vec![DBG_SET_FILE];
        encode_uleb128p1(name, &mut out);
        out
    }

    /// The special opcode for an address advance of `addr` (0..17) and a
    /// line advance of `line` (-4..=10).
    pub(crate) fn special(addr: u32, line: i32) -> Vec<u8> {
        let adjusted = addr * u32::from(DBG_LINE_RANGE) + (line - DBG_LINE_BASE) as u32;
        vec![DBG_FIRST_SPECIAL + adjusted as u8]
    }

    pub(crate) fn end_sequence() -> Vec<u8> {
        vec![DBG_END_SEQUENCE]
    }

    /// A whole item from its header and opcode sequences, terminated.
    pub(crate) fn assemble(header: &[u8], ops: &[Vec<u8>]) -> Vec<u8> {
        let mut out = header.to_vec();
        for op in ops {
            out.extend_from_slice(op);
        }
        out.extend(end_sequence());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::build::*;
    use super::*;
    use crate::testfile;

    fn events(bytes: &[u8]) -> Vec<Result<DebugEvent>> {
        DebugInfo::parse(bytes, Offset(0))
            .unwrap()
            .events()
            .collect()
    }

    fn ok_events(bytes: &[u8]) -> Vec<DebugEvent> {
        events(bytes).into_iter().map(Result::unwrap).collect()
    }

    const fn ev(address: u32, line: u32, kind: DebugEventKind) -> DebugEvent {
        DebugEvent {
            address: CodeUnit(address),
            line,
            kind,
        }
    }

    #[test]
    fn header_and_parameter_names() {
        let mut file = vec![0xEE; 2];
        let item = assemble(&header(300, &[5, u32::MAX, 0]), &[]);
        file.extend(&item);
        let info = DebugInfo::parse(&file, Offset(2)).unwrap();
        assert_eq!(info.offset(), Offset(2));
        assert_eq!(info.line_start(), 300);
        assert_eq!(info.parameters_size(), 3);
        assert_eq!(info.events_offset(), Offset(2 + item.len() as u32 - 1));
        let names: Vec<StringIdx> = info.parameter_names().collect();
        assert_eq!(names, [StringIdx(5), StringIdx::NONE, StringIdx(0)]);
        assert_eq!(info.parameter_names().len(), 3);
        assert_eq!(
            format!("{:?}", info.parameter_names()),
            "[StringIdx(5), StringIdx(NONE), StringIdx(0)]"
        );
        assert_eq!(
            format!("{info:?}"),
            "DebugInfo { at: Offset(0x2), line_start: 300, parameters_size: 3 }"
        );
        assert!(info.events().next().is_none(), "an empty machine");
        let no_params = assemble(&header(1, &[]), &[]);
        let info = DebugInfo::parse(&no_params, Offset(0)).unwrap();
        assert_eq!(info.parameter_names().count(), 0);
    }

    #[test]
    fn every_opcode_produces_its_event() {
        use DebugEventKind as K;
        let ops = [
            prologue_end(),
            special(0, 0),        // position 0x0 line 10
            start_local(1, 3, 2), // v1 "x"(3):type 2
            advance_pc(4),
            advance_line(-3),
            special(2, 5), // position 0x6 line 12
            start_local_extended(0, u32::MAX, u32::MAX, 7),
            end_local(1),
            advance_pc(1),
            restart_local(1),
            set_file(4),
            set_file(u32::MAX),
            epilogue_begin(),
            special(0, -4), // position 0x7 line 8
        ];
        let item = assemble(&header(10, &[]), &ops);
        let got = ok_events(&item);
        assert_eq!(
            got,
            [
                ev(0, 10, K::PrologueEnd),
                ev(0, 10, K::Position),
                ev(
                    0,
                    10,
                    K::StartLocal {
                        reg: 1,
                        name: StringIdx(3),
                        type_: TypeIdx(2),
                        signature: StringIdx::NONE
                    }
                ),
                ev(6, 12, K::Position),
                ev(
                    6,
                    12,
                    K::StartLocal {
                        reg: 0,
                        name: StringIdx::NONE,
                        type_: TypeIdx::NONE,
                        signature: StringIdx(7)
                    }
                ),
                ev(6, 12, K::EndLocal { reg: 1 }),
                ev(7, 12, K::RestartLocal { reg: 1 }),
                ev(7, 12, K::SetFile(StringIdx(4))),
                ev(7, 12, K::SetFile(StringIdx::NONE)),
                ev(7, 12, K::EpilogueBegin),
                ev(7, 8, K::Position),
            ]
        );
        let positions: Vec<(u32, u32)> = DebugInfo::parse(&item, Offset(0))
            .unwrap()
            .positions()
            .map(|p| p.map(|p| (p.address.0, p.line)).unwrap())
            .collect();
        assert_eq!(positions, [(0, 10), (6, 12), (7, 8)]);
        let mut it = DebugInfo::parse(&item, Offset(0)).unwrap().events();
        assert!(!it.is_done());
        assert_eq!(it.offset(), Offset(2));
        for _ in 0..11 {
            assert!(it.next().unwrap().is_ok());
        }
        assert_eq!((it.address(), it.line()), (CodeUnit(7), 8));
        assert_eq!(it.next(), None);
        assert!(it.is_done());
        assert_eq!(it.next(), None, "fused");
        assert_eq!(
            format!("{it:?}"),
            format!(
                "DebugEvents {{ at: Offset({:#x}), address: CodeUnit(0x0007), line: 8, done: true }}",
                item.len()
            )
        );
    }

    #[test]
    fn special_opcodes_cover_the_whole_range() {
        for opcode in DBG_FIRST_SPECIAL..=0xFF {
            let adjusted = u32::from(opcode - DBG_FIRST_SPECIAL);
            let item = [&header(100, &[])[..], &[opcode], &[DBG_END_SEQUENCE]].concat();
            let got = ok_events(&item);
            assert_eq!(
                got,
                [ev(
                    adjusted / 15,
                    (100 + DBG_LINE_BASE + (adjusted % 15) as i32) as u32,
                    DebugEventKind::Position
                )],
                "opcode {opcode:#x}"
            );
        }
        assert_eq!(special(0, -4), [0x0a]);
        assert_eq!(special(16, 1), [0xff]);
        assert_eq!(special(1, 0), [0x0a + 15 + 4]);
    }

    #[test]
    fn lines_and_addresses_wrap_like_art() {
        let item = assemble(&header(2, &[]), &[advance_line(-5), special(0, 0)]);
        assert_eq!(ok_events(&item)[0].line, 2u32.wrapping_sub(5));
        let item = assemble(
            &header(0, &[]),
            &[advance_line(i32::MAX), advance_line(1), special(0, 0)],
        );
        assert_eq!(ok_events(&item)[0].line, 0x8000_0000);
        // ART's verifier accepts any DBG_ADVANCE_PC and its decoder adds with
        // uint32_t arithmetic, so an address past u32::MAX wraps.
        let wraps = assemble(
            &header(0, &[]),
            &[advance_pc(u32::MAX), special(0, 1), special(1, 0)],
        );
        assert_eq!(
            ok_events(&wraps),
            [
                ev(u32::MAX, 1, DebugEventKind::Position),
                ev(0, 1, DebugEventKind::Position)
            ]
        );
        let wraps = assemble(
            &header(0, &[]),
            &[advance_pc(u32::MAX), advance_pc(3), special(0, 0)],
        );
        assert_eq!(ok_events(&wraps)[0].address, CodeUnit(2));
    }

    #[test]
    fn prologue_and_epilogue_are_reported_at_their_opcode() {
        // SET_PROLOGUE_END at 0, ADVANCE_PC 3, special(0,+1): the event comes
        // at address 0; the position it flags is the one at address 3.
        let item = assemble(
            &header(1, &[]),
            &[
                prologue_end(),
                advance_pc(3),
                special(0, 1),
                epilogue_begin(),
                special(2, 0),
            ],
        );
        assert_eq!(
            ok_events(&item),
            [
                ev(0, 1, DebugEventKind::PrologueEnd),
                ev(3, 2, DebugEventKind::Position),
                ev(3, 2, DebugEventKind::EpilogueBegin),
                ev(5, 2, DebugEventKind::Position),
            ]
        );
    }

    #[test]
    fn parameter_count_is_bounded_before_any_name_is_read() {
        // 65536 names are allowed; one more is rejected without reading a
        // name, so a hostile count costs nothing.
        let mut item = Vec::new();
        crate::bytes::encode_uleb128(1, &mut item);
        crate::bytes::encode_uleb128(MAX_PARAMETER_NAMES, &mut item);
        item.extend(std::iter::repeat_n(0u8, MAX_PARAMETER_NAMES as usize));
        item.push(DBG_END_SEQUENCE);
        let info = DebugInfo::parse(&item, Offset(0)).unwrap();
        assert_eq!(info.parameter_names().count(), MAX_PARAMETER_NAMES as usize);
        let hostile = [0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F];
        assert_eq!(
            DebugInfo::parse(&hostile, Offset(0)).map(|_| ()),
            Err(Error::Malformed {
                at: Offset(0),
                what: "more than 65536 debug parameter names"
            })
        );
        let one_more = [0x01, 0x81, 0x80, 0x04];
        assert!(matches!(
            DebugInfo::parse(&one_more, Offset(0)),
            Err(Error::Malformed { .. })
        ));
    }

    #[test]
    fn registers_must_be_below_65536() {
        for op in [
            start_local(0x1_0000, 0, 0),
            end_local(0x1_0000),
            restart_local(u32::MAX),
        ] {
            let item = assemble(&header(0, &[]), &[op]);
            assert_eq!(
                events(&item),
                [Err(Error::Malformed {
                    at: Offset(2),
                    what: "debug register not below 65536"
                })]
            );
        }
        let item = assemble(&header(0, &[]), &[end_local(0xFFFF)]);
        assert_eq!(
            ok_events(&item),
            [ev(0, 0, DebugEventKind::EndLocal { reg: 0xFFFF })]
        );
    }

    #[test]
    fn truncation_of_every_opcode_is_an_error() {
        let ops = [
            advance_pc(300),
            advance_line(-300),
            start_local(300, 300, 300),
            start_local_extended(300, 300, 300, 300),
            end_local(300),
            restart_local(300),
            prologue_end(),
            epilogue_begin(),
            set_file(300),
            special(1, 1),
        ];
        for op in &ops {
            let whole = assemble(&header(1, &[]), std::slice::from_ref(op));
            assert!(events(&whole).iter().all(Result::is_ok), "{op:02x?}");
            // Cut anywhere before the terminator: the events end in an error.
            for cut in 2..whole.len() - 1 {
                let got = events(&whole[..cut]);
                let last = got
                    .last()
                    .unwrap_or_else(|| panic!("{op:02x?} cut at {cut}: no error"));
                assert!(
                    matches!(last, Err(Error::Truncated { .. })),
                    "{op:02x?} cut at {cut}: {last:?}"
                );
                assert!(got.iter().take(got.len() - 1).all(Result::is_ok));
            }
        }
        // The header itself.
        let h = header(300, &[300, 300]);
        for cut in 0..h.len() {
            assert!(
                matches!(
                    DebugInfo::parse(&h[..cut], Offset(0)),
                    Err(Error::Truncated { .. })
                ),
                "header cut at {cut}"
            );
        }
        // A parameter count within the bound runs into the end of the input.
        let mut hostile = Vec::new();
        crate::bytes::encode_uleb128(1, &mut hostile);
        crate::bytes::encode_uleb128(MAX_PARAMETER_NAMES, &mut hostile);
        hostile.extend([0u8; 64]);
        assert!(matches!(
            DebugInfo::parse(&hostile, Offset(0)),
            Err(Error::Truncated { .. })
        ));
        // A five-byte line_start ends after its fifth byte, as in ART.
        let long_leb = [0x80, 0x80, 0x80, 0x80, 0x80, 0x00, 0x00];
        let info = DebugInfo::parse(&long_leb, Offset(0)).unwrap();
        assert_eq!((info.line_start(), info.parameters_size()), (0, 0));
        assert_eq!(info.events().next(), None);
    }

    #[test]
    fn stops_at_the_end_of_the_input_without_a_terminator() {
        let mut bytes = header(1, &[]);
        bytes.extend(special(1, 1));
        let got = events(&bytes);
        assert_eq!(got.len(), 2);
        assert!(got[0].is_ok());
        assert_eq!(
            got[1],
            Err(Error::Truncated {
                at: Offset(3),
                need: 1
            })
        );
    }

    /// The minimal file with its one method's code given debug info `item`.
    fn with_debug_info(item: &[u8]) -> Vec<u8> {
        let mut file = testfile::minimal();
        let code = testfile::code_off(&file);
        let at = testfile::append(&mut file, 0x2003, item);
        testfile::patch32(&mut file, code + 8, at as u32);
        file
    }

    fn table_of(dex: &Dex<'_>, frame: &DebugFrame<'_>, item: &[u8]) -> Result<Vec<LocalVar>> {
        let mut table = LocalVarTable::new();
        let info = DebugInfo::parse(item, Offset(0))?;
        info.local_variables(dex, frame, &mut table)?;
        Ok(table.vars().to_vec())
    }

    const fn var(
        reg: u16,
        name: LocalName,
        type_: u32,
        sig: u32,
        start: u32,
        end: u32,
    ) -> LocalVar {
        LocalVar {
            reg,
            name,
            type_: TypeIdx(type_),
            signature: StringIdx(sig),
            start: CodeUnit(start),
            end: CodeUnit(end),
        }
    }

    #[test]
    fn local_variable_table_follows_art() {
        use LocalName::{Anonymous, Named, This};
        let file = testfile::minimal();
        let dex = Dex::open(&file).unwrap();
        // An instance method of LA; (type 1) taking one int (type 0): v2 = this, v3 = param.
        let params = [1u32.to_le_bytes().as_slice(), &[0, 0]].concat();
        let frame = DebugFrame {
            registers_size: 4,
            ins_size: 2,
            insns_size: 10,
            this: Some(TypeIdx(1)),
            params: TypeList::parse(&params, Offset(0)).unwrap(),
        };
        let item = assemble(
            &header(1, &[5]),
            &[
                advance_pc(1),
                start_local(0, 5, 0), // v0 "x":I from 1
                advance_pc(2),
                start_local_extended(0, 1, 2, 3), // v0 "I":LA; sig 3 from 3: ends the first at 3
                start_local(0, 5, 0),             // v0 "x":I again: the previous is kept, empty
                advance_pc(2),
                end_local(3), // the parameter ends at 5
                advance_pc(1),
                restart_local(3), // and restarts at 6
                restart_local(3), // superfluous
                advance_pc(2),
                end_local(0),     // v0 ends at 8
                end_local(0),     // ignored
                restart_local(1), // a register that never held a local
                special(1, 0),
            ],
        );
        let got = table_of(&dex, &frame, &item).unwrap();
        assert_eq!(
            got,
            [
                var(0, Named(StringIdx(5)), 0, NO, 1, 3),
                var(0, Named(StringIdx(1)), 2, 3, 3, 3),
                var(3, Named(StringIdx(5)), 0, NO, 0, 5),
                var(0, Named(StringIdx(5)), 0, NO, 3, 8),
                // Live at the end, in register order.
                var(1, Anonymous, NO, NO, 8, 10),
                var(2, This, 1, NO, 0, 10),
                var(3, Named(StringIdx(5)), 0, NO, 6, 10),
            ]
        );
        let mut table = LocalVarTable::default();
        DebugInfo::parse(&item, Offset(0))
            .unwrap()
            .local_variables(&dex, &frame, &mut table)
            .unwrap();
        assert_eq!(table.len(), 7);
        assert!(!table.is_empty());
        assert_eq!(table.iter().count(), 7);
        assert_eq!((&table).into_iter().count(), 7);
        assert_eq!(
            table.find(0, CodeUnit(2)).map(|v| v.name),
            Some(Named(StringIdx(5)))
        );
        assert_eq!(
            table.find(0, CodeUnit(3)).map(|v| v.start),
            Some(CodeUnit(3))
        );
        assert_eq!(
            table.find(0, CodeUnit(3)).map(|v| v.signature),
            Some(StringIdx::NONE)
        );
        assert_eq!(table.find(0, CodeUnit(8)), None);
        assert_eq!(table.find(3, CodeUnit(5)), None);
        assert_eq!(table.find(2, CodeUnit(9)).map(|v| v.name), Some(This));
        assert!(table.vars()[0].contains(CodeUnit(1)));
        assert!(!table.vars()[0].contains(CodeUnit(3)));
        assert_eq!(LocalName::from_idx(StringIdx::NONE), Anonymous);
        assert_eq!(Named(StringIdx(4)).as_idx(), Some(StringIdx(4)));
        assert_eq!(This.as_idx(), None);
        table.clear();
        assert!(table.is_empty());
        // Reusing the table gives the same result.
        DebugInfo::parse(&item, Offset(0))
            .unwrap()
            .local_variables(&dex, &frame, &mut table)
            .unwrap();
        assert_eq!(table.vars(), &got[..]);
    }

    const NO: u32 = crate::ids::NO_INDEX;

    #[test]
    fn wide_parameters_take_two_registers() {
        // Rename the descriptor "I" to "J" so type 0 is wide; the file is
        // not verified, only read.
        let mut file = testfile::minimal();
        let i = file.windows(3).position(|w| w == b"\x01I\x00").unwrap();
        file[i + 1] = b'J';
        let dex = Dex::open(&file).unwrap();
        // static (J, LA;) in registers 1..4 of 5: J at v1-v2, LA; at v3.
        let params = [2u32.to_le_bytes().as_slice(), &[0, 0, 1, 0]].concat();
        let frame = DebugFrame {
            registers_size: 4,
            ins_size: 3,
            insns_size: 2,
            this: None,
            params: TypeList::parse(&params, Offset(0)).unwrap(),
        };
        let item = assemble(&header(1, &[u32::MAX, 5]), &[]);
        let got = table_of(&dex, &frame, &item).unwrap();
        assert_eq!(
            got,
            [
                var(1, LocalName::Anonymous, 0, NO, 0, 2),
                var(3, LocalName::Named(StringIdx(5)), 1, NO, 0, 2),
            ]
        );
        // A wide parameter that does not fit the frame.
        let frame = DebugFrame {
            registers_size: 3,
            ins_size: 3,
            ..frame
        };
        let params2 = [2u32.to_le_bytes().as_slice(), &[1, 0, 0, 0]].concat();
        let frame = DebugFrame {
            params: TypeList::parse(&params2, Offset(0)).unwrap(),
            ..frame
        };
        assert_eq!(
            table_of(&dex, &frame, &item),
            Ok(vec![
                var(0, LocalName::Anonymous, 1, NO, 0, 2),
                var(1, LocalName::Named(StringIdx(5)), 0, NO, 0, 2),
            ])
        );
        // ART checks only the first register of a pair, so (LA;, J) fits two
        // registers; (J, LA;) puts LA; at register 2 and does not.
        let frame = DebugFrame {
            registers_size: 2,
            ins_size: 2,
            ..frame
        };
        assert!(table_of(&dex, &frame, &item).is_ok());
        let frame = DebugFrame {
            params: TypeList::parse(&params, Offset(0)).unwrap(),
            ..frame
        };
        assert_eq!(
            table_of(&dex, &frame, &item),
            Err(Error::Malformed {
                at: Offset(0),
                what: "parameter register outside the frame"
            })
        );
    }

    #[test]
    fn local_variable_table_rejects_bad_frames() {
        let file = testfile::minimal();
        let dex = Dex::open(&file).unwrap();
        let no_params = TypeList::empty();
        let frame = DebugFrame {
            registers_size: 2,
            ins_size: 1,
            insns_size: 1,
            this: Some(TypeIdx(1)),
            params: no_params,
        };
        let item = assemble(&header(1, &[]), &[start_local(2, 5, 0)]);
        assert_eq!(
            table_of(&dex, &frame, &item),
            Err(Error::Malformed {
                at: Offset(0),
                what: "debug register outside the frame"
            })
        );
        let item = assemble(&header(1, &[]), &[end_local(7)]);
        assert!(table_of(&dex, &frame, &item).is_err());
        let item = assemble(&header(1, &[5]), &[]);
        assert_eq!(
            table_of(&dex, &frame, &item),
            Err(Error::Malformed {
                at: Offset(0),
                what: "debug info parameter count differs from the prototype"
            })
        );
        let bad = DebugFrame {
            ins_size: 3,
            ..frame
        };
        let item = assemble(&header(1, &[]), &[]);
        assert_eq!(
            table_of(&dex, &bad, &item),
            Err(Error::Malformed {
                at: Offset(0),
                what: "ins_size exceeds registers_size"
            })
        );
        let zero_ins_instance = DebugFrame {
            registers_size: 1,
            ins_size: 0,
            ..frame
        };
        assert_eq!(
            table_of(&dex, &zero_ins_instance, &item),
            Err(Error::Malformed {
                at: Offset(0),
                what: "parameter register outside the frame"
            })
        );
        // An error inside the events propagates.
        let item = assemble(&header(1, &[]), &[advance_pc(3), end_local(0x1_0000)]);
        assert!(matches!(
            table_of(&dex, &frame, &item),
            Err(Error::Malformed {
                what: "debug register not below 65536",
                ..
            })
        ));
        // A method without registers and without events has an empty table.
        let empty = DebugFrame {
            registers_size: 0,
            ins_size: 0,
            insns_size: 0,
            this: None,
            params: no_params,
        };
        let item = assemble(&header(1, &[]), &[]);
        assert_eq!(table_of(&dex, &empty, &item), Ok(vec![]));
    }

    #[test]
    fn dex_level_helpers_find_the_item_through_the_code() {
        let item = assemble(&header(7, &[]), &[start_local(0, 5, 0), special(1, 1)]);
        let file = with_debug_info(&item);
        let dex = Dex::open(&file).unwrap();
        let def = dex.class_def(crate::ClassDefIdx(0)).unwrap();
        let data = dex.class_data(&def).unwrap().unwrap();
        let method = data.direct_methods().next().unwrap().unwrap();
        let code = dex.code(method.code_off.unwrap()).unwrap();
        let info = dex.debug_info(code.debug_info_off.unwrap()).unwrap();
        assert_eq!(info.line_start(), 7);
        let frame = dex.debug_frame(&method, &code).unwrap();
        assert_eq!(frame.this, Some(TypeIdx(1)), "<init> is an instance method");
        assert!(frame.params.is_empty());
        assert_eq!(
            (frame.registers_size, frame.ins_size, frame.insns_size),
            (1, 1, 1)
        );
        let mut table = LocalVarTable::new();
        assert_eq!(dex.local_variables(&method, &code, &mut table), Ok(true));
        assert_eq!(
            table.vars(),
            [var(0, LocalName::Named(StringIdx(5)), 0, NO, 0, 1)],
            "the implicit this, replaced at address 0, leaves no empty range"
        );
        // The minimal file's code has no debug info.
        let plain = testfile::minimal();
        let dex = Dex::open(&plain).unwrap();
        let code = dex.code(method.code_off.unwrap()).unwrap();
        assert_eq!(dex.local_variables(&method, &code, &mut table), Ok(false));
        assert!(table.is_empty());
        assert!(dex.debug_info(Offset(plain.len() as u32)).is_err());
        assert!(dex.verify().is_ok());
        let stats = Dex::open(&file).unwrap().verify().unwrap();
        assert_eq!((stats.debug_info_items, stats.debug_events), (1, 2));
    }
}
