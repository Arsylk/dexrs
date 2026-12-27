//! Hand-built hostile inputs. Class data shared by thousands of class
//! definitions, one large code item shared by thousands of methods, code
//! items that overlap and method counts past `u32::MAX` keep `info` linear
//! in the size of the file, with every count right. Control and layout
//! characters in a type descriptor, in the name of a nested DEX entry and
//! in a listed archive name come out escaped from both commands, error
//! messages included, while the summaries keep the names as they are.

// Tests assert on inputs they built themselves; unwrap, indexing and panic are the intended
// failure mode here.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use super::common;

use std::time::{Duration, Instant};

use common::{
    HOSTILE_DEX_LABEL, HOSTILE_LISTED_LABEL, Scratch, class_data, code_item, hand_built_dex,
};
use dexrs::FaultKind;
use dexrs::commands::{DumpOptions, InfoOptions, InfoSummary, dump, info};

/// Far more than any of these inputs takes with a walk that is linear in
/// the size of the file, even in a debug build, and far less than the walks
/// per class definition or per method they were built against take.
const BOUND: Duration = Duration::from_secs(10);

/// Runs `info` on `file`, which must finish within [`BOUND`] and write
/// only text that is safe to print.
fn timed_info(name: &str, file: &[u8]) -> (InfoSummary, String) {
    let scratch = Scratch::new(name, file);
    let mut out = Vec::new();
    let start = Instant::now();
    let summary = info(&InfoOptions::new(&scratch.0), &mut out).unwrap();
    let took = start.elapsed();
    assert!(took < BOUND, "{name}: info took {took:?}");
    assert_eq!(summary.entries.len(), 1, "{name}");
    (summary, common::safe_text(name, &out).to_owned())
}

/// The offset `data` will have at `data_off` once `before` precedes it.
fn after(data_off: u32, before: &[u8]) -> u32 {
    data_off + u32::try_from(before.len()).unwrap()
}

#[test]
fn info_walks_class_data_shared_by_many_classes_once() {
    // 2,000 class definitions share one class data item of 2,000 methods,
    // all with one code item of 1,000 instructions: a walk per class
    // definition decodes 4e9 instructions.
    let file = hand_built_dex(2000, |data_off| {
        let mut data = code_item(1000, 0x0000);
        let class_data_off = after(data_off, &data);
        data.extend(class_data(2000, |_| data_off));
        (data, class_data_off)
    });
    let (summary, text) = timed_info("shared-class-data.dex", &file);
    let c = summary.entries[0].code;
    assert_eq!(
        (c.classes_with_data, c.classes_with_code, c.class_data_items),
        (2000, 2000, 1)
    );
    assert_eq!(
        (c.methods_declared, c.methods_with_code, c.code_items),
        (2000, 2000, 1)
    );
    // The code item counts once for every method that has it.
    assert_eq!((c.insns, c.code_units), (2_000_000, 2_000_000));
    assert_eq!((c.decode_errors, c.unreadable), (0, 0));
    assert!(
        text.contains(
            "  classes with code: 2000 of 2000 (2000 with class data, 1 class data item)\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("  methods with code: 2000 of 2000 declared, 1 code item\n"),
        "{text}"
    );
}

#[test]
fn info_decodes_a_code_item_shared_by_many_methods_once() {
    // One class whose 50,000 methods, all with one index as ART allows,
    // share one code item of 125,000 instructions: a walk per method
    // decodes 6.25e9 instructions.
    let file = hand_built_dex(1, |data_off| {
        let mut data = code_item(125_000, 0x0000);
        let class_data_off = after(data_off, &data);
        data.extend(class_data(50_000, |_| data_off));
        (data, class_data_off)
    });
    let (summary, text) = timed_info("shared-code.dex", &file);
    let c = summary.entries[0].code;
    assert_eq!(
        (c.methods_declared, c.methods_with_code, c.code_items),
        (50_000, 50_000, 1)
    );
    assert_eq!((c.insns, c.code_units), (6_250_000_000, 6_250_000_000));
    assert!(
        text.contains("  instructions: 6250000000 decoded in 6250000000 code units\n"),
        "{text}"
    );
}

#[test]
fn info_counts_past_u32_without_overflow() {
    // 65,537 class definitions share one class data item of 65,536
    // methods: a walk per class definition counts 4,295,032,832 methods,
    // more than a u32 holds.
    let file = hand_built_dex(65_537, |data_off| (class_data(65_536, |_| 0), data_off));
    let (summary, _) = timed_info("many-methods.dex", &file);
    let c = summary.entries[0].code;
    assert_eq!(
        (c.classes_with_data, c.classes_with_code, c.class_data_items),
        (65_537, 0, 1)
    );
    assert_eq!(
        (c.methods_declared, c.methods_with_code, c.code_items),
        (65_536, 0, 0)
    );
}

#[test]
fn info_reads_no_code_item_into_the_next() {
    // 20,000 methods whose code items lie 8 bytes apart, each claiming
    // 0x8000 code units of the bytes after it: read to their ends, they are
    // 6.5e8 instructions in a file of 300 KB.
    const METHODS: u32 = 20_000;
    let file = hand_built_dex(1, |data_off| {
        // Every code item header reads registers 0, ins 0, outs 0x8000,
        // tries 0, debug info 0 and 0x8000 code units.
        let region = 8 * METHODS as usize + 16 + 2 * 0x8000;
        let mut data = Vec::with_capacity(region);
        while data.len() < region {
            data.extend(0u32.to_le_bytes());
            data.extend(0x8000u32.to_le_bytes());
        }
        let class_data_off = after(data_off, &data);
        data.extend(class_data(METHODS, |i| data_off + 8 * i));
        (data, class_data_off)
    });
    let (summary, text) = timed_info("overlapping-code.dex", &file);
    let c = summary.entries[0].code;
    let methods = u64::from(METHODS);
    assert_eq!((c.methods_with_code, c.code_items), (methods, methods));
    // Every item but the last runs into the next one; the last is read.
    assert_eq!(c.unreadable, methods - 1);
    assert_eq!(c.code_units, 0x8000);
    assert!(
        text.contains(&format!(
            "  !! {} class data or code items could not be read, the first: malformed item at \
             {:#x}: code item runs into the next code item\n",
            METHODS - 1,
            0x98 + 32
        )),
        "{text}"
    );
    let unreadable: Vec<_> = summary
        .faults
        .iter()
        .filter(|f| matches!(f.kind, FaultKind::Unreadable(_)))
        .collect();
    assert_eq!(unreadable.len(), 1, "{:?}", summary.faults);
}

#[test]
fn control_and_layout_characters_in_a_descriptor_are_escaped() {
    // An OSC sequence and a line break, which the descriptor grammar
    // rejects; and DEL, CSI as a C1 control, a right-to-left override and
    // a line separator, which it allows, so the Java spelling has them too.
    let cases: [(&[u8; 18], &str); 2] = [
        (
            b"L\x1b]0;PWNED\x07\nevilx;",
            "L\\u001b]0;PWNED\\u0007\\nevilx; // not a valid descriptor (string_ids[",
        ),
        (
            b"L\x7f\xc2\x9b\xe2\x80\xae\xe2\x80\xa8abcdefg;",
            "L\\u007f\\u009b\\u202e\\u2028abcdefg; // \\u007f\\u009b\\u202e\\u2028abcdefg \
             (string_ids[",
        ),
    ];
    for (i, (replacement, type_line)) in cases.iter().enumerate() {
        let file = common::with_object_descriptor(replacement);
        let scratch = Scratch::new(&format!("hostile-descriptor-{i}.dex"), &file);
        let mut out = Vec::new();
        let summary = dump(&DumpOptions::new(&scratch.0), &mut out).unwrap();
        let text = common::safe_text("dump", &out);
        assert!(text.contains(type_line), "{text}");
        // The string itself, and the type wherever it is named.
        let descriptor = type_line.split(" // ").next().unwrap();
        assert!(text.contains(&format!("\"{descriptor}\"\n")), "{text}");
        assert!(
            text.contains(&format!("// {descriptor}-><init>()V\n")),
            "{text}"
        );
        assert!(
            text.contains(&format!("    superclass    : {descriptor}\n")),
            "{text}"
        );
        let error = summary.first_error().unwrap();
        common::safe_text("dump error", error.to_string().as_bytes());
        let mut out = Vec::new();
        let summary = info(&InfoOptions::new(&scratch.0), &mut out).unwrap();
        common::safe_text("info", &out);
        let error = summary.first_error().unwrap();
        common::safe_text("info error", error.to_string().as_bytes());
    }
}

#[test]
fn control_characters_in_archive_names_are_escaped() {
    let scratch = Scratch::new("hostile-names.apk", &common::hostile_names_apk());
    let (label, printed) = common::hostile_labels(&scratch.0);
    let options = InfoOptions {
        list_entries: true,
        ..InfoOptions::new(&scratch.0)
    };
    let mut out = Vec::new();
    let summary = info(&options, &mut out).unwrap();
    let text = common::safe_text("info", &out);
    // The summary keeps the label as the container gives it; the output
    // escapes it.
    assert_eq!(summary.entries[0].label, label);
    assert!(
        text.contains(&format!("\nentry #0 {printed}: version ")),
        "{text}"
    );
    // The listing prints the names of the archive, which are raw bytes.
    assert!(
        text.contains(&format!("  {HOSTILE_LISTED_LABEL}\n")),
        "{text}"
    );
    assert!(text.contains(&format!("  {HOSTILE_DEX_LABEL}\n")), "{text}");
    let message = summary.first_error().unwrap().to_string();
    assert!(
        message.starts_with(&format!("{printed}: invalid DEX file: ")),
        "{message}"
    );
    let mut out = Vec::new();
    let summary = dump(&DumpOptions::new(&scratch.0), &mut out).unwrap();
    let text = common::safe_text("dump", &out);
    assert!(
        text.starts_with(&format!("==== {printed} (#0): version ")),
        "{text}"
    );
    assert_eq!(summary.faults[0].entry, label);
    common::safe_text(
        "dump error",
        summary.first_error().unwrap().to_string().as_bytes(),
    );
    // So is the message for an entry that is not there, which echoes the
    // command line.
    let error = common::dump_error(&DumpOptions {
        entry: Some("\u{1b}[31mclasses9.dex".into()),
        ..DumpOptions::new(&scratch.0)
    });
    assert_eq!(
        error.to_string(),
        "no DEX entry named \\u001b[31mclasses9.dex"
    );
}
