//! The code and debug info of one method: the code item's header, every
//! instruction with its index operand resolved to a name, the switch and
//! array payloads expanded, the tries and catch handlers, and the debug
//! info as a positions table and a locals table.
//!
//! An instruction line shows the position, the code units in file byte
//! order as `dexdump` shows them, the instruction as `dexrs-insn` prints it
//! and, after `//`, the symbol its index refers to:
//!
//! ```text
//!         0004: 1a01 0700                const-string v1, string@0007 // "hello"
//!         0006: 6e20 0300 1000           invoke-virtual {v0, v1}, method@0003 // LFoo;->bar(Ljava/lang/String;)V
//! ```
//!
//! A payload is expanded under its pseudo-instruction. Switch targets are
//! relative to the switch instruction, so they print as addresses computed
//! from the instruction that refers to the payload, found by a sweep over
//! the method before it is printed. Nothing here allocates per instruction:
//! the table of payload references is reused across methods.

use std::fmt;
use std::io;

use dexrs_format::{
    CallSiteIdx, CatchHandler, Code, CodeUnit, DebugEventKind, EncodedMethod, FieldIdx, LocalName,
    MethodHandleIdx, MethodIdx, ProtoIdx, StringIdx, TypeIdx,
};
use dexrs_insn::{Insn, Payload, RefKind, insns, real_insns};

use super::Dumper;
use super::classes::At;
use crate::commands::render::{Count, Names};

/// The most code units an instruction other than a payload occupies.
const MAX_UNITS: u32 = 5;
/// Indent of the lines of a code item.
const CODE: &str = "      ";
/// Indent of an instruction line, a try or a handler.
const ITEM: &str = "        ";
/// Indent of the lines a payload or a debug table expands to.
const DETAIL: &str = "          ";

/// The symbol an instruction's index operand refers to: a quoted string, a
/// type descriptor, `Lcls;->name:type`, `Lcls;->name(params)ret` (with the
/// prototype of `invoke-polymorphic` after it), `(params)ret`, a call site
/// or a method handle. Empty for an instruction without an index.
#[derive(Clone, Copy, Debug)]
struct Operand<'d, 'a> {
    names: Names<'d, 'a>,
    insn: Insn,
}

impl fmt::Display for Operand<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.names;
        let Some((kind, idx)) = self.insn.index() else {
            return Ok(());
        };
        match kind {
            RefKind::None => Ok(()),
            RefKind::String => write!(f, "{}", n.string(StringIdx(idx))),
            RefKind::Type => write!(f, "{}", n.type_(TypeIdx(idx))),
            RefKind::Field => write!(f, "{}", n.field(FieldIdx(idx))),
            RefKind::Method => {
                write!(f, "{}", n.method(MethodIdx(idx)))?;
                match self.insn.proto_index() {
                    Some(proto) => write!(f, ", {}", n.proto(ProtoIdx(proto))),
                    None => Ok(()),
                }
            }
            RefKind::Proto => write!(f, "{}", n.proto(ProtoIdx(idx))),
            RefKind::CallSite => write!(f, "{}", n.call_site(CallSiteIdx(idx))),
            RefKind::MethodHandle => write!(f, "{}", n.method_handle(MethodHandleIdx(idx))),
        }
    }
}

/// A relative branch offset as `+0003` or `-0002`, as `dexdump` prints it.
#[derive(Clone, Copy, Debug)]
struct Rel(i32);

impl fmt::Display for Rel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { '-' } else { '+' };
        write!(f, "{sign}{:04x}", self.0.unsigned_abs())
    }
}

/// A switch target: the address computed from the switch instruction at
/// `base` followed by the relative offset, or the offset alone when no
/// instruction refers to the payload.
#[derive(Clone, Copy, Debug)]
struct Target {
    base: Option<CodeUnit>,
    rel: i32,
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let rel = Rel(self.rel);
        match self.base.map(|base| base.offset_by(self.rel)) {
            Some(Some(abs)) => write!(f, "{abs} ({rel})"),
            Some(None) => write!(f, "<before the code> ({rel})"),
            None => write!(f, "{rel}"),
        }
    }
}

/// Which instructions refer to a payload: the first one and how many.
#[derive(Clone, Copy, Debug)]
struct Referrers {
    first: Option<CodeUnit>,
    count: usize,
}

impl fmt::Display for Referrers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.first, self.count) {
            (None, _) => f.write_str("referenced by no instruction"),
            (Some(at), 0 | 1) => write!(f, "referenced by {at}"),
            (Some(at), n) => write!(f, "referenced by {at} and {} more", n - 1),
        }
    }
}

/// The catches of a handler: `Ljava/io/IOException; -> 000a, <any> -> 000c`.
#[derive(Clone, Copy)]
struct Catches<'d, 'a> {
    names: Names<'d, 'a>,
    handler: CatchHandler<'a>,
}

impl fmt::Display for Catches<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for (ty, address) in self.handler.catches() {
            if !first {
                f.write_str(", ")?;
            }
            first = false;
            write!(f, "{} -> {address}", self.names.type_(ty))?;
        }
        if let Some(address) = self.handler.catch_all() {
            if !first {
                f.write_str(", ")?;
            }
            first = false;
            write!(f, "<any> -> {address}")?;
        }
        if first {
            f.write_str("no catches")?;
        }
        Ok(())
    }
}

impl Dumper<'_, '_, '_> {
    /// Reads the code item of a method and prints, as selected, its header,
    /// instruction listing, tries and handlers, and its debug info.
    pub(super) fn method_body(&mut self, method: &EncodedMethod) -> io::Result<()> {
        let Some(at) = method.code_off else {
            return Ok(());
        };
        let code = match self.dex.code(at) {
            Ok(code) => code,
            Err(e) => return self.report(CODE, "code item", &e),
        };
        self.counts.methods_with_code += 1;
        if self.sel.code {
            writeln!(
                self.out,
                "{CODE}code @{at}: registers {}, ins {}, outs {}, insns {} units, tries {}, \
                 debug_info {}",
                code.registers_size,
                code.ins_size,
                code.outs_size,
                code.insns_size(),
                code.tries_size(),
                At(code.debug_info_off)
            )?;
            if self.insns {
                self.listing(code.insns)?;
            }
            self.tries(&code)?;
        }
        if self.sel.debug {
            self.debug_info(method, &code)?;
        }
        Ok(())
    }

    /// Every instruction of `code`, the payload pseudo-instructions
    /// included and expanded.
    fn listing(&mut self, code: &[u8]) -> io::Result<()> {
        self.payload_refs.clear();
        for insn in real_insns(code).map_while(Result::ok) {
            if let Some(payload) = insn.payload_target() {
                self.payload_refs.push((payload, insn.at()));
            }
        }
        self.payload_refs.sort_unstable();
        for insn in insns(code) {
            match insn {
                Ok(insn) => self.insn(code, insn)?,
                // The sweep ends after its first error.
                Err(e) => self.report(ITEM, "instruction", &e)?,
            }
        }
        Ok(())
    }

    /// One instruction line, and the expansion of a payload.
    fn insn(&mut self, code: &[u8], insn: Insn) -> io::Result<()> {
        write!(self.out, "{ITEM}{}: ", insn.at())?;
        let shown = if insn.is_payload() {
            1
        } else {
            insn.units().min(MAX_UNITS)
        };
        for i in 0..MAX_UNITS {
            let unit = if i < shown {
                insn.at()
                    .checked_add(i)
                    .and_then(CodeUnit::byte_offset)
                    .and_then(|off| code.get(off..off.checked_add(2)?))
            } else {
                None
            };
            match unit {
                Some(&[lo, hi]) => write!(self.out, "{lo:02x}{hi:02x} ")?,
                _ => self.out.write_all(b"     ")?,
            }
        }
        write!(self.out, "{insn}")?;
        if insn.index().is_some() {
            let operand = Operand {
                names: self.names,
                insn,
            };
            write!(self.out, " // {operand}")?;
        }
        writeln!(self.out)?;
        if insn.is_payload() {
            self.payload(code, insn)
        } else {
            self.counts.insns += 1;
            Ok(())
        }
    }

    /// The contents of the payload at the pseudo-instruction `insn`: the
    /// keys and targets of a switch, the elements of an array.
    fn payload(&mut self, code: &[u8], insn: Insn) -> io::Result<()> {
        let payload = match Payload::of(code, &insn) {
            Some(Ok(payload)) => payload,
            Some(Err(e)) => return self.report(DETAIL, "payload", &e),
            None => return Ok(()),
        };
        let at = insn.at();
        let start = self.payload_refs.partition_point(|&(p, _)| p < at);
        let refs = self.payload_refs.get(start..).unwrap_or_default();
        let referrers = Referrers {
            first: refs
                .first()
                .filter(|&&(p, _)| p == at)
                .map(|&(_, from)| from),
            count: refs.iter().take_while(|&&(p, _)| p == at).count(),
        };
        let base = referrers.first;
        let out = &mut *self.out;
        match payload {
            Payload::PackedSwitch(p) => {
                writeln!(
                    out,
                    "{DETAIL}first_key {}, {}, {referrers}",
                    p.first_key(),
                    Count(p.len() as u64, "target")
                )?;
                for (key, rel) in p.entries() {
                    writeln!(out, "{DETAIL}{key}: {}", Target { base, rel })?;
                }
            }
            Payload::SparseSwitch(p) => {
                write!(out, "{DETAIL}{}, {referrers}", Count(p.len() as u64, "key"))?;
                if !p.keys_are_sorted() {
                    out.write_all(b", keys not sorted")?;
                }
                writeln!(out)?;
                for (key, rel) in p.entries() {
                    writeln!(out, "{DETAIL}{key}: {}", Target { base, rel })?;
                }
            }
            Payload::FillArrayData(p) => {
                writeln!(
                    out,
                    "{DETAIL}element_width {}, {}, {referrers}",
                    p.element_width(),
                    Count(u64::from(p.element_count()), "element")
                )?;
                // Eight elements per line, each as a little-endian hex value
                // of the element width, after the index of the first one.
                let mut any = false;
                for (i, element) in p.elements().enumerate() {
                    if i % 8 == 0 {
                        if any {
                            writeln!(out)?;
                        }
                        write!(out, "{DETAIL}{i}:")?;
                    }
                    any = true;
                    out.write_all(b" ")?;
                    for byte in element.iter().rev() {
                        write!(out, "{byte:02x}")?;
                    }
                }
                if any {
                    writeln!(out)?;
                }
            }
        }
        Ok(())
    }

    /// The tries with their handlers' catches, then every handler of the
    /// `encoded_catch_handler_list` by its offset in the list.
    fn tries(&mut self, code: &Code<'_>) -> io::Result<()> {
        if code.tries_size() == 0 {
            return writeln!(self.out, "{CODE}tries: none");
        }
        let names = self.names;
        let handlers = code.catch_handlers();
        writeln!(self.out, "{CODE}tries ({}):", code.tries_size())?;
        for t in code.tries() {
            write!(self.out, "{ITEM}{}..", t.start)?;
            match t.end() {
                Some(end) => write!(self.out, "{end}")?,
                None => self.out.write_all(b"<past the end>")?,
            }
            write!(self.out, " handler +{:#x}", t.handler_off)?;
            match handlers.handler(t.handler_off) {
                Ok(handler) => writeln!(self.out, ": {}", Catches { names, handler })?,
                Err(e) => {
                    writeln!(self.out)?;
                    self.report(DETAIL, "catch handler", &e)?;
                }
            }
        }
        writeln!(
            self.out,
            "{CODE}handlers ({}) @{}:",
            handlers.len(),
            handlers.offset()
        )?;
        for handler in &handlers {
            let handler = match handler {
                Ok(handler) => handler,
                Err(e) => {
                    self.report(ITEM, "catch handler", &e)?;
                    break;
                }
            };
            match handler.offset().0.checked_sub(handlers.offset().0) {
                Some(rel) => write!(self.out, "{ITEM}+{rel:#x}")?,
                None => write!(self.out, "{ITEM}@{}", handler.offset())?,
            }
            writeln!(self.out, ": {}", Catches { names, handler })?;
        }
        Ok(())
    }

    /// The debug info of a method: its parameter names, the positions table
    /// (lines, with the prologue, epilogue and source file changes), and
    /// the locals table as the runtime computes it.
    fn debug_info(&mut self, method: &EncodedMethod, code: &Code<'_>) -> io::Result<()> {
        let dex = self.dex;
        let names = self.names;
        let Some(at) = code.debug_info_off else {
            return writeln!(self.out, "{CODE}debug_info: none");
        };
        let info = match dex.debug_info(at) {
            Ok(info) => info,
            Err(e) => return self.report(CODE, "debug info", &e),
        };
        write!(
            self.out,
            "{CODE}debug_info @{at}: line_start {}, {}",
            info.line_start(),
            Count(u64::from(info.parameters_size()), "parameter name")
        )?;
        for (i, name) in info.parameter_names().enumerate() {
            self.out.write_all(if i == 0 { b": " } else { b", " })?;
            if name.is_none() {
                self.out.write_all(b"<unnamed>")?;
            } else {
                write!(self.out, "{}", names.name(name))?;
            }
        }
        writeln!(self.out)?;
        writeln!(self.out, "{ITEM}positions:")?;
        for event in info.events() {
            let event = match event {
                Ok(event) => event,
                Err(e) => {
                    self.report(DETAIL, "debug info event", &e)?;
                    // The locals come from the same events.
                    return Ok(());
                }
            };
            let address = event.address;
            match event.kind {
                DebugEventKind::Position => {
                    writeln!(self.out, "{DETAIL}{address} line {}", event.line)?;
                }
                DebugEventKind::PrologueEnd => {
                    writeln!(self.out, "{DETAIL}{address} prologue end")?;
                }
                DebugEventKind::EpilogueBegin => {
                    writeln!(self.out, "{DETAIL}{address} epilogue begin")?;
                }
                DebugEventKind::SetFile(file) => {
                    write!(self.out, "{DETAIL}{address} source file ")?;
                    if file.is_none() {
                        writeln!(self.out, "none")?;
                    } else {
                        writeln!(self.out, "{}", names.string(file))?;
                    }
                }
                DebugEventKind::StartLocal { .. }
                | DebugEventKind::EndLocal { .. }
                | DebugEventKind::RestartLocal { .. } => {}
            }
        }
        if let Err(e) = dex.local_variables(method, code, &mut self.locals) {
            return self.report(ITEM, "locals", &e);
        }
        writeln!(self.out, "{ITEM}locals ({}):", self.locals.len())?;
        for var in &self.locals {
            write!(self.out, "{DETAIL}v{} {}..{} ", var.reg, var.start, var.end)?;
            match var.name {
                LocalName::This => self.out.write_all(b"this")?,
                LocalName::Named(name) => write!(self.out, "{}", names.name(name))?,
                LocalName::Anonymous => self.out.write_all(b"<unnamed>")?,
            }
            if var.type_.is_some() {
                write!(self.out, " {}", names.type_(var.type_))?;
            }
            if var.signature.is_some() {
                write!(self.out, " signature {}", names.string(var.signature))?;
            }
            writeln!(self.out)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_offsets_and_targets() {
        assert_eq!(Rel(3).to_string(), "+0003");
        assert_eq!(Rel(-2).to_string(), "-0002");
        assert_eq!(Rel(0x12345).to_string(), "+12345");
        assert_eq!(Rel(i32::MIN).to_string(), "-80000000");
        let base = Some(CodeUnit(4));
        assert_eq!(Target { base, rel: 6 }.to_string(), "000a (+0006)");
        assert_eq!(Target { base, rel: -4 }.to_string(), "0000 (-0004)");
        assert_eq!(
            Target { base, rel: -5 }.to_string(),
            "<before the code> (-0005)"
        );
        assert_eq!(Target { base: None, rel: 6 }.to_string(), "+0006");
    }

    #[test]
    fn referrers_name_the_first_instruction() {
        let none = Referrers {
            first: None,
            count: 0,
        };
        assert_eq!(none.to_string(), "referenced by no instruction");
        let one = Referrers {
            first: Some(CodeUnit(2)),
            count: 1,
        };
        assert_eq!(one.to_string(), "referenced by 0002");
        let three = Referrers {
            first: Some(CodeUnit(2)),
            count: 3,
        };
        assert_eq!(three.to_string(), "referenced by 0002 and 2 more");
    }
}
