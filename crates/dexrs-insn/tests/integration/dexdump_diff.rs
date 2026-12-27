//! The decoder and the format reader against `dexdump -d -f`, the disassembler of the
//! Android build tools: for every fixture with a dexdump reference, every class, method
//! and instruction dexdump lists equals what dex-rs reads and decodes.
//!
//! Each logical DEX file is opened through `dexrs-container` (a version 041 container
//! is split with `dexrs_format::container_sections` and opened section by section with
//! `Dex::open_at`), its classes are walked through `class_defs` and `class_data`, and
//! every code item is swept with `dexrs_insn::insns`. Per instruction the code-unit
//! offset, the mnemonic, the width and the operand text must equal dexdump's; the
//! operand text is the decoder's `Display` with the symbol dexdump resolves (strings,
//! types, fields, methods and prototypes) rendered through `dexrs-format` the way
//! dexdump renders it, and the whole line, file offset and hex column included, must
//! match. Per method the four code sizes, the code header, and the `catches`,
//! `positions` and `locals` blocks (the last two from the format crate's debug info
//! decoder) must match line for line. Every difference is reported with the fixture,
//! the class, the method, the offset, and both sides.

// Tests assert on inputs they read themselves; unwrap, indexing and panic are the intended
// failure mode here, and the counts are printed on purpose.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout
)]

use super::common;

use std::fmt::Write as _;

use common::dexdump::{self, Method, Section};
use common::{open_artifact, show};
use dexrs_container::DexEntry;
use dexrs_format::{
    ClassDefItem, Code, Dex, EncodedMethod, FieldIdx, LocalName, LocalVar, LocalVarTable,
    MethodIdx, Offset, ProtoIdx, StringIdx, TypeIdx, container_sections,
};
use dexrs_insn::{Format, Insn, Opcode, RefKind, insns};
use dexrs_testkit::{Fixture, read_ref, require_fixtures};

/// How many differing instructions are reported per method before the rest are only
/// counted.
const PER_METHOD: usize = 5;

/// How many mismatches a failure message lists.
const REPORT_LIMIT: usize = 300;

/// What was compared, and how much of it matched.
#[derive(Debug, Default)]
struct Tally {
    files: usize,
    sections: usize,
    classes: usize,
    methods: usize,
    code: usize,
    sizes_ok: usize,
    headers_ok: usize,
    insns: u64,
    offsets_ok: u64,
    mnemonics_ok: u64,
    widths_ok: u64,
    operands_ok: u64,
    lines_ok: u64,
    symbols: u64,
    payloads: u64,
    catches_ok: usize,
    tries: usize,
    positions_ok: usize,
    position_lines: usize,
    locals_ok: usize,
    local_lines: usize,
    locals_refused: usize,
}

#[derive(Debug, Default)]
struct Run {
    tally: Tally,
    mismatches: Vec<String>,
}

impl Run {
    fn mismatch(&mut self, message: String) {
        self.mismatches.push(message);
    }
}

#[test]
fn decoder_and_format_match_dexdump() {
    let fixtures = require_fixtures();
    let mut run = Run::default();
    for fixture in &fixtures {
        let artifact = open_artifact(&fixture.path);
        let entries = artifact
            .dex_entries()
            .unwrap_or_else(|e| panic!("{}: {e}", fixture.name));
        // The sections of one container share an entry name and one reference.
        let mut rest = &entries[..];
        while let Some(first) = rest.first() {
            let count = rest.iter().take_while(|e| e.name() == first.name()).count();
            let (group, tail) = rest.split_at(count);
            rest = tail;
            compare_file(fixture, group, &mut run);
        }
    }
    let t = &run.tally;
    let rate = |ok: u64| percent(ok, t.insns);
    println!(
        "dexdump oracle: {} fixtures, {} references, {} logical files, {} classes, {} \
         methods ({} with code: sizes {} equal, code headers {} equal)",
        fixtures.len(),
        t.files,
        t.sections,
        t.classes,
        t.methods,
        t.code,
        t.sizes_ok,
        t.headers_ok
    );
    println!(
        "  {} instructions ({} payloads, {} with a resolved symbol): offsets {}, \
         mnemonics {}, widths {}, operands {}/{} = {}, whole lines {}",
        t.insns,
        t.payloads,
        t.symbols,
        rate(t.offsets_ok),
        rate(t.mnemonics_ok),
        rate(t.widths_ok),
        t.operands_ok,
        t.insns,
        rate(t.operands_ok),
        rate(t.lines_ok)
    );
    println!(
        "  catches {}/{} equal ({} try ranges), positions {}/{} equal ({} lines), locals \
         {}/{} equal ({} lines; {} tables dex-rs, like ART, refuses to decode); {} mismatches",
        t.catches_ok,
        t.code,
        t.tries,
        t.positions_ok,
        t.code,
        t.position_lines,
        t.locals_ok,
        t.code,
        t.local_lines,
        t.locals_refused,
        run.mismatches.len()
    );
    let mut report: Vec<&str> = run
        .mismatches
        .iter()
        .take(REPORT_LIMIT)
        .map(String::as_str)
        .collect();
    let more = format!(
        "... and {} more",
        run.mismatches.len().saturating_sub(REPORT_LIMIT)
    );
    if run.mismatches.len() > REPORT_LIMIT {
        report.push(&more);
    }
    assert!(
        run.mismatches.is_empty(),
        "{} mismatches against dexdump (operand match rate {}):\n{}",
        run.mismatches.len(),
        rate(t.operands_ok),
        report.join("\n")
    );
    assert_eq!(t.operands_ok, t.insns, "operand match rate below 100%");
    assert!(
        t.sections >= 77 && t.insns > 300_000 && t.payloads > 100 && t.symbols > 19_000,
        "the corpus is smaller than expected: {t:?}"
    );
}

/// `ok` of `total` as a percentage with four decimals, computed exactly.
fn percent(ok: u64, total: u64) -> String {
    let Some(basis) = (ok * 1_000_000).checked_div(total) else {
        return "-".to_owned();
    };
    format!("{}.{:04}%", basis / 10_000, basis % 10_000)
}

/// Compares the logical DEX files of one archive entry or file (several for a
/// container) with its dexdump reference.
fn compare_file(fixture: &Fixture, group: &[DexEntry<'_>], run: &mut Run) {
    let name = fixture.entry_ref_name(group[0].name());
    let Some(path) = fixture.dexdump_ref_of(group[0].name()) else {
        run.mismatch(format!("{name}: no dexdump reference under fixtures/ref"));
        return;
    };
    let text = read_ref(&path);
    run.tally.files += 1;
    compare_listing(&name, &path.display().to_string(), &text, group, run);
}

/// Compares the listing `text` (read from `source`) with the logical DEX files `group`.
fn compare_listing(name: &str, source: &str, text: &[u8], group: &[DexEntry<'_>], run: &mut Run) {
    let listing = dexdump::parse(text);
    for error in &listing.errors {
        run.mismatch(format!("{name}: {source}: {error}"));
    }
    if listing.sections.len() != group.len() {
        run.mismatch(format!(
            "{name}: dexdump lists {} logical DEX files, dex-rs opens {}",
            listing.sections.len(),
            group.len()
        ));
    }
    let sections = container_sections(group[0].bytes())
        .unwrap_or_else(|e| panic!("{name}: container_sections: {e}"));
    for (i, (entry, section)) in group.iter().zip(&listing.sections).enumerate() {
        let label = if group.len() > 1 {
            format!("{name}[{i}]")
        } else {
            name.to_owned()
        };
        if sections.get(i).map(|r| r.start) != Some(entry.header_offset()) {
            run.mismatch(format!(
                "{label}: section {i} starts at {:#x}, container_sections says {:?}",
                entry.header_offset(),
                sections.get(i)
            ));
        }
        match entry.open() {
            Ok(dex) => {
                run.tally.sections += 1;
                Walk {
                    dex: &dex,
                    table: LocalVarTable::new(),
                    run: &mut *run,
                }
                .section(&label, section);
            }
            Err(e) => run.mismatch(format!("{label}: dex-rs cannot open it: {e}")),
        }
    }
}

/// The comparison of one logical DEX file.
struct Walk<'r, 'a> {
    dex: &'r Dex<'a>,
    table: LocalVarTable,
    run: &'r mut Run,
}

/// The parts of a method's identity dexdump prints.
struct Identity<'a> {
    class: &'a [u8],
    name: &'a [u8],
    signature: Vec<u8>,
}

fn identity<'a>(dex: &Dex<'a>, idx: MethodIdx) -> dexrs_format::Result<Identity<'a>> {
    let id = dex.method(idx)?;
    Ok(Identity {
        class: dex.type_desc(id.class)?.as_bytes(),
        name: dex.string(id.name)?.as_bytes(),
        signature: signature(dex, id.proto)?,
    })
}

/// `(parameters)return`, as ART's `Signature::ToString` writes a prototype.
fn signature(dex: &Dex<'_>, proto: ProtoIdx) -> dexrs_format::Result<Vec<u8>> {
    let proto = dex.proto(proto)?;
    let mut out = vec![b'('];
    for param in &proto.params {
        out.extend_from_slice(dex.type_desc(param)?.as_bytes());
    }
    out.push(b')');
    out.extend_from_slice(dex.type_desc(proto.return_type)?.as_bytes());
    Ok(out)
}

/// The direct and the virtual methods of a class, in class data order.
type MethodLists = (Vec<EncodedMethod>, Vec<EncodedMethod>);

fn class_methods(dex: &Dex<'_>, def: &ClassDefItem) -> dexrs_format::Result<MethodLists> {
    let Some(data) = dex.class_data(def)? else {
        return Ok((Vec::new(), Vec::new()));
    };
    Ok((
        data.direct_methods().collect::<Result<_, _>>()?,
        data.virtual_methods().collect::<Result<_, _>>()?,
    ))
}

impl Walk<'_, '_> {
    fn mismatch(&mut self, message: String) {
        self.run.mismatch(message);
    }

    /// Compares the classes of one logical DEX file.
    fn section(&mut self, label: &str, section: &Section<'_>) {
        let dex = self.dex;
        let defs = dex.class_defs();
        if section.classes.len() != defs.len() as usize {
            self.mismatch(format!(
                "{label}: dexdump lists {} classes (from line {}), class_defs holds {}",
                section.classes.len(),
                section.line,
                defs.len()
            ));
        }
        for (class, (idx, def)) in section.classes.iter().zip(defs.entries()) {
            self.run.tally.classes += 1;
            let desc = match dex.type_desc(def.class) {
                Ok(desc) => desc.as_bytes(),
                Err(e) => {
                    self.mismatch(format!("{label} class_def {}: {e}", idx.0));
                    continue;
                }
            };
            let place = format!("{label} {}", show(desc));
            if class.index != Some(idx.0) || class.descriptor != Some(desc) {
                self.mismatch(format!(
                    "{place}: dexdump's class #{:?} at line {} is `{}`, class_def {} is `{}`",
                    class.index,
                    class.line,
                    show(class.descriptor.unwrap_or_default()),
                    idx.0,
                    show(desc)
                ));
                continue;
            }
            if class.access != Some(def.access.0) {
                self.mismatch(format!(
                    "{place}: access flags: expected {:x?}, actual {:#06x}",
                    class.access, def.access.0
                ));
            }
            let (direct, virtual_) = match class_methods(dex, &def) {
                Ok(lists) => lists,
                Err(e) => {
                    self.mismatch(format!("{place}: dex-rs cannot read the class data: {e}"));
                    continue;
                }
            };
            for (kind, theirs, ours) in [
                ("direct", &class.direct, &direct),
                ("virtual", &class.virtual_, &virtual_),
            ] {
                if theirs.len() != ours.len() {
                    self.mismatch(format!(
                        "{place}: dexdump lists {} {kind} methods, the class data holds {}",
                        theirs.len(),
                        ours.len()
                    ));
                    continue;
                }
                for (i, (t, m)) in theirs.iter().zip(ours).enumerate() {
                    self.method(&place, kind, i, t, m);
                }
            }
        }
    }

    /// Compares one method: its identity, then its code.
    fn method(&mut self, place: &str, kind: &str, i: usize, t: &Method<'_>, m: &EncodedMethod) {
        self.run.tally.methods += 1;
        let dex = self.dex;
        let id = match identity(dex, m.method_idx) {
            Ok(id) => id,
            Err(e) => {
                self.mismatch(format!(
                    "{place} {kind} #{i}: method {}: {e}",
                    m.method_idx.0
                ));
                return;
            }
        };
        let here = format!("{place} {}{}", show(id.name), show(&id.signature));
        if t.index != u32::try_from(i).ok()
            || t.class != id.class
            || t.name != Some(id.name)
            || t.type_ != Some(id.signature.as_slice())
        {
            self.mismatch(format!(
                "{here}: dexdump's {kind} method #{:?} at line {} is `{}` `{}` in `{}`",
                t.index,
                t.line,
                show(t.name.unwrap_or_default()),
                show(t.type_.unwrap_or_default()),
                show(t.class)
            ));
            return;
        }
        if t.access != Some(m.access.0) {
            self.mismatch(format!(
                "{here}: access flags: expected {:x?}, actual {:#06x}",
                t.access, m.access.0
            ));
        }
        if !t.code_line {
            self.mismatch(format!(
                "{here}: dexdump prints no code line (line {})",
                t.line
            ));
        }
        match (&t.code, m.code_off) {
            (None, None) => {}
            (Some(_), None) => self.mismatch(format!(
                "{here}: dexdump shows code (line {}), the method has none",
                t.line
            )),
            (None, Some(off)) => self.mismatch(format!(
                "{here}: dexdump shows no code (line {}), the method has code at {off}",
                t.line
            )),
            (Some(theirs), Some(off)) => {
                self.run.tally.code += 1;
                match dex.code(off) {
                    Ok(code) => self.code(&here, &id, theirs, m, &code),
                    Err(e) => {
                        self.mismatch(format!("{here}: dex-rs cannot read the code at {off}: {e}"));
                    }
                }
            }
        }
    }

    /// Compares the code of a method: sizes, header, instructions and the three blocks.
    fn code(
        &mut self,
        here: &str,
        id: &Identity<'_>,
        theirs: &dexdump::Code<'_>,
        method: &EncodedMethod,
        code: &Code<'_>,
    ) {
        let mut sizes_ok = true;
        for (what, expected, actual) in [
            (
                "registers",
                theirs.registers,
                u32::from(code.registers_size),
            ),
            ("ins", theirs.ins, u32::from(code.ins_size)),
            ("outs", theirs.outs, u32::from(code.outs_size)),
            ("insns size", theirs.insns_size, code.insns_size()),
        ] {
            if expected != Some(actual) {
                sizes_ok = false;
                self.mismatch(format!(
                    "{here}: {what}: expected {expected:?}, actual {actual}"
                ));
            }
        }
        self.run.tally.sizes_ok += usize::from(sizes_ok);

        let header = header_line(code.offset(), id);
        if theirs.header == Some(header.as_slice()) {
            self.run.tally.headers_ok += 1;
        } else {
            self.mismatch(format!(
                "{here}: code header: expected `{}`, actual `{}`",
                show(theirs.header.unwrap_or_default()),
                show(&header)
            ));
        }

        self.insns(here, theirs, code);

        let dex = self.dex;
        self.run.tally.tries += usize::from(code.tries_size());
        if self.block(here, "catches", &theirs.catches, &catches(dex, code)) {
            self.run.tally.catches_ok += 1;
        }
        self.run.tally.position_lines += theirs.positions.len().saturating_sub(1);
        if self.block(here, "positions", &theirs.positions, &positions(dex, code)) {
            self.run.tally.positions_ok += 1;
        }
        self.run.tally.local_lines += theirs.locals.len().saturating_sub(1);
        let (ours, refused) = locals(dex, method, code, &mut self.table);
        self.run.tally.locals_refused += usize::from(refused);
        if self.block(here, "locals", &theirs.locals, &ours) {
            self.run.tally.locals_ok += 1;
        }
    }

    /// Compares the instructions of a code item with dexdump's instruction lines.
    fn insns(&mut self, here: &str, theirs: &dexdump::Code<'_>, code: &Code<'_>) {
        let dex = self.dex;
        let listed = &theirs.insns;
        self.run.tally.insns += listed.len() as u64;
        let end = code.insns_size();
        let mut sweep = insns(code.insns);
        let mut differing = 0usize;
        for (k, t) in listed.iter().enumerate() {
            let at = sweep.position();
            let insn = match sweep.next() {
                Some(Ok(insn)) => insn,
                Some(Err(e)) => {
                    self.mismatch(format!(
                        "{here} @{at}: dex-rs cannot decode: {e}; expected `{}` (line {}), {} \
                         more instructions listed",
                        show(t.line),
                        t.number,
                        listed.len() - k - 1
                    ));
                    return;
                }
                None => {
                    self.mismatch(format!(
                        "{here} @{:04x}: dex-rs's sweep ends at {at}, expected `{}` (line {}) \
                         and {} more",
                        t.at,
                        show(t.line),
                        t.number,
                        listed.len() - k - 1
                    ));
                    return;
                }
            };
            let tally = &mut self.run.tally;
            if insn.is_payload() {
                tally.payloads += 1;
            }
            let text = insn_text(dex, &insn);
            if text.len() > insn.to_string().len() {
                tally.symbols += 1;
            }
            let line = insn_line(code.offset(), code.insns, &insn, &text);
            let next = listed.get(k + 1).map_or(end, |n| n.at);
            let checks = [
                ("offset", t.at == insn.at().0),
                (
                    "mnemonic",
                    t.text.split(|&b| b == b' ').next() == Some(mnemonic(&insn).as_bytes()),
                ),
                ("width", next.checked_sub(t.at) == Some(insn.units())),
                ("operands", t.text == text.as_slice()),
                ("line", t.line == line.as_slice()),
            ];
            for (counter, (_, ok)) in [
                &mut tally.offsets_ok,
                &mut tally.mnemonics_ok,
                &mut tally.widths_ok,
                &mut tally.operands_ok,
                &mut tally.lines_ok,
            ]
            .into_iter()
            .zip(&checks)
            {
                *counter += u64::from(*ok);
            }
            if checks.iter().all(|(_, ok)| *ok) {
                continue;
            }
            differing += 1;
            if differing <= PER_METHOD {
                let failed: Vec<&str> = checks
                    .iter()
                    .filter(|(_, ok)| !ok)
                    .map(|(what, _)| *what)
                    .collect();
                self.mismatch(format!(
                    "{here} @{:04x}: {} differ (line {}): expected `{}`, actual `{}`",
                    t.at,
                    failed.join(", "),
                    t.number,
                    show(t.line),
                    show(&line)
                ));
            }
            if t.at != insn.at().0 {
                self.mismatch(format!(
                    "{here} @{:04x}: the instruction sequences diverge; {} more instructions \
                     listed",
                    t.at,
                    listed.len() - k - 1
                ));
                return;
            }
        }
        if differing > PER_METHOD {
            self.mismatch(format!(
                "{here}: and {} more differing instructions",
                differing - PER_METHOD
            ));
        }
        let at = sweep.position();
        if let Some(extra) = sweep.next() {
            self.mismatch(format!(
                "{here} @{at}: dex-rs decodes more than dexdump lists: {}",
                extra.map_or_else(|e| e.to_string(), |i| i.to_string())
            ));
        }
    }

    /// Compares a block of lines (`catches`, `positions`, `locals`) and reports the first
    /// difference.
    fn block(&mut self, here: &str, what: &str, theirs: &[&[u8]], ours: &[Vec<u8>]) -> bool {
        if theirs.len() == ours.len() && theirs.iter().zip(ours).all(|(t, o)| *t == o.as_slice()) {
            return true;
        }
        let i = theirs
            .iter()
            .zip(ours)
            .position(|(t, o)| *t != o.as_slice())
            .unwrap_or(theirs.len().min(ours.len()));
        self.mismatch(format!(
            "{here}: {what} differ at line {} of the block ({} lines in dexdump, {} from \
             dex-rs): expected `{}`, actual `{}`",
            i + 1,
            theirs.len(),
            ours.len(),
            theirs
                .get(i)
                .map_or_else(|| "<none>".to_owned(), |l| show(l)),
            ours.get(i).map_or_else(|| "<none>".to_owned(), |l| show(l))
        ));
        false
    }
}

/// The mnemonic dexdump prints for an instruction.
fn mnemonic(insn: &Insn) -> &'static str {
    match insn.opcode() {
        Opcode::PackedSwitchPayload => "packed-switch-data",
        Opcode::SparseSwitchPayload => "sparse-switch-data",
        Opcode::FillArrayDataPayload => "array-data",
        _ => insn.name(),
    }
}

/// dexdump's instruction text: the decoder's `Display`, which ends in the index operand
/// (`string@0004`, or `method@0001, proto@0002`), with the symbol dexdump resolves for
/// it put in front as `<symbol> // `. `call_site@` and `method_handle@` operands have no
/// symbol.
fn insn_text(dex: &Dex<'_>, insn: &Insn) -> Vec<u8> {
    let display = insn.to_string();
    let Some((kind, idx)) = insn.index() else {
        return display.into_bytes();
    };
    if matches!(kind, RefKind::CallSite | RefKind::MethodHandle) {
        return display.into_bytes();
    }
    let width = if insn.format() == Format::F31c { 8 } else { 4 };
    let mut operand = format!("{kind}@{idx:0width$x}");
    if let Some(proto) = insn.proto_index() {
        write!(operand, ", proto@{proto:0width$x}").unwrap();
    }
    let Some(prefix) = display.strip_suffix(&operand) else {
        return format!("{display} <the index operand `{operand}` does not end the text>")
            .into_bytes();
    };
    let mut out = prefix.as_bytes().to_vec();
    symbol(&mut out, dex, kind, idx, insn.proto_index());
    out.extend_from_slice(b" // ");
    out.extend_from_slice(operand.as_bytes());
    out
}

/// Appends the symbol dexdump's `indexString` resolves for an index operand, with its
/// placeholders for an index outside its table.
fn symbol(out: &mut Vec<u8>, dex: &Dex<'_>, kind: RefKind, idx: u32, proto: Option<u32>) {
    if let Err(e) = try_symbol(out, dex, kind, idx, proto) {
        out.extend_from_slice(format!("<dex-rs error: {e}>").as_bytes());
    }
}

fn try_symbol(
    out: &mut Vec<u8>,
    dex: &Dex<'_>,
    kind: RefKind,
    idx: u32,
    proto: Option<u32>,
) -> dexrs_format::Result<()> {
    match kind {
        RefKind::String if idx < dex.string_ids().len() => {
            let s = dex.string(StringIdx(idx))?;
            out.push(b'"');
            escape_string(out, s.as_bytes());
            out.push(b'"');
        }
        RefKind::String => out.extend_from_slice(b"<string?>"),
        RefKind::Type if idx < dex.type_ids().len() => {
            out.extend_from_slice(dex.type_desc(TypeIdx(idx))?.as_bytes());
        }
        RefKind::Type => out.extend_from_slice(b"<type?>"),
        RefKind::Field if idx < dex.field_ids().len() => {
            let f = dex.field(FieldIdx(idx))?;
            out.extend_from_slice(dex.type_desc(f.class)?.as_bytes());
            out.push(b'.');
            out.extend_from_slice(dex.string(f.name)?.as_bytes());
            out.push(b':');
            out.extend_from_slice(dex.type_desc(f.type_)?.as_bytes());
        }
        RefKind::Field => out.extend_from_slice(b"<field?>"),
        RefKind::Method => {
            if idx < dex.method_ids().len() {
                let id = identity(dex, MethodIdx(idx))?;
                out.extend_from_slice(id.class);
                out.push(b'.');
                out.extend_from_slice(id.name);
                out.push(b':');
                out.extend_from_slice(&id.signature);
            } else {
                out.extend_from_slice(b"<method?>");
            }
            // invoke-polymorphic: `<method>, <proto>`.
            match proto {
                Some(p) if p < dex.proto_ids().len() => {
                    out.extend_from_slice(b", ");
                    out.extend_from_slice(&signature(dex, ProtoIdx(p))?);
                }
                Some(_) => out.extend_from_slice(b", <proto?>"),
                None => {}
            }
        }
        RefKind::Proto if idx < dex.proto_ids().len() => {
            out.extend_from_slice(&signature(dex, ProtoIdx(idx))?);
        }
        RefKind::Proto => out.extend_from_slice(b"<?>"),
        RefKind::None | RefKind::CallSite | RefKind::MethodHandle => {}
    }
    Ok(())
}

/// Appends the bytes of a string constant escaped as dexdump escapes them: `\\` and `"`
/// with a backslash, `\b \t \n \f \r` by name, the other bytes below `0x20` and `0x7f` as
/// three octal digits, and every other byte, MUTF-8 sequences included, as it is.
fn escape_string(out: &mut Vec<u8>, raw: &[u8]) {
    for &b in raw {
        match b {
            b'\\' => out.extend_from_slice(b"\\\\"),
            b'"' => out.extend_from_slice(b"\\\""),
            0x08 => out.extend_from_slice(b"\\b"),
            b'\t' => out.extend_from_slice(b"\\t"),
            b'\n' => out.extend_from_slice(b"\\n"),
            0x0c => out.extend_from_slice(b"\\f"),
            b'\r' => out.extend_from_slice(b"\\r"),
            0x00..=0x1f | 0x7f => out.extend_from_slice(format!("\\{b:03o}").as_bytes()),
            _ => out.push(b),
        }
    }
}

/// dexdump's whole instruction line: the file offset, up to seven code units as their
/// bytes in file order (` ... ` in the eighth column when there are more), then
/// `|offset: text`.
fn insn_line(off: Offset, bytes: &[u8], insn: &Insn, text: &[u8]) -> Vec<u8> {
    let at = insn.at().0;
    let file_offset = u64::from(off.0) + 16 + 2 * u64::from(at);
    let mut out = format!("{file_offset:06x}:").into_bytes();
    for i in 0..8 {
        if i >= insn.units() {
            out.extend_from_slice(b"     ");
        } else if i == 7 {
            out.extend_from_slice(b" ... ");
        } else {
            let pos = 2 * (at + i) as usize;
            out.extend_from_slice(format!(" {:02x}{:02x}", bytes[pos], bytes[pos + 1]).as_bytes());
        }
    }
    out.extend_from_slice(format!("|{at:04x}: ").as_bytes());
    out.extend_from_slice(text);
    out
}

/// dexdump's code header: `offset: (40 spaces) |[offset] dotted.Class.name:signature`.
fn header_line(off: Offset, id: &Identity<'_>) -> Vec<u8> {
    let mut out = format!("{:06x}:{:40}|[{:06x}] ", off.0, "", off.0).into_bytes();
    out.extend_from_slice(&descriptor_to_dot(id.class));
    out.push(b'.');
    out.extend_from_slice(id.name);
    out.push(b':');
    out.extend_from_slice(&id.signature);
    out
}

/// dexdump's `descriptorToDot`: `Ljava/lang/String;` becomes `java.lang.String`, `[I`
/// becomes `int[]`.
fn descriptor_to_dot(desc: &[u8]) -> Vec<u8> {
    let mut dims = 0;
    while desc.len() - dims > 1 && desc[dims] == b'[' {
        dims += 1;
    }
    let rest = &desc[dims..];
    let body: &[u8] = if rest.len() == 1 {
        match rest[0] {
            b'B' => b"byte",
            b'C' => b"char",
            b'D' => b"double",
            b'F' => b"float",
            b'I' => b"int",
            b'J' => b"long",
            b'S' => b"short",
            b'V' => b"void",
            b'Z' => b"boolean",
            _ => b"UNKNOWN",
        }
    } else if rest.len() >= 2 && rest[0] == b'L' && rest[rest.len() - 1] == b';' {
        &rest[1..rest.len() - 1]
    } else {
        rest
    };
    let mut out: Vec<u8> = body
        .iter()
        .map(|&b| if b == b'/' { b'.' } else { b })
        .collect();
    for _ in 0..dims {
        out.extend_from_slice(b"[]");
    }
    out
}

/// The `catches` block: the try ranges and, per range, its typed handlers then its
/// catch-all, as ART's `CatchHandlerIterator` visits them.
fn catches(dex: &Dex<'_>, code: &Code<'_>) -> Vec<Vec<u8>> {
    if code.tries_size() == 0 {
        return vec![b"      catches       : (none)".to_vec()];
    }
    let mut out = vec![format!("      catches       : {}", code.tries_size()).into_bytes()];
    let handlers = code.catch_handlers();
    for t in code.tries() {
        let end = t.start.0.wrapping_add(u32::from(t.insn_count));
        out.push(format!("        0x{:04x} - 0x{end:04x}", t.start.0).into_bytes());
        match handlers.handler(t.handler_off) {
            Ok(handler) => {
                for (type_, address) in handler.catches() {
                    let mut line = b"          ".to_vec();
                    match dex.type_desc(type_) {
                        Ok(desc) => line.extend_from_slice(desc.as_bytes()),
                        Err(e) => line.extend_from_slice(format!("<dex-rs error: {e}>").as_bytes()),
                    }
                    line.extend_from_slice(format!(" -> 0x{:04x}", address.0).as_bytes());
                    out.push(line);
                }
                if let Some(address) = handler.catch_all() {
                    out.push(format!("          <any> -> 0x{:04x}", address.0).into_bytes());
                }
            }
            Err(e) => out.push(format!("          <dex-rs error: {e}>").into_bytes()),
        }
    }
    out
}

/// The `positions` block: one line per position entry of the line table.
fn positions(dex: &Dex<'_>, code: &Code<'_>) -> Vec<Vec<u8>> {
    let mut out = vec![b"      positions     :".to_vec()];
    let Some(at) = code.debug_info_off else {
        return out;
    };
    match dex.debug_info(at) {
        Ok(info) => {
            // dexdump stops emitting positions once the address passes the last
            // instruction's start offset, which R8's shared pc2pc debug_info items rely
            // on when shorter methods share a longer table.
            let last_start = dexrs_insn::insns(code.insns)
                .take_while(Result::is_ok)
                .filter_map(Result::ok)
                .last()
                .map_or_else(|| code.insns_size(), |i| i.at().0);
            for p in info.positions() {
                match p {
                    // ART keeps the line in a u32 and dexdump prints it with %d.
                    Ok(p) => {
                        if p.address.0 > last_start {
                            break;
                        }
                        out.push(
                            format!("        0x{:04x} line={}", p.address.0, p.line as i32)
                                .into_bytes(),
                        );
                    }
                    Err(e) => out.push(format!("        <dex-rs error: {e}>").into_bytes()),
                }
            }
        }
        Err(e) => out.push(format!("        <dex-rs error: {e}>").into_bytes()),
    }
    out
}

/// The `locals` block: one line per range of the local-variable table, in the order
/// the ranges close, and whether dex-rs refused to decode the table. A table that ART
/// refuses to decode (a parameter count that differs from the prototype's, a register
/// outside the frame) prints no lines.
fn locals(
    dex: &Dex<'_>,
    method: &EncodedMethod,
    code: &Code<'_>,
    table: &mut LocalVarTable,
) -> (Vec<Vec<u8>>, bool) {
    let mut out = vec![b"      locals        :".to_vec()];
    match dex.local_variables(method, code, table) {
        Ok(true) => {}
        Ok(false) => return (out, false),
        Err(_) => return (out, true),
    }
    for var in table.iter() {
        let mut line = format!(
            "        0x{:04x} - 0x{:04x} reg={} ",
            var.start.0, var.end.0, var.reg
        )
        .into_bytes();
        if let Err(e) = local_line(&mut line, dex, var) {
            line.extend_from_slice(format!("<dex-rs error: {e}>").as_bytes());
        }
        out.push(line);
    }
    (out, false)
}

/// Appends `name type[ signature]` of a local, with `(null)` for a missing name or type
/// as glibc's printf writes a null string.
fn local_line(line: &mut Vec<u8>, dex: &Dex<'_>, var: &LocalVar) -> dexrs_format::Result<()> {
    match var.name {
        LocalName::This => line.extend_from_slice(b"this"),
        LocalName::Named(s) => line.extend_from_slice(dex.string(s)?.as_bytes()),
        LocalName::Anonymous => line.extend_from_slice(b"(null)"),
    }
    line.push(b' ');
    if var.type_.is_none() {
        line.extend_from_slice(b"(null)");
    } else {
        line.extend_from_slice(dex.type_desc(var.type_)?.as_bytes());
    }
    if var.signature.is_some() {
        line.push(b' ');
        line.extend_from_slice(dex.string(var.signature)?.as_bytes());
    }
    Ok(())
}

#[test]
fn string_escapes_follow_dexdump() {
    // What dexdump 37.0.0 printed for these bytes, from a scratch DEX assembled with smali.
    let mut out = Vec::new();
    escape_string(
        &mut out,
        b"\x01\x07\x08\t\n\x0b\x0c\r\x0e\x1f \"\\'\x7f\xc2\x80\xc0\x80%",
    );
    assert_eq!(
        out,
        b"\\001\\007\\b\\t\\n\\013\\f\\r\\016\\037 \\\"\\\\'\\177\xc2\x80\xc0\x80%"
    );
}

#[test]
fn dotted_descriptors_follow_dexdump() {
    assert_eq!(
        descriptor_to_dot(b"Ljava/lang/String;"),
        b"java.lang.String"
    );
    assert_eq!(descriptor_to_dot(b"Lfx/A$B;"), b"fx.A$B");
    assert_eq!(descriptor_to_dot(b"[I"), b"int[]");
    assert_eq!(
        descriptor_to_dot(b"[[Ljava/lang/Object;"),
        b"java.lang.Object[][]"
    );
    assert_eq!(descriptor_to_dot(b"V"), b"void");
    // dexdump keeps one character, so a lone `[` is an unknown primitive.
    assert_eq!(descriptor_to_dot(b"["), b"UNKNOWN");
}

#[test]
fn parser_reads_a_method_block() {
    let text = [
        "Processing 'x.dex'...",
        "Opened 'x.dex', DEX version '035'",
        "DEX file header:",
        "magic               : 'dex\\n035\\0'",
        "",
        "Class #0            -",
        "  Class descriptor  : 'LA;'",
        "  Access flags      : 0x0001 (PUBLIC)",
        "  Superclass        : 'Ljava/lang/Object;'",
        "  Interfaces        -",
        "    #0              : 'LI;'",
        "  Static fields     -",
        "    #0              : (in LA;)",
        "      name          : 'f'",
        "      type          : 'I'",
        "      access        : 0x0008 (STATIC)",
        "  Instance fields   -",
        "  Direct methods    -",
        "    #0              : (in LA;)",
        "      name          : 'm'",
        "      type          : '()V'",
        "      access        : 0x0009 (PUBLIC STATIC)",
        "      code          -",
        "      registers     : 1",
        "      ins           : 0",
        "      outs          : 0",
        "      insns size    : 2 16-bit code units",
        "000100:                                        |[000100] A.m:()V",
        "000110: 1200                                   |0000: const/4 v0, #int 0 // #0",
        "000112: 0e00                                   |0001: return-void",
        "      catches       : 1",
        "        0x0000 - 0x0001",
        "          <any> -> 0x0001",
        "      positions     :",
        "        0x0000 line=3",
        "      locals        :",
        "",
        "  Virtual methods   -",
        "    #0              : (in LA;)",
        "      name          : 'n|x'",
        "      type          : '()V'",
        "      access        : 0x0401 (PUBLIC ABSTRACT)",
        "      code          : (none)",
        "",
        "  source_file_idx   : 1 (A.java)",
        "",
        "Method handle #0:",
        "  type        : invoke-static",
        "",
    ]
    .join("\n");
    let listing = dexdump::parse(text.as_bytes());
    assert!(listing.errors.is_empty(), "{:#?}", listing.errors);
    assert_eq!(listing.sections.len(), 1);
    let class = &listing.sections[0].classes[0];
    assert_eq!(
        (class.index, class.descriptor, class.access),
        (Some(0), Some(&b"LA;"[..]), Some(1))
    );
    assert_eq!((class.direct.len(), class.virtual_.len()), (1, 1));
    let m = &class.direct[0];
    assert_eq!(
        (m.index, m.class, m.name, m.type_, m.access),
        (
            Some(0),
            &b"LA;"[..],
            Some(&b"m"[..]),
            Some(&b"()V"[..]),
            Some(9)
        )
    );
    let code = m.code.as_ref().unwrap();
    assert_eq!(
        (code.registers, code.ins, code.outs, code.insns_size),
        (Some(1), Some(0), Some(0), Some(2))
    );
    assert!(code.header.unwrap().ends_with(b"|[000100] A.m:()V"));
    assert_eq!(code.insns.len(), 2);
    assert_eq!(
        (code.insns[0].at, code.insns[0].text),
        (0, &b"const/4 v0, #int 0 // #0"[..])
    );
    assert_eq!((code.insns[1].at, code.insns[1].number), (1, 30));
    assert_eq!(code.catches.len(), 3);
    assert_eq!(code.positions.len(), 2);
    assert_eq!(code.locals, [&b"      locals        :"[..]]);
    let n = &class.virtual_[0];
    assert_eq!(n.name, Some(&b"n|x"[..]));
    assert!(n.code_line && n.code.is_none());

    // Inside a method every line must be one dexdump writes there.
    let broken = [
        "Opened 'x'",
        "Class #0            -",
        "  Direct methods    -",
        "    #0              : (in LA;)",
        "      bogus         : 1",
        "stray",
        "      code          -",
        "000110: 1200",
    ]
    .join("\n");
    let listing = dexdump::parse(broken.as_bytes());
    assert_eq!(listing.errors.len(), 3, "{:#?}", listing.errors);
}

#[test]
fn differences_from_the_reference_are_reported() {
    // Four edits of a real reference, each in a different part of a method, must come
    // back as exactly four mismatches that name the fixture, class, method and offset.
    let fixture = require_fixtures()
        .into_iter()
        .find(|f| f.name == "java-trycatch")
        .unwrap();
    let artifact = open_artifact(&fixture.path);
    let entries = artifact.dex_entries().unwrap();
    let text = String::from_utf8(read_ref(&fixture.dexdump_ref().unwrap())).unwrap();
    let edits = [
        (
            "|0007: const-string v1, \"close\" // string@0034",
            "|0007: const-string v1, \"clase\" // string@0034",
        ),
        ("000578: 7010 2200 0000", "000578: 7010 2300 0000"),
        ("        0x0004 line=29\n", "        0x0004 line=30\n"),
        ("          <any> -> 0x0006\n", "          <any> -> 0x0007\n"),
    ];
    let mut edited = text.clone();
    for (from, to) in edits {
        assert!(edited.contains(from), "{from}");
        edited = edited.replacen(from, to, 1);
    }
    let mut clean = Run::default();
    compare_listing(
        "java-trycatch",
        "original",
        text.as_bytes(),
        &entries,
        &mut clean,
    );
    assert!(clean.mismatches.is_empty(), "{:#?}", clean.mismatches);

    let mut run = Run::default();
    compare_listing(
        "java-trycatch",
        "edited",
        edited.as_bytes(),
        &entries,
        &mut run,
    );
    let m = &run.mismatches;
    assert_eq!(m.len(), 4, "{m:#?}");
    let res = "java-trycatch Lfx/java/trycatch/TryCatch$Res;";
    assert!(
        m[0].starts_with(&format!("{res} <init>(IZ)V @0000: line differ (line ")),
        "{m:#?}"
    );
    assert!(m[0].contains("expected `000578: 7010 2300 0000"), "{m:#?}");
    assert!(m[0].contains("actual `000578: 7010 2200 0000"), "{m:#?}");
    assert!(
        m[1].starts_with(&format!("{res} close()V @0007: operands, line differ")),
        "{m:#?}"
    );
    assert!(m[1].contains("\\\"clase\\\""), "{m:#?}");
    assert!(
        m[2].starts_with(&format!("{res} close()V: positions differ at line 3")),
        "{m:#?}"
    );
    assert!(m[3].contains("catches differ at line 3"), "{m:#?}");
    assert!(
        m[3].contains("expected `          <any> -> 0x0007`"),
        "{m:#?}"
    );
    assert_eq!(run.tally.insns, clean.tally.insns);
    assert_eq!(run.tally.operands_ok + 1, clean.tally.operands_ok);
    assert_eq!(run.tally.lines_ok + 2, clean.tally.lines_ok);
}
