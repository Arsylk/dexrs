//! The dex-rs side of the canonical listing that `tools/refdump` prints with the Go
//! `dexfile` decoder, and a comparison of two listings. `tools/refdump/README.md`
//! specifies the format; this printer follows it line for line.

use std::collections::HashMap;
use std::fmt::Write as _;

use dexrs_container::{Artifact, DexEntry};
use dexrs_format::{Dex, EncodedMethod, MethodIdx, Offset};
use dexrs_insn::{Format, Insn, Payload, insns};

use super::{put_hex, put_i64, put_u64, show};

/// What a listing holds.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    /// Logical DEX files.
    pub dex_files: u64,
    /// Class definitions.
    pub classes: u64,
    /// Methods with code.
    pub methods: u64,
    /// Instructions, payloads not counted.
    pub insns: u64,
    /// Payload pseudo-instructions.
    pub payloads: u64,
    /// Error lines.
    pub errors: u64,
}

/// The listing of every DEX file of `artifact`, in load order.
pub fn print_artifact(artifact: &Artifact, counts: &mut Counts) -> Vec<u8> {
    let entries = artifact
        .dex_entries()
        .unwrap_or_else(|e| panic!("{}: {e}", artifact.path().display()));
    let mut out = Vec::new();
    for entry in &entries {
        print_entry(&mut out, entry, counts);
    }
    out
}

/// Appends the listing of the logical DEX file `entry`.
pub fn print_entry(out: &mut Vec<u8>, entry: &DexEntry<'_>, counts: &mut Counts) {
    counts.dex_files += 1;
    out.extend_from_slice(b"dex ");
    // `name` for a DEX file or archive entry, `name#n` for a section of a container
    // with several, as refdump labels them.
    escape(out, entry.to_string().as_bytes());
    if let Ok(dex) = entry.open() {
        out.push(b'\n');
        print_dex(out, &dex, counts);
    } else {
        out.extend_from_slice(b" error\n");
        counts.errors += 1;
    }
}

/// Appends the `class` blocks of every class definition of `dex`.
fn print_dex(out: &mut Vec<u8>, dex: &Dex<'_>, counts: &mut Counts) {
    let mut methods: Vec<EncodedMethod> = Vec::new();
    for (idx, def) in dex.class_defs().entries() {
        counts.classes += 1;
        out.extend_from_slice(b"class ");
        put_u64(out, u64::from(idx.0));
        out.push(b' ');
        let Ok(desc) = dex.type_desc(def.class) else {
            out.extend_from_slice(b"error\n");
            counts.errors += 1;
            continue;
        };
        escape(out, desc.as_bytes());
        // refdump reads a class_data_item whole, fields included, and reports the class
        // when any part of it is unreadable; reading every member here does the same.
        let data = match dex.class_data(&def) {
            Ok(Some(data)) => data,
            Ok(None) => {
                out.push(b'\n');
                continue;
            }
            Err(_) => {
                out.extend_from_slice(b" error\n");
                counts.errors += 1;
                continue;
            }
        };
        methods.clear();
        let mut readable = data.fields().all(|f| f.is_ok());
        for method in data.methods() {
            let Ok(method) = method else {
                readable = false;
                break;
            };
            methods.push(method);
        }
        if !readable {
            out.extend_from_slice(b" error\n");
            counts.errors += 1;
            continue;
        }
        out.push(b'\n');
        for method in &methods {
            if let Some(code_off) = method.code_off {
                print_method(out, dex, method.method_idx, code_off, counts);
            }
        }
    }
}

/// Appends the `method` line of the method `idx`, whose code item is at `code_off`, and
/// its instructions.
fn print_method(
    out: &mut Vec<u8>,
    dex: &Dex<'_>,
    idx: MethodIdx,
    code_off: Offset,
    counts: &mut Counts,
) {
    counts.methods += 1;
    out.extend_from_slice(b"method ");
    put_u64(out, u64::from(idx.0));
    out.push(b' ');
    if !method_desc(out, dex, idx) {
        out.extend_from_slice(b"error\n");
        counts.errors += 1;
        return;
    }
    let Ok(code) = dex.code(code_off) else {
        out.extend_from_slice(b" error\n");
        counts.errors += 1;
        return;
    };
    for v in [
        code_off.0,
        u32::from(code.registers_size),
        u32::from(code.ins_size),
        u32::from(code.outs_size),
        code.insns_size(),
        u32::from(code.tries_size()),
    ] {
        out.push(b' ');
        put_u64(out, u64::from(v));
    }
    out.push(b'\n');
    let mut sweep = insns(code.insns);
    loop {
        let at = sweep.position();
        let Some(item) = sweep.next() else {
            break;
        };
        let printed = match item {
            Ok(insn) => {
                if insn.is_payload() {
                    counts.payloads += 1;
                } else {
                    counts.insns += 1;
                }
                print_insn(out, code.insns, &insn)
            }
            Err(_) => false,
        };
        if !printed {
            put_u64(out, u64::from(at.0));
            out.extend_from_slice(b" error\n");
            counts.errors += 1;
            break;
        }
    }
}

/// Appends `Lclass;->name(parameters)return` of method `idx`, escaped; `false`, with
/// nothing appended, when a part of it cannot be read.
fn method_desc(out: &mut Vec<u8>, dex: &Dex<'_>, idx: MethodIdx) -> bool {
    let mut desc = Vec::new();
    let mut build = || -> dexrs_format::Result<()> {
        let id = dex.method(idx)?;
        let proto = dex.proto(id.proto)?;
        escape(&mut desc, dex.type_desc(id.class)?.as_bytes());
        desc.extend_from_slice(b"->");
        escape(&mut desc, dex.string(id.name)?.as_bytes());
        desc.push(b'(');
        for param in &proto.params {
            escape(&mut desc, dex.type_desc(param)?.as_bytes());
        }
        desc.push(b')');
        escape(&mut desc, dex.type_desc(proto.return_type)?.as_bytes());
        Ok(())
    };
    if build().is_err() {
        return false;
    }
    out.extend_from_slice(&desc);
    true
}

/// Appends the line of one instruction or payload, `false` (with a partial line that the
/// caller replaces by an error line) when a payload's contents cannot be parsed.
pub fn print_insn(out: &mut Vec<u8>, code: &[u8], insn: &Insn) -> bool {
    let start = out.len();
    put_u64(out, u64::from(insn.at().0));
    out.push(b' ');
    if let Some(ident) = insn.opcode().payload_ident() {
        put_hex(out, u64::from(ident), 4);
        uint(out, insn.units());
        match Payload::of(code, insn) {
            Some(Ok(Payload::PackedSwitch(p))) => {
                uint(out, p.len());
                int(out, p.first_key());
                for target in p.targets() {
                    int(out, target);
                }
            }
            Some(Ok(Payload::SparseSwitch(p))) => {
                uint(out, p.len());
                for key in p.keys() {
                    int(out, key);
                }
                for target in p.targets() {
                    int(out, target);
                }
            }
            Some(Ok(Payload::FillArrayData(p))) => {
                uint(out, p.element_width());
                uint(out, p.element_count());
                if matches!(p.element_width(), 1 | 2 | 4 | 8) {
                    for element in p.elements() {
                        // Little-endian, unsigned.
                        let v = element
                            .iter()
                            .rev()
                            .fold(0u64, |v, &b| v << 8 | u64::from(b));
                        uint(out, v);
                    }
                } else {
                    for &b in p.data() {
                        uint(out, b);
                    }
                }
            }
            _ => {
                out.truncate(start);
                return false;
            }
        }
        out.push(b'\n');
        return true;
    }
    put_hex(out, u64::from(insn.raw_opcode()), 2);
    uint(out, insn.units());
    let (va, vb, vc) = (insn.va(), insn.vb(), insn.vc());
    match insn.format() {
        Format::F10x | Format::Payload => {}
        Format::F12x | Format::F22x | Format::F32x => {
            uint(out, va);
            uint(out, vb);
        }
        Format::F11n | Format::F21s | Format::F21h | Format::F31i | Format::F51l => {
            uint(out, va);
            int(out, insn.literal());
        }
        Format::F11x => uint(out, va),
        Format::F10t | Format::F20t | Format::F30t => int(out, insn.target()),
        Format::F21t | Format::F31t => {
            uint(out, va);
            int(out, insn.target());
        }
        Format::F21c | Format::F31c => {
            uint(out, va);
            uint(out, insn.raw_index());
        }
        Format::F23x => {
            uint(out, va);
            uint(out, vb);
            uint(out, vc);
        }
        Format::F22b | Format::F22s => {
            uint(out, va);
            uint(out, vb);
            int(out, insn.literal());
        }
        Format::F22t => {
            uint(out, va);
            uint(out, vb);
            int(out, insn.target());
        }
        Format::F22c | Format::F22cs => {
            uint(out, va);
            uint(out, vb);
            uint(out, insn.raw_index());
        }
        Format::F35c | Format::F35ms | Format::F35mi | Format::F45cc => {
            let regs = insn.regs();
            uint(out, regs.len());
            for &reg in regs {
                uint(out, reg);
            }
            uint(out, insn.raw_index());
            if let Some(proto) = insn.proto_index() {
                uint(out, proto);
            }
        }
        Format::F3rc | Format::F3rms | Format::F3rmi | Format::F4rcc => {
            let (first, count) = insn.register_range().unwrap_or_default();
            uint(out, count);
            uint(out, first);
            uint(out, insn.raw_index());
            if let Some(proto) = insn.proto_index() {
                uint(out, proto);
            }
        }
        // No opcode has this suggested-only format; it is listed for completeness.
        Format::F20bc => {
            int(out, insn.literal());
            uint(out, insn.raw_index());
        }
    }
    out.push(b'\n');
    true
}

/// Appends ` v` for an unsigned operand.
fn uint(out: &mut Vec<u8>, v: impl Into<Unsigned>) {
    out.push(b' ');
    put_u64(out, v.into().0);
}

/// Appends ` v` for a signed operand.
fn int(out: &mut Vec<u8>, v: impl Into<i64>) {
    out.push(b' ');
    put_i64(out, v.into());
}

/// An unsigned operand of any width, `usize` included.
pub struct Unsigned(u64);

impl From<u8> for Unsigned {
    fn from(v: u8) -> Self {
        Self(u64::from(v))
    }
}

impl From<u16> for Unsigned {
    fn from(v: u16) -> Self {
        Self(u64::from(v))
    }
}

impl From<u32> for Unsigned {
    fn from(v: u32) -> Self {
        Self(u64::from(v))
    }
}

impl From<u64> for Unsigned {
    fn from(v: u64) -> Self {
        Self(v)
    }
}

impl From<usize> for Unsigned {
    fn from(v: usize) -> Self {
        Self(v as u64)
    }
}

/// Appends `raw` as refdump writes names and descriptors: printable ASCII other than
/// `\` as it is, every other byte as `\xNN`.
pub fn escape(out: &mut Vec<u8>, raw: &[u8]) {
    for &b in raw {
        if b > b' ' && b < 0x7f && b != b'\\' {
            out.push(b);
        } else {
            out.extend_from_slice(b"\\x");
            put_hex(out, u64::from(b), 2);
        }
    }
}

/// A header line (`dex`, `class` or `method`) and the instruction lines after it.
#[derive(Debug)]
pub struct Block<'a> {
    /// The 1-based line number of the header in its listing.
    pub line: usize,
    /// The header line, empty for lines before the first header.
    pub header: &'a [u8],
    /// The lines up to the next header.
    pub body: Vec<&'a [u8]>,
}

/// Whether `line` starts a block.
fn is_header(line: &[u8]) -> bool {
    line.starts_with(b"dex ") || line.starts_with(b"class ") || line.starts_with(b"method ")
}

/// Splits a listing into blocks.
pub fn blocks(text: &[u8]) -> Vec<Block<'_>> {
    let mut out: Vec<Block<'_>> = Vec::new();
    for (i, line) in super::lines(text).enumerate() {
        if is_header(line) {
            out.push(Block {
                line: i + 1,
                header: line,
                body: Vec::new(),
            });
        } else if let Some(block) = out.last_mut() {
            block.body.push(line);
        } else {
            out.push(Block {
                line: i + 1,
                header: b"",
                body: vec![line],
            });
        }
    }
    out
}

/// The outcome of comparing listings.
#[derive(Debug, Default)]
pub struct Comparison {
    /// Instruction lines compared (the longer side of every pair of blocks, and every
    /// line of a block that only one listing has).
    pub lines: u64,
    /// Instruction lines found equal.
    pub equal: u64,
    /// Instruction lines and headers that differ: every differing instruction line, every
    /// block out of place, and the header and every line of a block that only one
    /// listing has.
    pub mismatches: u64,
    /// One message per differing block, naming the listing, the DEX file, the class, the
    /// method, the first differing line and both sides of it.
    pub messages: Vec<String>,
}

/// The counts of a [`Comparison`] at one moment, so that what one input added can be
/// told from the totals.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    /// [`Comparison::lines`].
    pub lines: u64,
    /// [`Comparison::equal`].
    pub equal: u64,
    /// [`Comparison::mismatches`].
    pub mismatches: u64,
}

impl Tally {
    /// What was counted from `before` to `self`. Every count only grows, so this cannot
    /// underflow for a `before` taken earlier from the same comparison.
    pub fn since(self, before: Tally) -> Tally {
        Tally {
            lines: self.lines - before.lines,
            equal: self.equal - before.equal,
            mismatches: self.mismatches - before.mismatches,
        }
    }
}

impl Comparison {
    /// The counts as they stand.
    pub fn tally(&self) -> Tally {
        Tally {
            lines: self.lines,
            equal: self.equal,
            mismatches: self.mismatches,
        }
    }

    /// The messages, at most `limit` of them, as one text.
    pub fn report(&self, limit: usize) -> String {
        let mut text = self
            .messages
            .iter()
            .take(limit)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        if self.messages.len() > limit {
            write!(
                text,
                "\n... and {} more differing blocks",
                self.messages.len() - limit
            )
            .unwrap();
        }
        text
    }
}

/// Compares the listing `actual` (dex-rs) with `expected` (refdump), block by block, and
/// records every difference. `context` names the input in messages.
///
/// When both listings have the same headers in the same order, every block is compared
/// with the block at the same position. Otherwise the order and the nesting of the
/// blocks differ, which `tools/refdump/README.md` fixes as much as their contents, so
/// every misplaced block counts as a difference. Each block is paired with the block of
/// the other listing that has the same header in the same logical DEX file (the k-th
/// such block of one listing with the k-th of the other, should a header repeat), the
/// longest sequence of pairs in the order of both listings is taken to be in place, and
/// every other block is a difference: a pair off that sequence is out of place (one
/// mismatch, its contents still compared), and a block without a partner is missing
/// from the other listing (its header and every line of it). A listing whose headers
/// differ in any way from the other's thus always has at least one mismatch.
pub fn compare(context: &str, expected: &[u8], actual: &[u8], cmp: &mut Comparison) {
    let exp = blocks(expected);
    let act = blocks(actual);
    let exp_scopes = scopes(&exp);
    let act_scopes = scopes(&act);
    let aligned = exp.len() == act.len() && exp.iter().zip(&act).all(|(e, a)| e.header == a.header);
    if aligned {
        for ((e, a), scope) in exp.iter().zip(&act).zip(&exp_scopes) {
            compare_bodies(&place(context, *scope, e.header), e, a, cmp);
        }
        return;
    }

    let act_partner = pair(&exp, &exp_scopes, &act, &act_scopes);
    let mut exp_partner = vec![None; exp.len()];
    for (a, e) in act_partner.iter().enumerate() {
        if let Some(e) = *e {
            exp_partner[e] = Some(a);
        }
    }
    // The pairs in the order of the dex-rs listing, and of them the longest sequence that
    // is in the order of the reference too: the blocks in place.
    let pairs: Vec<(usize, usize)> = act_partner
        .iter()
        .enumerate()
        .filter_map(|(a, e)| e.map(|e| (e, a)))
        .collect();
    let order: Vec<usize> = pairs.iter().map(|&(e, _)| e).collect();
    let in_place: Vec<(usize, usize)> = longest_increasing(&order)
        .into_iter()
        .map(|k| pairs[k])
        .collect();
    cmp.messages.push(format!(
        "{context}: the listings have different blocks: {} in the reference and {} from \
         dex-rs, {} of them in place, {} out of place, {} only in the reference and {} \
         only from dex-rs; the differing ones follow",
        exp.len(),
        act.len(),
        in_place.len(),
        pairs.len() - in_place.len(),
        exp.len() - pairs.len(),
        act.len() - pairs.len()
    ));

    // Every block between two blocks in place differs, in reference order: one that is
    // paired is out of place, reported with its reference position; one that is not is
    // missing from the other listing.
    let (mut next_e, mut next_a) = (0, 0);
    for (stop_e, stop_a) in in_place.iter().copied().chain([(exp.len(), act.len())]) {
        for e in next_e..stop_e {
            let (block, scope) = (&exp[e], exp_scopes[e]);
            let place = place(context, scope, block.header);
            if let Some(a) = exp_partner[e] {
                let (other, other_scope) = (&act[a], act_scopes[a]);
                cmp.mismatches += 1;
                let under = if other_scope.class == scope.class {
                    String::new()
                } else if other_scope.class.is_empty() {
                    " outside any class".to_owned()
                } else {
                    format!(" under {}", show(other_scope.class))
                };
                cmp.messages.push(format!(
                    "{place}: out of place: reference line {}, dex-rs line {}{under}",
                    block.line, other.line
                ));
                compare_bodies(&place, block, other, cmp);
            } else {
                cmp.mismatches += 1 + block.body.len() as u64;
                cmp.lines += block.body.len() as u64;
                cmp.messages.push(format!(
                    "{place}: missing from the dex-rs listing (reference line {}, {} \
                     instruction lines)",
                    block.line,
                    block.body.len()
                ));
            }
        }
        for a in next_a..stop_a {
            // A paired block was reported with its reference position.
            if act_partner[a].is_some() {
                continue;
            }
            let (block, scope) = (&act[a], act_scopes[a]);
            cmp.mismatches += 1 + block.body.len() as u64;
            cmp.lines += block.body.len() as u64;
            cmp.messages.push(format!(
                "{}: not in the reference (dex-rs line {}, {} instruction lines)",
                place(context, scope, block.header),
                block.line,
                block.body.len()
            ));
        }
        if let (Some(e), Some(a)) = (exp.get(stop_e), act.get(stop_a)) {
            compare_bodies(&place(context, exp_scopes[stop_e], e.header), e, a, cmp);
        }
        (next_e, next_a) = (stop_e + 1, stop_a + 1);
    }
}

/// Where a block sits: the headers of the `dex` and `class` blocks it belongs to, empty
/// where there is none. A `dex` or `class` block belongs to itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Scope<'a> {
    dex: &'a [u8],
    class: &'a [u8],
}

/// The scope of every block of a listing.
fn scopes<'a>(blocks: &[Block<'a>]) -> Vec<Scope<'a>> {
    let mut scope = Scope {
        dex: b"",
        class: b"",
    };
    blocks
        .iter()
        .map(|block| {
            if block.header.starts_with(b"dex ") {
                scope = Scope {
                    dex: block.header,
                    class: b"",
                };
            } else if block.header.starts_with(b"class ") {
                scope.class = block.header;
            }
            scope
        })
        .collect()
}

/// `context: dex class: header`, naming a block by the blocks it belongs to.
fn place(context: &str, scope: Scope<'_>, header: &[u8]) -> String {
    let what = if header.is_empty() {
        "the lines before the first header".to_owned()
    } else {
        show(header)
    };
    let parents: Vec<String> = [scope.dex, scope.class]
        .into_iter()
        .filter(|parent| !parent.is_empty() && *parent != header)
        .map(show)
        .collect();
    if parents.is_empty() {
        format!("{context}: {what}")
    } else {
        format!("{context}: {}: {what}", parents.join(" "))
    }
}

/// For every block of `act`, the block of `exp` with the same header in the same logical
/// DEX file: the k-th block with a given header and `dex` header of one listing pairs
/// with the k-th of the other, so every block has at most one partner.
fn pair(
    exp: &[Block<'_>],
    exp_scopes: &[Scope<'_>],
    act: &[Block<'_>],
    act_scopes: &[Scope<'_>],
) -> Vec<Option<usize>> {
    let mut seen: HashMap<(&[u8], &[u8]), usize> = HashMap::new();
    let mut index: HashMap<(&[u8], &[u8], usize), usize> = HashMap::new();
    for (i, (block, scope)) in exp.iter().zip(exp_scopes).enumerate() {
        let n = seen.entry((scope.dex, block.header)).or_default();
        index.insert((scope.dex, block.header, *n), i);
        *n += 1;
    }
    let mut seen: HashMap<(&[u8], &[u8]), usize> = HashMap::new();
    act.iter()
        .zip(act_scopes)
        .map(|(block, scope)| {
            let n = seen.entry((scope.dex, block.header)).or_default();
            let k = *n;
            *n += 1;
            index.remove(&(scope.dex, block.header, k))
        })
        .collect()
}

/// The positions in `seq` of a longest strictly increasing subsequence of it, in order
/// (patience sorting, `O(n log n)`).
fn longest_increasing(seq: &[usize]) -> Vec<usize> {
    // `tails[k]` is the position of the smallest last element of an increasing
    // subsequence of length `k + 1` found so far; `prev[i]` the position before `i` in
    // the subsequence that ends at `i`.
    let mut tails: Vec<usize> = Vec::new();
    let mut prev: Vec<Option<usize>> = vec![None; seq.len()];
    for (i, &v) in seq.iter().enumerate() {
        let k = tails.partition_point(|&t| seq[t] < v);
        if let Some(k) = k.checked_sub(1) {
            prev[i] = Some(tails[k]);
        }
        if k == tails.len() {
            tails.push(i);
        } else {
            tails[k] = i;
        }
    }
    let mut out = Vec::with_capacity(tails.len());
    let mut at = tails.last().copied();
    while let Some(i) = at {
        out.push(i);
        at = prev[i];
    }
    out.reverse();
    out
}

/// Compares the instruction lines of two blocks with the same header.
fn compare_bodies(place: &str, e: &Block<'_>, a: &Block<'_>, cmp: &mut Comparison) {
    let n = e.body.len().max(a.body.len());
    cmp.lines += n as u64;
    let mut first: Option<usize> = None;
    let mut differing = 0u64;
    for i in 0..n {
        if e.body.get(i) == a.body.get(i) {
            cmp.equal += 1;
        } else {
            differing += 1;
            first.get_or_insert(i);
        }
    }
    let Some(i) = first else {
        return;
    };
    cmp.mismatches += differing;
    let side = |b: &Block<'_>| {
        b.body
            .get(i)
            .map_or_else(|| "<none>".to_owned(), |l| show(l))
    };
    let offset = e
        .body
        .get(i)
        .or(a.body.get(i))
        .and_then(|l| l.split(|&b| b == b' ').next())
        .map_or_else(String::new, show);
    cmp.messages.push(format!(
        "{place}: at code unit {offset} (reference line {}): expected `{}`, actual `{}`; {} of \
         {n} lines differ{}",
        e.line + i + 1,
        side(e),
        side(a),
        differing,
        if e.body.len() == a.body.len() {
            String::new()
        } else {
            format!(
                " ({} lines in the reference, {} from dex-rs)",
                e.body.len(),
                a.body.len()
            )
        }
    ));
}
