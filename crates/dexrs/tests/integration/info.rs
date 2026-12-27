//! `dexrs info` over every fixture: the report succeeds and names every
//! DEX entry, its table and code counts agree with what `Dex::verify`
//! counted, its instruction counts agree with the `dexdump` references, and
//! inputs that cannot be read or are invalid fail with exit code 1. A
//! problem with one DEX file, a checksum mismatch included, is reported
//! and recorded as a fault while the report goes on, and the summary comes
//! back with it.

// Tests assert on fixtures they read themselves; unwrap, indexing and panic are the intended
// failure mode here.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use super::common;

use common::Scratch;
use dexrs::commands::{InfoOptions, info};
use dexrs::{Error, FaultKind};
use dexrs_container::{Artifact, ArtifactKind};
use dexrs_format::Dex;
use dexrs_testkit::{fixtures, fixtures_dir, malformed_fixtures};

fn fixture_bytes(name: &str) -> Vec<u8> {
    std::fs::read(fixtures_dir().join(name)).unwrap()
}

/// Runs `info` with `options`, returning the summary and the text.
fn report(options: &InfoOptions) -> (dexrs::commands::InfoSummary, String) {
    let mut out = Vec::new();
    let summary = info(options, &mut out).unwrap_or_else(|e| panic!("{e}"));
    (summary, common::safe_text("info", &out).to_owned())
}

#[test]
fn info_reports_every_fixture() {
    let inputs = common::inputs();
    for fixture in &inputs {
        let name = &fixture.name;
        let mut out = Vec::new();
        let summary = info(&InfoOptions::new(&fixture.path), &mut out)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let text = common::safe_text(name, &out);
        assert!(summary.faults.is_empty(), "{name}: {:?}", summary.faults);
        assert!(summary.first_error().is_none(), "{name}");
        let artifact = Artifact::open(&fixture.path).unwrap();
        assert_eq!(summary.sha256, artifact.sha256_hex(), "{name}");
        assert_eq!(summary.kind, artifact.kind(), "{name}");
        assert_eq!(summary.size, artifact.bytes().len(), "{name}");
        assert!(
            text.contains(&format!("sha256     : {}\n", summary.sha256)),
            "{name}"
        );
        assert!(
            text.contains(&format!("kind       : {}\n", summary.kind)),
            "{name}"
        );
        assert!(text.contains("\nelapsed    : "), "{name}");
        let facts = common::entry_facts(&fixture.path);
        assert!(!facts.is_empty(), "{name}");
        assert_eq!(summary.entries.len(), facts.len(), "{name}");
        assert!(
            text.contains(&format!("dex files  : {}\n", facts.len())),
            "{name}"
        );
        for (i, (entry, fact)) in summary.entries.iter().zip(&facts).enumerate() {
            let s = &fact.stats;
            let at = format!("{name}: {}", fact.label);
            assert_eq!(entry.index, i, "{at}");
            assert_eq!(entry.label, fact.label, "{at}");
            let t = entry.tables;
            assert_eq!(
                [
                    t.map_items,
                    t.strings,
                    t.types,
                    t.protos,
                    t.fields,
                    t.methods,
                    t.class_defs,
                    t.call_site_ids,
                    t.method_handles
                ],
                [
                    s.map_items,
                    s.strings,
                    s.types,
                    s.protos,
                    s.fields,
                    s.methods,
                    s.class_defs,
                    s.call_site_ids,
                    s.method_handles
                ],
                "{at}: table counts"
            );
            let c = entry.code;
            // No compiler shares class data between classes, so walking
            // each item once agrees with verify, which walks every class.
            // Shared code items are counted for every method, as verify
            // counts them.
            assert_eq!(c.classes_with_data, s.class_data_items, "{at}");
            assert_eq!(c.class_data_items, c.classes_with_data, "{at}");
            assert_eq!(c.methods_declared, u64::from(s.encoded_methods), "{at}");
            assert_eq!(c.methods_with_code, u64::from(s.code_items), "{at}");
            assert_eq!(c.code_items, fact.code_items, "{at}");
            assert_eq!(c.code_units, s.insn_units, "{at}");
            assert_eq!(c.unreadable, 0, "{at}");
            assert!(c.classes_with_code <= c.classes_with_data, "{at}");
            assert_eq!(c.decode_errors, 0, "{at}");
            assert_eq!(c.insns == 0, c.code_units == 0, "{at}");
            assert!(c.insns <= c.code_units, "{at}");
            assert!(entry.checksum_ok, "{at}");
            let stats = entry.verify.as_ref().unwrap();
            assert_eq!(stats.class_defs, s.class_defs, "{at}");
            assert!(
                text.contains(&format!(
                    "entry #{i} {}: version {}, {} bytes",
                    fact.label, entry.version, entry.size
                )),
                "{at}"
            );
            assert!(
                text.contains(&format!(
                    "  instructions: {} decoded in {} code units\n",
                    c.insns, c.code_units
                )),
                "{at}"
            );
        }
    }
}

#[test]
fn info_counts_a_code_item_shared_by_methods_for_each_of_them() {
    // Methods of this version 041 file share code items, as a compiler may
    // write identical methods.
    let path = fixtures_dir().join("external-v041.dex");
    let (summary, text) = report(&InfoOptions::new(&path));
    let c = summary.entries[0].code;
    let fact = &common::entry_facts(&path)[0];
    assert!(c.code_items < c.methods_with_code, "{c:?}");
    assert_eq!(c.code_items, fact.code_items);
    // Each method counts its code, as verify and a dump count it.
    assert_eq!(c.code_units, fact.stats.insn_units);
    let mut out = Vec::new();
    let dumped =
        dexrs::commands::dump(&dexrs::commands::DumpOptions::new(&path), &mut out).unwrap();
    assert_eq!(dumped.insns, c.insns);
    assert!(
        text.contains(&format!(
            "  methods with code: {} of {} declared, {} code items\n",
            c.methods_with_code, c.methods_declared, c.code_items
        )),
        "{text}"
    );
}

#[test]
fn info_instruction_counts_match_dexdump() {
    let mut compared = 0;
    for fixture in fixtures() {
        let Some(reference) = fixture.dexdump_ref() else {
            continue;
        };
        let listing = common::dexdump_insns(&common::read_lossy(&reference));
        let real = listing
            .iter()
            .filter(|insn| !common::is_payload(&insn.mnemonic))
            .count() as u64;
        let summary = info(&InfoOptions::new(&fixture.path), &mut Vec::new()).unwrap();
        assert_eq!(summary.entries.len(), 1, "{}", fixture.name);
        assert_eq!(summary.entries[0].code.insns, real, "{}", fixture.name);
        compared += 1;
    }
    assert!(
        compared >= 60,
        "only {compared} dexdump references compared"
    );
}

#[test]
fn info_shows_every_logical_file_of_a_container() {
    let path = fixtures_dir().join("external-container041.dex");
    let mut out = Vec::new();
    let summary = info(&InfoOptions::new(&path), &mut out).unwrap();
    assert_eq!(summary.kind, ArtifactKind::Container);
    let labels: Vec<&str> = summary.entries.iter().map(|e| e.label.as_str()).collect();
    assert_eq!(
        labels,
        ["external-container041.dex#0", "external-container041.dex#1"]
    );
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("entry #1 external-container041.dex#1: version 041"));
}

#[test]
fn info_lists_the_entries_of_an_apk() {
    let path = fixtures_dir().join("external-multidex.apk");
    let mut out = Vec::new();
    let summary = info(&InfoOptions::new(&path), &mut out).unwrap();
    assert_eq!(summary.kind, ArtifactKind::Zip);
    let labels: Vec<&str> = summary.entries.iter().map(|e| e.label.as_str()).collect();
    assert_eq!(labels, ["classes.dex", "classes2.dex"]);
    let text = String::from_utf8(out).unwrap();
    let artifact = Artifact::open(&path).unwrap();
    let zip = artifact.zip().unwrap();
    assert_eq!(summary.archive_entries, Some(zip.entry_count()));
    assert!(text.contains(&format!("archive    : {} entries", zip.entry_count())));
    // The archive's own entries are listed only on request.
    let names: Vec<String> = zip
        .entries()
        .map(|e| e.unwrap().name().into_owned())
        .collect();
    assert!(names.iter().any(|n| !n.starts_with("classes")), "{names:?}");
    assert!(!names.iter().all(|n| text.contains(n.as_str())));
    let mut out = Vec::new();
    let options = InfoOptions {
        list_entries: true,
        ..InfoOptions::new(&path)
    };
    info(&options, &mut out).unwrap();
    let listed = String::from_utf8(out).unwrap();
    for name in &names {
        assert!(listed.contains(&format!("  {name}\n")), "{name} not listed");
    }
}

#[test]
fn info_fails_on_unreadable_and_invalid_inputs() {
    let missing = fixtures_dir().join("no-such-file.dex");
    let error = info(&InfoOptions::new(&missing), &mut Vec::new()).unwrap_err();
    assert!(matches!(error, Error::Open(_)), "{error:?}");
    assert_eq!(error.exit_code(), 1);
    assert!(error.to_string().contains("no-such-file.dex"), "{error}");
    let malformed = malformed_fixtures();
    assert!(malformed.len() >= 8, "{malformed:?}");
    for fixture in malformed {
        let error = common::info_error(&InfoOptions::new(&fixture.path));
        assert_eq!(error.exit_code(), 1, "{}: {error}", fixture.name);
        assert!(!error.to_string().is_empty(), "{}", fixture.name);
    }
}

#[test]
fn info_fails_on_a_checksum_mismatch_unless_told_to_ignore_it() {
    // The first signature byte is covered by the checksum and ignored by
    // verify.
    let mut file = fixture_bytes("java-arith.dex");
    file[12] ^= 0xff;
    let scratch = Scratch::new("info-checksum.dex", &file);
    let (summary, text) = report(&InfoOptions::new(&scratch.0));
    let entry = &summary.entries[0];
    assert!(!entry.checksum_ok);
    assert!(entry.verify.is_ok());
    assert!(text.contains("  checksum: MISMATCH: header 0x"), "{text}");
    assert!(text.contains("  verify: ok ("), "{text}");
    let stored = u32::from_le_bytes(file[8..12].try_into().unwrap());
    let computed = Dex::open(&file).unwrap().compute_checksum();
    assert_ne!(stored, computed);
    assert_eq!(summary.faults.len(), 1, "{:?}", summary.faults);
    assert_eq!(
        summary.faults[0].kind,
        FaultKind::Checksum { stored, computed }
    );
    let error = summary.first_error().unwrap();
    assert!(
        matches!(&error, Error::ChecksumMismatch { stored: s, computed: c, .. }
            if *s == stored && *c == computed),
        "{error:?}"
    );
    assert_eq!(error.exit_code(), 1);
    assert!(error.to_string().contains("checksum mismatch"), "{error}");
    // Accepted on request, and still reported.
    let (summary, text) = report(&InfoOptions {
        ignore_checksum: true,
        ..InfoOptions::new(&scratch.0)
    });
    assert!(summary.faults.is_empty(), "{:?}", summary.faults);
    assert!(summary.first_error().is_none());
    assert!(!summary.entries[0].checksum_ok);
    assert!(
        text.contains(&format!("{computed:#010x} (ignored)\n")),
        "{text}"
    );
}

#[test]
fn info_keeps_the_summary_when_a_dex_file_is_invalid() {
    let apk = common::stored_zip(&[
        (b"classes.dex", &fixture_bytes("java-arith.dex")),
        (
            b"classes2.dex",
            &common::unsorted_strings(fixture_bytes("java-strings.dex")),
        ),
    ]);
    let scratch = Scratch::new("info-invalid.apk", &apk);
    let (summary, text) = report(&InfoOptions::new(&scratch.0));
    assert_eq!(summary.entries.len(), 2);
    let [first, second] = [&summary.entries[0], &summary.entries[1]];
    assert!(first.verify.is_ok());
    assert!(second.verify.is_err());
    // Both entries were counted in full.
    assert!(first.code.insns > 0 && second.code.insns > 0);
    assert!(second.tables.strings > 0);
    assert_eq!(text.matches("  verify: ").count(), 2, "{text}");
    assert!(text.contains("  verify: FAILED: "), "{text}");
    assert_eq!(summary.faults.len(), 1, "{:?}", summary.faults);
    assert_eq!(summary.faults[0].entry, "classes2.dex");
    assert!(matches!(summary.faults[0].kind, FaultKind::Invalid(_)));
    let error = summary.first_error().unwrap();
    assert!(
        matches!(&error, Error::Invalid { entry, .. } if entry == "classes2.dex"),
        "{error:?}"
    );
}

#[test]
fn info_goes_on_past_an_unreadable_code_item() {
    // The first code item of java-arith claims 0x7fffffff code units, far
    // more than the file holds.
    let mut damaged = fixture_bytes("java-arith.dex");
    let code_at = {
        let dex = Dex::open(&damaged).unwrap();
        let def = dex.class_def(dexrs_format::ClassDefIdx(0)).unwrap();
        let data = dex.class_data(&def).unwrap().unwrap();
        data.methods()
            .find_map(|m| m.unwrap().code_off)
            .unwrap()
            .as_usize()
    };
    damaged[code_at + 12..code_at + 16].copy_from_slice(&0x7fff_ffffu32.to_le_bytes());
    common::fix_checksum(&mut damaged);
    let apk = common::stored_zip(&[
        (b"classes.dex", &damaged),
        (b"classes2.dex", &fixture_bytes("java-strings.dex")),
    ]);
    let scratch = Scratch::new("info-unreadable.apk", &apk);
    let (summary, text) = report(&InfoOptions::new(&scratch.0));
    assert_eq!(summary.entries.len(), 2, "{text}");
    let first = &summary.entries[0];
    assert_eq!(first.code.unreadable, 1);
    // The other methods of the class were still counted.
    assert!(first.code.insns > 0);
    assert_eq!(first.code.code_items, first.code.methods_with_code);
    assert!(text.contains("  !! 1 class data or code item could not be read, the first: "));
    // Its checksum and verify lines, and the whole next entry, are there.
    assert!(text.contains("  checksum: ok\n"), "{text}");
    assert!(text.contains("entry #1 classes2.dex: "), "{text}");
    assert!(summary.entries[1].verify.is_ok());
    assert_eq!(summary.entries[1].code.unreadable, 0);
    // Verify fails on the same item and is the first fault of the entry.
    let kinds: Vec<&FaultKind> = summary.faults.iter().map(|f| &f.kind).collect();
    assert!(
        matches!(kinds[..], [FaultKind::Invalid(_), FaultKind::Unreadable(_)]),
        "{kinds:?}"
    );
    assert!(summary.faults.iter().all(|f| f.entry == "classes.dex"));
    match &summary.faults[1].kind {
        FaultKind::Unreadable(e) => {
            assert!(e.to_string().contains("truncated input"), "{e}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn info_goes_on_past_a_dex_file_that_cannot_be_opened() {
    // The header is cut off after its first 0x40 bytes.
    let truncated = fixture_bytes("java-arith.dex")[..0x40].to_vec();
    let apk = common::stored_zip(&[
        (b"classes.dex", &truncated),
        (b"classes2.dex", &fixture_bytes("java-strings.dex")),
    ]);
    let scratch = Scratch::new("info-unopened.apk", &apk);
    let (summary, text) = report(&InfoOptions::new(&scratch.0));
    assert!(text.contains("dex files  : 2\n"), "{text}");
    assert!(
        text.contains("entry #0 classes.dex: cannot be opened: "),
        "{text}"
    );
    assert!(text.contains("entry #1 classes2.dex: version "), "{text}");
    assert_eq!(summary.entries.len(), 1);
    assert_eq!(summary.entries[0].label, "classes2.dex");
    assert_eq!(summary.entries[0].index, 1);
    assert_eq!(summary.faults.len(), 1);
    assert!(matches!(summary.faults[0].kind, FaultKind::Unopened(_)));
    let error = summary.first_error().unwrap();
    assert!(
        matches!(&error, Error::Open(dexrs_container::Error::Format { entry, .. })
            if entry == "classes.dex"),
        "{error:?}"
    );
    assert_eq!(error.exit_code(), 1);
}
