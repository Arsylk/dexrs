//! Helpers shared by the integration tests: the inputs every command runs
//! over, what the format crate reports about them (the oracle the commands'
//! counts are checked against), the instruction lines and operands of a
//! `dexdump` reference, the outcome of a command, a check that output is
//! safe to print, and hand-built archives and DEX files.

// Each test binary uses a different subset of these helpers.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use dexrs::Error;
use dexrs::commands::{DumpOptions, InfoOptions, dump, info};
use dexrs_container::Artifact;
use dexrs_format::VerifyStats;
use dexrs_format::bytes::encode_uleb128;
use dexrs_format::header::{ENDIAN_CONSTANT, HEADER_SIZE, MAGIC_PREFIX, adler32};
use dexrs_testkit::{Fixture, external_fixtures, require_fixtures};

/// Every input the commands must handle: the built corpus (the multidex
/// APK included) and the external DEX files of every version.
pub fn inputs() -> Vec<Fixture> {
    let mut all = require_fixtures();
    let external = external_fixtures();
    assert!(!external.is_empty(), "no external fixtures");
    all.extend(external);
    all
}

/// What the format crate reports about one DEX entry of an artifact.
pub struct EntryFacts {
    /// The entry's label, as `DexEntry`'s `Display` prints it.
    pub label: String,
    /// What `Dex::verify` counted.
    pub stats: VerifyStats,
    /// The descriptor of every class definition, in order.
    pub descriptors: Vec<String>,
    /// How many distinct code items the methods point at.
    pub code_items: u64,
}

/// Opens `path` and verifies every DEX entry, independently of the
/// commands.
pub fn entry_facts(path: &Path) -> Vec<EntryFacts> {
    let artifact = Artifact::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let entries = artifact
        .dex_entries()
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    entries
        .iter()
        .map(|entry| {
            let dex = entry
                .open()
                .unwrap_or_else(|e| panic!("{}: {entry}: {e}", path.display()));
            let stats = dex
                .verify()
                .unwrap_or_else(|e| panic!("{}: {entry}: verify: {e}", path.display()));
            let descriptors = dex
                .class_defs()
                .iter()
                .map(|def| {
                    dex.type_desc(def.class)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            let mut code_offs = std::collections::HashSet::new();
            for def in &dex.class_defs() {
                if let Some(data) = dex.class_data(&def).unwrap() {
                    code_offs.extend(data.methods().filter_map(|m| m.unwrap().code_off));
                }
            }
            EntryFacts {
                label: entry.to_string(),
                stats,
                descriptors,
                code_items: code_offs.len() as u64,
            }
        })
        .collect()
}

/// Reads a reference file. `dexdump` writes the MUTF-8 bytes of strings as
/// they are, so a reference need not be UTF-8; the instruction lines the
/// tests read are ASCII up to the operands.
pub fn read_lossy(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Reads a reference file, plain or gzipped, lossily as [`read_lossy`]
/// does.
pub fn read_ref_lossy(path: &Path) -> String {
    String::from_utf8_lossy(&dexrs_testkit::read_ref(path)).into_owned()
}

/// Whether a line of `dexrs dump` output is an instruction line: eight
/// spaces, a hexadecimal position, `: `.
pub fn is_insn_line(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("        ") else {
        return false;
    };
    let digits = rest.bytes().take_while(u8::is_ascii_hexdigit).count();
    digits >= 4 && rest[digits..].starts_with(": ")
}

/// The position and mnemonic of a `dexrs dump` instruction line.
pub fn dump_insn(line: &str) -> (String, String) {
    let (pos, text) = dump_insn_text(line);
    let mnemonic = text.split(' ').next().unwrap();
    (pos.to_owned(), mnemonic.to_owned())
}

/// The position of a `dexrs dump` instruction line and its text after the
/// code units: `invoke-virtual {v0}, method@0003 // LFoo;->bar()V`.
pub fn dump_insn_text(line: &str) -> (&str, &str) {
    let rest = line.trim_start();
    let (pos, rest) = rest.split_once(": ").unwrap();
    // Five columns of code units, each four hex digits and a space.
    (pos, rest[25..].trim_start())
}

/// One instruction line of a `dexdump -d` listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexdumpInsn {
    /// The code-unit position, as dexdump prints it.
    pub pos: String,
    /// The mnemonic.
    pub mnemonic: String,
    /// Everything after the position: `invoke-virtual {v0}, Lfoo;.bar:()V // method@0003`.
    pub text: String,
}

/// Every instruction line of a `dexdump -d` listing, in order: lines of the
/// form `000498: 3000 0103   |0000: cmpg-double v0, v1, v3`.
pub fn dexdump_insns(text: &str) -> Vec<DexdumpInsn> {
    text.lines()
        .filter_map(|line| {
            let (addr, rest) = line.split_once(": ")?;
            if addr.len() != 6 || !addr.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let (_, insn) = rest.split_once('|')?;
            let (pos, text) = insn.split_once(": ")?;
            if pos.len() < 4 || !pos.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let mnemonic = text.split(' ').next()?;
            Some(DexdumpInsn {
                pos: pos.to_owned(),
                mnemonic: mnemonic.to_owned(),
                text: text.to_owned(),
            })
        })
        .collect()
}

/// The kinds of index operand whose symbol [`dexdump_operand`] compares.
pub const OPERAND_KINDS: [&str; 5] = ["field", "method", "type", "string", "proto"];

/// The index operand of a `dexdump` instruction (the [`DexdumpInsn::text`])
/// as `dexrs dump` writes it: the index tokens (`method@0029, proto@0006`)
/// and the symbol, normalised from dexdump's spelling to that of dex-rs
/// (`Lcls;.name:T` becomes `Lcls;->name:T`, `Lcls;.name:(A)R` becomes
/// `Lcls;->name(A)R`; the class can be an array, as in `[I.clone`). `None`
/// for an instruction without a field, method, type, string or prototype
/// operand, and for a string dexdump does not print as plain printable
/// ASCII, since the two tools escape differently.
pub fn dexdump_operand(text: &str) -> Option<(String, String)> {
    let (body, tokens) = text.rsplit_once(" // ")?;
    let (kind, _) = tokens.split_once('@')?;
    if !OPERAND_KINDS.contains(&kind) {
        return None;
    }
    let (_, operands) = body.split_once(' ')?;
    let symbol = if operands.starts_with('{') {
        operands.split_once("}, ")?.1
    } else {
        let mut rest = operands;
        while let Some((token, tail)) = rest.split_once(", ") {
            let is_register = token
                .strip_prefix('v')
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
            if !is_register {
                break;
            }
            rest = tail;
        }
        rest
    };
    let normalized = match kind {
        "type" | "proto" => symbol.to_owned(),
        "string" => {
            let inner = symbol.strip_prefix('"')?.strip_suffix('"')?;
            if !inner
                .bytes()
                .all(|b| (0x20..0x7f).contains(&b) && b != b'\\')
            {
                return None;
            }
            symbol.to_owned()
        }
        "field" => {
            let (class, member) = split_member(symbol)?;
            let (name, ty) = member.split_once(':')?;
            format!("{class}->{name}:{ty}")
        }
        _ => {
            // A method, followed by the prototype for invoke-polymorphic.
            let (method, proto) = if tokens.contains(", proto@") {
                let (method, proto) = symbol.rsplit_once(", ")?;
                (method, Some(proto))
            } else {
                (symbol, None)
            };
            let (class, member) = split_member(method)?;
            let (name, signature) = member.split_once(':')?;
            match proto {
                Some(proto) => format!("{class}->{name}{signature}, {proto}"),
                None => format!("{class}->{name}{signature}"),
            }
        }
    };
    Some((tokens.to_owned(), normalized))
}

/// Splits dexdump's `Lcls;.member` or `[I.member` into the class and the
/// member.
fn split_member(s: &str) -> Option<(&str, &str)> {
    let dims = s.bytes().take_while(|&b| b == b'[').count();
    let element = s.get(dims..)?;
    let len = if element.starts_with('L') {
        element.find(';')? + 1
    } else {
        1
    };
    let (class, rest) = s.split_at_checked(dims + len)?;
    Some((class, rest.strip_prefix('.')?))
}

/// Whether a mnemonic is that of a payload pseudo-instruction.
pub fn is_payload(mnemonic: &str) -> bool {
    matches!(
        mnemonic,
        "packed-switch-data" | "sparse-switch-data" | "array-data"
    )
}

/// A file under the system temporary directory that is removed when the
/// value is dropped.
pub struct Scratch(pub PathBuf);

impl Scratch {
    /// Writes `bytes` to a fresh file whose name contains `name`.
    pub fn new(name: &str, bytes: &[u8]) -> Self {
        let path = std::env::temp_dir().join(format!("dexrs-test-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        Self(path)
    }

    /// Replaces the file's contents.
    pub fn write(&self, bytes: &[u8]) {
        std::fs::write(&self.0, bytes).unwrap_or_else(|e| panic!("{}: {e}", self.0.display()));
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The error `info` ends with: its own, or the first one its summary
/// records. Panics when there is none.
pub fn info_error(options: &InfoOptions) -> Error {
    match info(options, &mut Vec::new()) {
        Err(e) => e,
        Ok(summary) => summary
            .first_error()
            .unwrap_or_else(|| panic!("{}: info found nothing wrong", options.path.display())),
    }
}

/// The error `dump` ends with, as [`info_error`] has it.
pub fn dump_error(options: &DumpOptions) -> Error {
    match dump(options, &mut Vec::new()) {
        Err(e) => e,
        Ok(summary) => summary
            .first_error()
            .unwrap_or_else(|| panic!("{}: dump found nothing wrong", options.path.display())),
    }
}

/// The first character of `text` that would act on a terminal or on the
/// layout of a line instead of showing: a control character other than
/// the line feed (C0, `DEL`, C1), a bidirectional control or mark, a
/// zero-width character, the byte order mark, or a line or paragraph
/// separator. `None` when the text is safe to print.
pub fn unsafe_char(text: &str) -> Option<(usize, char)> {
    text.char_indices().find(|&(_, c)| {
        (c.is_control() && c != '\n')
            || matches!(
                c,
                '\u{61c}'
                    | '\u{200b}'..='\u{200f}'
                    | '\u{2028}'..='\u{202e}'
                    | '\u{2060}'..='\u{2064}'
                    | '\u{2066}'..='\u{206f}'
                    | '\u{feff}'
            )
    })
}

/// Checks that `output` is UTF-8 and safe to print ([`unsafe_char`]), and
/// returns it as text.
pub fn safe_text<'a>(what: &str, output: &'a [u8]) -> &'a str {
    let text = std::str::from_utf8(output).unwrap_or_else(|e| panic!("{what}: not UTF-8: {e}"));
    if let Some((at, c)) = unsafe_char(text) {
        let mut from = at.saturating_sub(60);
        while !text.is_char_boundary(from) {
            from -= 1;
        }
        panic!(
            "{what}: {c:?} at byte {at}, after {:?}",
            text.get(from..at).unwrap_or_default()
        );
    }
    text
}

/// A ZIP archive of stored entries, as an APK holds them, with each name
/// written as given.
pub fn stored_zip(entries: &[(&[u8], &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let offset = u32::try_from(out.len()).unwrap();
        let crc = dexrs_container::crc32(data);
        let size = u32::try_from(data.len()).unwrap();
        let name_len = u16::try_from(name.len()).unwrap();
        // The local header: signature, version, flags, method (stored),
        // time, date, CRC-32, sizes, name and extra lengths.
        out.extend(0x0403_4B50u32.to_le_bytes());
        for v in [20u16, 0, 0, 0, 0x21] {
            out.extend(v.to_le_bytes());
        }
        for v in [crc, size, size] {
            out.extend(v.to_le_bytes());
        }
        out.extend(name_len.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(data);
        // The central directory record: signature, versions, flags,
        // method, time, date, CRC-32, sizes, name, extra and comment
        // lengths, disk, attributes and the local header's offset.
        central.extend(0x0201_4B50u32.to_le_bytes());
        for v in [20u16, 20, 0, 0, 0, 0x21] {
            central.extend(v.to_le_bytes());
        }
        for v in [crc, size, size] {
            central.extend(v.to_le_bytes());
        }
        for v in [name_len, 0, 0, 0, 0] {
            central.extend(v.to_le_bytes());
        }
        central.extend(0u32.to_le_bytes());
        central.extend(offset.to_le_bytes());
        central.extend_from_slice(name);
    }
    let cd_offset = u32::try_from(out.len()).unwrap();
    let cd_size = u32::try_from(central.len()).unwrap();
    let count = u16::try_from(entries.len()).unwrap();
    out.extend(central);
    out.extend(0x0605_4B50u32.to_le_bytes());
    for v in [0u16, 0, count, count] {
        out.extend(v.to_le_bytes());
    }
    out.extend(cd_size.to_le_bytes());
    out.extend(cd_offset.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

/// Recomputes the header checksum of a patched file.
pub fn fix_checksum(file: &mut [u8]) {
    let checksum = adler32(&file[12..]);
    file[8..12].copy_from_slice(&checksum.to_le_bytes());
}

/// Appends the ULEB128 encoding of `v`.
pub fn uleb(v: u32, out: &mut Vec<u8>) {
    encode_uleb128(v, out);
}

/// A code item of `insns_size` copies of the code unit `unit`, with one
/// register and no tries or debug info.
pub fn code_item(insns_size: u32, unit: u16) -> Vec<u8> {
    let mut item = Vec::new();
    for v in [1u16, 0, 0, 0] {
        item.extend(v.to_le_bytes());
    }
    item.extend(0u32.to_le_bytes());
    item.extend(insns_size.to_le_bytes());
    for _ in 0..insns_size {
        item.extend(unit.to_le_bytes());
    }
    item
}

/// A class data item with `count` public direct methods, all with the
/// index of method 0 (a zero delta repeats the index) and the code offset
/// `code_off(i)` (0 for none).
pub fn class_data(count: u32, code_off: impl Fn(u32) -> u32) -> Vec<u8> {
    let mut item = Vec::new();
    for v in [0, 0, count, 0] {
        uleb(v, &mut item);
    }
    for i in 0..count {
        uleb(0, &mut item);
        uleb(1, &mut item);
        uleb(code_off(i), &mut item);
    }
    item
}

/// Assembles a version 035 file whose tables name one class `LA;` and one
/// method `LA;->m()V`, with `class_defs` definitions of `LA;` that all point
/// at the same class data. `data` writes the data section: given the
/// (4-aligned) offset where its bytes will start, it returns them and the
/// offset of the class data in them. The string data and the map list
/// follow, and the checksum is right.
pub fn hand_built_dex(class_defs: u32, data: impl FnOnce(u32) -> (Vec<u8>, u32)) -> Vec<u8> {
    const NO_INDEX: u32 = u32::MAX;
    let strings: [&[u8]; 3] = [b"LA;", b"V", b"m"];
    let string_ids_off = HEADER_SIZE;
    let type_ids_off = string_ids_off + 4 * 3;
    let proto_ids_off = type_ids_off + 4 * 2;
    let method_ids_off = proto_ids_off + 12;
    let class_defs_off = method_ids_off + 8;
    let data_off = class_defs_off + 32 * class_defs;
    let mut file = vec![0u8; HEADER_SIZE as usize];
    file.resize(data_off as usize, 0);
    let put = |file: &mut Vec<u8>, at: u32, v: u32| {
        file[at as usize..at as usize + 4].copy_from_slice(&v.to_le_bytes());
    };
    put(&mut file, type_ids_off, 0);
    put(&mut file, type_ids_off + 4, 1);
    // proto_ids[0]: shorty "V", return type V, no parameters.
    put(&mut file, proto_ids_off, 1);
    put(&mut file, proto_ids_off + 4, 1);
    // method_ids[0]: class LA;, proto 0, name "m".
    put(&mut file, method_ids_off + 4, 2);
    let (bytes, class_data_off) = data(data_off);
    for i in 0..class_defs {
        let at = class_defs_off + 32 * i;
        for (k, v) in [0, 1, NO_INDEX, 0, NO_INDEX, 0, class_data_off, 0]
            .into_iter()
            .enumerate()
        {
            put(&mut file, at + 4 * k as u32, v);
        }
    }
    file.extend(bytes);
    let mut string_offs = Vec::new();
    for s in strings {
        string_offs.push(u32::try_from(file.len()).unwrap());
        uleb(u32::try_from(s.len()).unwrap(), &mut file);
        file.extend_from_slice(s);
        file.push(0);
    }
    for (i, &off) in string_offs.iter().enumerate() {
        put(&mut file, string_ids_off + 4 * i as u32, off);
    }
    while file.len() % 4 != 0 {
        file.push(0);
    }
    let map_off = u32::try_from(file.len()).unwrap();
    let items: [(u16, u32, u32); 8] = [
        (0x0000, 1, 0),
        (0x0001, 3, string_ids_off),
        (0x0002, 2, type_ids_off),
        (0x0003, 1, proto_ids_off),
        (0x0005, 1, method_ids_off),
        (0x0006, class_defs, class_defs_off),
        (0x2002, 3, string_offs[0]),
        (0x1000, 1, map_off),
    ];
    file.extend(u32::try_from(items.len()).unwrap().to_le_bytes());
    for (kind, size, offset) in items {
        file.extend(kind.to_le_bytes());
        file.extend(0u16.to_le_bytes());
        file.extend(size.to_le_bytes());
        file.extend(offset.to_le_bytes());
    }
    let file_size = u32::try_from(file.len()).unwrap();
    file[..4].copy_from_slice(&MAGIC_PREFIX);
    file[4..8].copy_from_slice(b"035\0");
    let header = [
        (0x20, file_size),
        (0x24, HEADER_SIZE),
        (0x28, ENDIAN_CONSTANT),
        (0x34, map_off),
        (0x38, 3),
        (0x3C, string_ids_off),
        (0x40, 2),
        (0x44, type_ids_off),
        (0x48, 1),
        (0x4C, proto_ids_off),
        (0x58, 1),
        (0x5C, method_ids_off),
        (0x60, class_defs),
        (0x64, class_defs_off),
        (0x68, file_size - data_off),
        (0x6C, data_off),
    ];
    for (at, v) in header {
        put(&mut file, at, v);
    }
    fix_checksum(&mut file);
    file
}

/// A copy of a DEX file that opens but fails verification: its first two
/// `string_ids` entries are swapped, so the table is not sorted.
pub fn unsorted_strings(mut file: Vec<u8>) -> Vec<u8> {
    let at = u32::from_le_bytes(file[0x3c..0x40].try_into().unwrap()) as usize;
    let (first, second) = (file[at..at + 4].to_vec(), file[at + 4..at + 8].to_vec());
    file[at..at + 4].copy_from_slice(&second);
    file[at + 4..at + 8].copy_from_slice(&first);
    fix_checksum(&mut file);
    assert!(dexrs_format::Dex::open(&file).unwrap().verify().is_err());
    file
}

/// java-arith with its string `Ljava/lang/Object;`, the descriptor of the
/// superclass whose constructor its code calls, overwritten in place by 18
/// other bytes. The file then fails verification.
pub fn with_object_descriptor(replacement: &[u8; 18]) -> Vec<u8> {
    let mut file = std::fs::read(dexrs_testkit::fixtures_dir().join("java-arith.dex")).unwrap();
    // The string data item: its UTF-16 length, the bytes, the terminator.
    let at = file
        .windows(20)
        .position(|w| w == b"\x12Ljava/lang/Object;\x00")
        .unwrap()
        + 1;
    file[at..at + 18].copy_from_slice(replacement);
    fix_checksum(&mut file);
    file
}

/// The name of a nested DEX entry that clears the screen, sets the window
/// title and breaks the line.
pub const HOSTILE_DEX_NAME: &str = "\u{1b}[2J\u{1b}]0;PWNED\u{7}\n/classes.dex";
/// [`HOSTILE_DEX_NAME`] as the commands print it.
pub const HOSTILE_DEX_LABEL: &str = "\\u001b[2J\\u001b]0;PWNED\\u0007\\n/classes.dex";
/// The name of another entry, which only `info --list` prints.
pub const HOSTILE_LISTED_NAME: &str = "res/\u{1b}]0;PWNED\u{7}\nfake.png";
/// [`HOSTILE_LISTED_NAME`] as `info --list` prints it.
pub const HOSTILE_LISTED_LABEL: &str = "res/\\u001b]0;PWNED\\u0007\\nfake.png";

/// An archive with no top-level `classes.dex`, so that the container takes
/// the nested one named [`HOSTILE_DEX_NAME`] and labels it with the whole
/// name, and an entry named [`HOSTILE_LISTED_NAME`]. The DEX file has an
/// OSC sequence in a type descriptor and fails verification, so the label
/// also reaches an error message.
pub fn hostile_names_apk() -> Vec<u8> {
    let dex = with_object_descriptor(b"L\x1b]0;PWNED\x07\nevilx;");
    stored_zip(&[
        (HOSTILE_DEX_NAME.as_bytes(), &dex),
        (HOSTILE_LISTED_NAME.as_bytes(), b"\x89PNG\r\n\x1a\n"),
    ])
}

/// The label the container gives the DEX file of [`hostile_names_apk`] at
/// `path`, and the label the commands print for it. The container may
/// escape labels itself; the commands escape whatever it leaves, so they
/// print [`HOSTILE_DEX_LABEL`] for the raw name.
pub fn hostile_labels(path: &Path) -> (String, String) {
    let artifact = Artifact::open(path).unwrap();
    let label = artifact.dex_entries().unwrap()[0].to_string();
    let printed = if label == HOSTILE_DEX_NAME {
        HOSTILE_DEX_LABEL.to_owned()
    } else {
        assert!(unsafe_char(&label).is_none(), "{label:?}");
        label.clone()
    };
    (label, printed)
}
