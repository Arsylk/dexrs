//! `dexrs dump` over every fixture: the dump succeeds, names every DEX
//! entry and every class, its counts agree with `Dex::verify` and with its
//! own output, and its instruction listing walks the same instructions as
//! the `dexdump` references and resolves every field, method, type, string
//! and prototype operand to the same symbol; the filters and section
//! selection work; the rendering of operands, payloads, tries, values,
//! annotations, debug info and hidden-API flags is pinned on lines of the
//! fixtures, and hidden-API flags pair with the members in class-data
//! order; an unreadable item, an invalid DEX file, one that cannot be
//! opened and a checksum mismatch are reported in place without ending the
//! dump, and the summary comes back with them.

// Tests assert on fixtures they read themselves; unwrap, indexing and panic are the intended
// failure mode here.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use super::common;

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use common::{Scratch, fix_checksum};
use dexrs::commands::{DumpOptions, DumpSummary, InfoOptions, Section, dump, info};
use dexrs::{Error, FaultKind};
use dexrs_format::{ClassDefIdx, Dex, HiddenApiFlag, MapItemType};
use dexrs_insn::{Opcode, insns};
use dexrs_testkit::{fixtures, fixtures_dir};

/// Dumps with `options`, which must succeed, returning the summary and the
/// text.
fn run(options: &DumpOptions) -> (DumpSummary, String) {
    let (summary, text) = run_any(options);
    if let Some(e) = summary.first_error() {
        panic!("{}: {e}", options.path.display());
    }
    (summary, text)
}

/// Dumps with `options`, returning the summary, whatever it records, and
/// the text, which must be safe to print.
fn run_any(options: &DumpOptions) -> (DumpSummary, String) {
    let mut out = Vec::new();
    let summary =
        dump(options, &mut out).unwrap_or_else(|e| panic!("{}: {e}", options.path.display()));
    let text = common::safe_text(&options.path.display().to_string(), &out).to_owned();
    (summary, text)
}

/// Dumps `path` with everything at its default.
fn run_all(path: &Path) -> (DumpSummary, String) {
    run(&DumpOptions::new(path))
}

fn fixture(name: &str) -> PathBuf {
    fixtures_dir().join(name)
}

fn sections(path: &Path, sections: &[Section]) -> DumpOptions {
    DumpOptions {
        sections: sections.to_vec(),
        ..DumpOptions::new(path)
    }
}

#[test]
fn dump_prints_every_fixture() {
    for fixture in common::inputs() {
        let name = &fixture.name;
        let (summary, text) = run_all(&fixture.path);
        let facts = common::entry_facts(&fixture.path);
        assert_eq!(summary.entries, facts.len(), "{name}");
        assert_eq!(summary.invalid, 0, "{name}");
        assert_eq!(summary.bad_checksums, 0, "{name}");
        assert_eq!(summary.errors, 0, "{name}");
        assert!(summary.faults.is_empty(), "{name}: {:?}", summary.faults);
        assert!(!text.contains("!!"), "{name}: an item could not be read");
        let classes: u64 = facts.iter().map(|f| u64::from(f.stats.class_defs)).sum();
        let code_items: u64 = facts.iter().map(|f| u64::from(f.stats.code_items)).sum();
        assert_eq!(summary.classes, classes, "{name}");
        assert_eq!(summary.methods_with_code, code_items, "{name}");
        // The instruction counter counts what was printed.
        let printed = text
            .lines()
            .filter(|line| common::is_insn_line(line))
            .filter(|line| !common::is_payload(&common::dump_insn(line).1))
            .count() as u64;
        assert_eq!(summary.insns, printed, "{name}");
        // And agrees with `info`, which counts without printing.
        let report = info(&InfoOptions::new(&fixture.path), &mut Vec::new()).unwrap();
        let decoded: u64 = report.entries.iter().map(|e| e.code.insns).sum();
        assert_eq!(summary.insns, decoded, "{name}");
        // Each entry's part of the dump runs from its banner to the next.
        let banners: Vec<usize> = facts
            .iter()
            .enumerate()
            .map(|(i, fact)| {
                text.find(&format!("==== {} (#{i}): version ", fact.label))
                    .unwrap_or_else(|| panic!("{name}: no banner for {}", fact.label))
            })
            .collect();
        for (i, fact) in facts.iter().enumerate() {
            let end = banners.get(i + 1).copied().unwrap_or(text.len());
            let part = &text[banners[i]..end];
            let class_lines: HashSet<&str> = part
                .lines()
                .filter(|line| line.starts_with("  class_defs["))
                .collect();
            assert_eq!(
                class_lines.len(),
                fact.descriptors.len(),
                "{name}: {}",
                fact.label
            );
            for (idx, descriptor) in fact.descriptors.iter().enumerate() {
                assert!(
                    class_lines.contains(format!("  class_defs[{idx}]: {descriptor}").as_str()),
                    "{name}: {}: class {descriptor} not dumped",
                    fact.label
                );
            }
        }
        assert_eq!(
            text.matches("\nchecksum: ok\nverify: ok\n").count(),
            facts.len(),
            "{name}"
        );
    }
}

#[test]
fn dump_listing_matches_dexdump() {
    let mut compared = 0;
    let mut operands: BTreeMap<String, usize> = BTreeMap::new();
    for fixture in fixtures() {
        // The references of the fixture's DEX files, in load order; plain
        // or gzipped, one per archive entry, one for every section of a
        // container.
        let references: Option<Vec<PathBuf>> = if fixture.is_archive() {
            common::entry_facts(&fixture.path)
                .iter()
                .map(|fact| fixture.dexdump_ref_of(&fact.label))
                .collect()
        } else {
            fixture.dexdump_ref_of("").map(|r| vec![r])
        };
        let Some(references) = references else {
            continue;
        };
        let expected: Vec<common::DexdumpInsn> = references
            .iter()
            .flat_map(|r| common::dexdump_insns(&common::read_ref_lossy(r)))
            .collect();
        let (_, text) = run(&sections(&fixture.path, &[Section::Code]));
        let listed: Vec<&str> = text
            .lines()
            .filter(|line| common::is_insn_line(line))
            .collect();
        let name = &fixture.name;
        assert_eq!(listed.len(), expected.len(), "{name}");
        for (i, (ours, theirs)) in listed.iter().zip(&expected).enumerate() {
            let (pos, mnemonic) = common::dump_insn(ours);
            assert_eq!(
                (pos.as_str(), mnemonic.as_str()),
                (theirs.pos.as_str(), theirs.mnemonic.as_str()),
                "{name}: instruction {i}"
            );
            // The index operand resolves to the symbol dexdump names.
            let Some((tokens, symbol)) = common::dexdump_operand(&theirs.text) else {
                continue;
            };
            let (_, text) = common::dump_insn_text(ours);
            let (insn, resolved) = text
                .split_once(" // ")
                .unwrap_or_else(|| panic!("{name}: instruction {i} has no symbol: {ours}"));
            assert!(
                insn.ends_with(&tokens),
                "{name}: instruction {i} does not name {tokens}: {ours}"
            );
            assert_eq!(resolved, symbol, "{name}: instruction {i} at {pos}");
            let kind = tokens.split_once('@').unwrap().0.to_owned();
            *operands.entry(kind).or_default() += 1;
        }
        compared += 1;
    }
    assert!(
        compared >= 70,
        "only {compared} dexdump references compared"
    );
    // Every kind of operand was compared, the common ones thousands of
    // times.
    let at_least = [
        ("field", 3000),
        ("method", 5000),
        ("type", 2000),
        ("string", 1000),
        ("proto", 1),
    ];
    for (kind, least) in at_least {
        let n = operands.get(kind).copied().unwrap_or(0);
        assert!(n >= least, "{n} {kind} operands compared: {operands:?}");
    }
}

#[test]
fn dump_renders_operands_payloads_tries_and_metadata() {
    // (fixture, sections, lines the dump must contain)
    let cases: &[(&str, &[Section], &[&str])] = &[
        (
            "java-arith.dex",
            &[Section::Code],
            &[
                "    direct method_ids[0] Lfx/java/arith/Arith;-><init>()V: 0x10001 public constructor\n",
                "      code @0x848: registers 1, ins 1, outs 1, insns 4 units, tries 0, debug_info @0xaab\n",
                "        0000: 7010 1500 0000           invoke-direct {v0}, method@0015 // Ljava/lang/Object;-><init>()V\n",
                "        0004: 12f0                     const/4 v0, #int -1 // #ff\n",
                "      tries: none\n",
            ],
        ),
        (
            "java-strings.dex",
            &[Section::Code],
            &["const-string v0, string@006f // \"plain ascii\"\n"],
        ),
        (
            "smali-strings.dex",
            &[Section::Strings],
            &[
                "\"\\t\\n\\r\\u0001\\u001f\\\"\\\\\\u007f\"\n",
                "\"\\ud800\"\n",
                "utf16 7 \"aé中😀\\u0000z\"\n",
            ],
        ),
        (
            "smali-payloads.dex",
            &[Section::Code],
            &[
                "        0014: 0001                     packed-switch-data (8 units)\n          first_key 1, 2 targets, referenced by 0010\n          1: 001e (+000e)\n          2: 0021 (+0011)\n",
                "sparse-switch-data (6 units)\n          1 key, referenced by 001e\n          1: 0021 (+0003)\n",
                "array-data (10 units)\n          element_width 4, 3 elements, referenced by 0019\n          0: 00000001 fffffffe 7fffffff\n",
                "array-data (16 units)\n          element_width 8, 3 elements, referenced by 0023\n          0: 0000000000000001 fffffffffffffffe 7fffffffffffffff\n",
                "array-data (4 units)\n          element_width 4, 0 elements, referenced by 0034\n",
                "first_key 2147483647, 1 target, referenced by 0000\n          2147483647: 0005 (+0005)\n",
            ],
        ),
        (
            "smali-trycatch.dex",
            &[Section::Code],
            &[
                "      tries (1):\n        0000..0003 handler +0x1: <any> -> 0005\n      handlers (1) @0x51c:\n        +0x1: <any> -> 0005\n",
                "        0005..0007 handler +0x9: Ljava/lang/IllegalStateException; -> 0013, Ljava/lang/RuntimeException; -> 0016, Ljava/lang/Throwable; -> 0019\n",
            ],
        ),
        (
            "java-invokedynamic.dex",
            &[Section::Code, Section::CallSites, Section::Handles],
            &[
                "invoke-custom {}, call_site@0000 // bootstrap method_handle@0009 (invoke-static Ljava/lang/invoke/LambdaMetafactory;->altMetafactory(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;), name \"compare\", type ()Ljava/util/Comparator;, args [(method_type) (Ljava/lang/Object;Ljava/lang/Object;)I, (method_handle) invoke-static Lfx/java/invokedynamic/InvokeDynamic;->lambda$serializable$bd0e88d2$1(Ljava/lang/String;Ljava/lang/String;)I, (method_type) (Ljava/lang/String;Ljava/lang/String;)I, 5, 0]\n",
                "call_site_ids (13):\n",
                "  call_site_ids[10] @0x1967: bootstrap method_handle@0009 ",
                "  method_handles[11]: invoke-instance Lfx/java/invokedynamic/InvokeDynamic;->get()I\n",
            ],
        ),
        (
            "external-v038.dex",
            &[Section::Code],
            &[
                "invoke-polymorphic {v0, v3, v1}, method@0350, proto@001d // Ljava/lang/invoke/MethodHandle;->invokeExact([Ljava/lang/Object;)Ljava/lang/Object;, (II)I\n",
            ],
        ),
        (
            "smali-opcodes.dex",
            &[Section::Code],
            &[
                "const-method-handle v15, method_handle@0006 // invoke-static Lfx/smali/opcodes/Opcodes;->retInt()I\n",
                "const-method-type v16, proto@0012 // (ILjava/lang/String;)V\n",
            ],
        ),
        (
            "java-statics.dex",
            &[Section::Classes],
            &[
                "    static_values : @0xea0: 4 values\n",
                "    static field_ids[1] Lfx/java/statics/Statics$Consts;->N:Ljava/lang/String;: 0x0019 public static final = \"n\"\n",
                "    static field_ids[3] Lfx/java/statics/Statics$Consts;->W:J: 0x0019 public static final = 1099511627776L\n",
            ],
        ),
        (
            "java-annotations.dex",
            &[Section::Annotations],
            &[
                "        system @Ldalvik/annotation/InnerClass;(accessFlags=9737, name=\"BuildOnly\")\n",
                "        system @Ldalvik/annotation/EnclosingMethod;(value=(method) Lfx/java/annotations/Annotations;->anonymous()Ljava/lang/Runnable;)\n",
                "AnnotationDefault;(value=@Lfx/java/annotations/Annotations$Every;(b=(byte) 1, bytes=[(byte) -1, (byte) 0, (byte) 1], c=(char) 'c', d=7.5, f=6.5f, i=4, ints=[1, 2, 3], l=5L, ",
                "        system @Ldalvik/annotation/Signature;(value=[\"()\", \"Ljava/lang/Class<\", \"*>;\"])\n",
            ],
        ),
        (
            "java-debuginfo.dex",
            &[Section::Debug],
            &[
                "          v4 0000..0017 in Ljava/util/List; signature \"Ljava/util/List<Ljava/lang/String;>;\"\n",
            ],
        ),
        (
            "smali-debug.dex",
            &[Section::Debug],
            &[
                "debug_info @0x38e: line_start 0, 3 parameter names: <unnamed>, middle, <unnamed>\n",
                " prologue end\n",
                " epilogue begin\n",
            ],
        ),
    ];
    for (name, selected, lines) in cases {
        let (summary, text) = run(&sections(&fixture(name), selected));
        assert_eq!(summary.errors, 0, "{name}");
        for line in *lines {
            assert!(text.contains(line), "{name}: missing {line:?}");
        }
    }
}

#[test]
fn dump_class_filter_takes_a_descriptor_or_a_dotted_name() {
    let path = fixture("java-inner.dex");
    let facts = common::entry_facts(&path);
    let descriptor = facts[0]
        .descriptors
        .iter()
        .find(|d| d.contains('$'))
        .unwrap()
        .clone();
    let dotted = descriptor[1..descriptor.len() - 1].replace('/', ".");
    let by_descriptor = run(&DumpOptions {
        class: Some(descriptor.clone()),
        ..DumpOptions::new(&path)
    });
    let by_name = run(&DumpOptions {
        class: Some(dotted),
        ..DumpOptions::new(&path)
    });
    assert_eq!(by_descriptor.1, by_name.1);
    let (summary, text) = by_descriptor;
    assert_eq!(summary.classes, 1);
    assert!(text.contains(&format!("]: {descriptor}\n")));
    assert!(text.contains(&format!(
        "class_defs ({}), only {descriptor}:",
        facts[0].descriptors.len()
    )));
    // Only the per-class sections.
    assert!(!text.contains("string_ids ("));
    assert!(!text.contains("header @"));
    assert!(text.contains("    access        : "));
    for other in facts[0].descriptors.iter().filter(|d| **d != descriptor) {
        assert!(!text.contains(&format!("]: {other}\n")), "{other} dumped");
    }
    // A missing class is an error after the dump; a section that walks no
    // class ignores the filter.
    let missing = DumpOptions {
        class: Some("com.example.Missing".into()),
        ..DumpOptions::new(&path)
    };
    let error = common::dump_error(&missing);
    assert!(
        matches!(&error, Error::ClassNotFound { class } if class == "Lcom/example/Missing;"),
        "{error:?}"
    );
    assert_eq!(error.exit_code(), 1);
    let strings = DumpOptions {
        sections: vec![Section::Strings],
        ..missing
    };
    let (_, text) = run(&strings);
    assert!(text.contains("string_ids ("));
}

#[test]
fn dump_sections_select_what_is_printed() {
    let path = fixture("external-v038.dex");
    // A marker each section prints and no other section does.
    let markers: [(Section, &str); 14] = [
        (Section::Header, "\nheader @0x0: version 038\n"),
        (Section::Map, "\nmap_list @"),
        (Section::Strings, "\nstring_ids ("),
        (Section::Types, "\ntype_ids ("),
        (Section::Protos, "\nproto_ids ("),
        (Section::Fields, "\nfield_ids ("),
        (Section::Methods, "\nmethod_ids ("),
        (Section::Classes, "\n    superclass    : "),
        (Section::Code, "\n      code @"),
        (Section::Debug, "\n      debug_info @"),
        (Section::Annotations, "\n    annotations @"),
        (Section::CallSites, "\ncall_site_ids ("),
        (Section::Handles, "\nmethod_handles ("),
        (Section::HiddenApi, "\nhiddenapi_class_data: none\n"),
    ];
    for (section, _) in markers {
        let (summary, text) = run(&sections(&path, &[section]));
        assert_eq!(summary.errors, 0, "{section}");
        for (other, other_marker) in markers {
            assert_eq!(
                text.contains(other_marker),
                other == section,
                "--section {section}: marker of {other}"
            );
        }
        if section.is_per_class() {
            assert!(text.contains("\nclass_defs ("), "{section}");
            assert!(summary.classes > 0, "{section}");
        } else {
            assert!(!text.contains("\nclass_defs ("), "{section}");
            assert_eq!(summary.classes, 0, "{section}");
        }
    }
    // Several sections at once, in the dump's order.
    let (_, text) = run(&sections(&path, &[Section::Handles, Section::Strings]));
    let strings = text.find("\nstring_ids (").unwrap();
    let handles = text.find("\nmethod_handles (").unwrap();
    assert!(strings < handles);
}

#[test]
fn dump_without_instructions_keeps_the_rest_of_the_code() {
    let path = fixture("smali-trycatch.dex");
    let (full, full_text) = run(&sections(&path, &[Section::Code]));
    let (summary, text) = run(&DumpOptions {
        insns: false,
        ..sections(&path, &[Section::Code])
    });
    assert!(full.insns > 0);
    assert_eq!(summary.insns, 0);
    assert_eq!(summary.methods_with_code, full.methods_with_code);
    assert!(!text.lines().any(common::is_insn_line));
    assert_eq!(
        text.matches("      code @").count(),
        full_text.matches("      code @").count()
    );
    assert!(text.contains("<any> -> 0005"));
}

#[test]
fn dump_entry_selects_dex_files_by_name_or_label() {
    let apk = fixture("external-multidex.apk");
    let (summary, text) = run(&DumpOptions {
        entry: Some("classes2.dex".into()),
        ..DumpOptions::new(&apk)
    });
    assert_eq!(summary.entries, 1);
    assert!(text.starts_with("==== classes2.dex (#1): version 035,"));
    assert!(!text.contains("==== classes.dex"));

    let container = fixture("external-container041.dex");
    let (summary, text) = run(&DumpOptions {
        entry: Some("external-container041.dex#1".into()),
        ..sections(&container, &[Section::Header])
    });
    assert_eq!(summary.entries, 1);
    assert!(text.starts_with("==== external-container041.dex#1 (#1): version 041,"));
    assert!(text.contains("  header_offset   : "));
    // The name selects every logical file of the container.
    let (summary, text) = run(&DumpOptions {
        entry: Some("external-container041.dex".into()),
        ..sections(&container, &[Section::Header])
    });
    assert_eq!(summary.entries, 2);
    assert!(text.contains("==== external-container041.dex#0 (#0)"));
    assert!(text.contains("==== external-container041.dex#1 (#1)"));

    let error = dump(
        &DumpOptions {
            entry: Some("classes3.dex".into()),
            ..DumpOptions::new(&apk)
        },
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(
        matches!(&error, Error::EntryNotFound { entry } if entry == "classes3.dex"),
        "{error:?}"
    );
}

#[test]
fn dump_fails_on_unreadable_and_invalid_inputs() {
    let error = dump(
        &DumpOptions::new(fixture("no-such-file.dex")),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(matches!(error, Error::Open(_)), "{error:?}");
    assert_eq!(error.exit_code(), 1);
    for fixture in dexrs_testkit::malformed_fixtures() {
        let error = common::dump_error(&DumpOptions::new(&fixture.path));
        assert_eq!(error.exit_code(), 1, "{}: {error}", fixture.name);
    }
}

#[test]
fn dump_reports_an_unreadable_item_and_goes_on() {
    // Give the first packed-switch payload of the fixture an entry count
    // that runs past the end of its code item: the instruction sweep stops
    // there, and everything after it is still dumped.
    let path = fixture("smali-payloads.dex");
    let mut file = std::fs::read(&path).unwrap();
    let size_at = {
        let dex = Dex::open(&file).unwrap();
        let def = dex.class_def(ClassDefIdx(0)).unwrap();
        let data = dex.class_data(&def).unwrap().unwrap();
        data.methods()
            .find_map(|method| {
                let code = dex.code(method.unwrap().code_off?).unwrap();
                let payload = insns(code.insns)
                    .map(Result::unwrap)
                    .find(|insn| insn.opcode() == Opcode::PackedSwitchPayload)?;
                // The payload's second code unit is its entry count.
                Some(code.offset().as_usize() + 16 + 2 * payload.at().as_usize() + 2)
            })
            .unwrap()
    };
    file[size_at..size_at + 2].copy_from_slice(&0xffffu16.to_le_bytes());
    fix_checksum(&mut file);
    let scratch = Scratch::new("unreadable.dex", &file);
    let (summary, text) = run_any(&DumpOptions::new(&scratch.0));
    assert_eq!(summary.errors, 1);
    assert!(summary.faults.is_empty(), "{:?}", summary.faults);
    let error = summary.first_error().unwrap();
    assert!(
        matches!(error, Error::Incomplete { errors: 1 }),
        "{error:?}"
    );
    assert_eq!(error.exit_code(), 1);
    assert_eq!(text.matches("!! ").count(), 1, "{text}");
    assert!(text.contains("        !! instruction: "), "{text}");
    // The classes after the damaged method are still there.
    let (_, original) = run_all(&path);
    let last_class = original
        .lines()
        .rfind(|l| l.starts_with("  class_defs["))
        .unwrap();
    assert!(text.contains(last_class));
    assert!(text.contains("\nmethod_handles ("));
    // `info` counts the damaged code item instead of failing.
    let report = info(&InfoOptions::new(&scratch.0), &mut Vec::new()).unwrap();
    assert_eq!(report.entries[0].code.decode_errors, 1);
}

/// Adds a `hiddenapi_class_data_item` to a file with one class, in place of
/// its map list, and registers it in a new map list after it.
fn with_hiddenapi(mut file: Vec<u8>, flags: &[u8]) -> Vec<u8> {
    let (map_off, items) = {
        let dex = Dex::open(&file).unwrap();
        assert_eq!(dex.class_defs().len(), 1);
        let map = dex.map_list().unwrap();
        let items: Vec<(u16, u32, u32)> = map
            .iter()
            .filter(|item| item.kind != MapItemType::MapList)
            .map(|item| (item.kind.code(), item.size, item.offset.0))
            .collect();
        (map.offset().0, items)
    };
    assert!(map_off > 0);
    // The map list is the last item of the fixture: the section takes its
    // place and the new map list follows it, so no stale bytes are left
    // between items.
    assert_eq!(map_off as usize + 4 + 12 * (items.len() + 1), file.len());
    file.truncate(map_off as usize);
    let section_off = file.len() as u32;
    // size, the flags offset of the one class, then one ULEB128 flag per member.
    let size = 8 + flags.len() as u32;
    file.extend(size.to_le_bytes());
    file.extend(8u32.to_le_bytes());
    file.extend_from_slice(flags);
    while file.len() % 4 != 0 {
        file.push(0);
    }
    let new_map_off = file.len() as u32;
    let mut entries = items;
    entries.push((MapItemType::HiddenapiClassDataItem.code(), 1, section_off));
    entries.push((MapItemType::MapList.code(), 1, new_map_off));
    file.extend((entries.len() as u32).to_le_bytes());
    for (kind, count, offset) in entries {
        file.extend(kind.to_le_bytes());
        file.extend(0u16.to_le_bytes());
        file.extend(count.to_le_bytes());
        file.extend(offset.to_le_bytes());
    }
    let len = file.len() as u32;
    let data_off = u32::from_le_bytes(file[0x6c..0x70].try_into().unwrap());
    file[0x20..0x24].copy_from_slice(&len.to_le_bytes());
    file[0x34..0x38].copy_from_slice(&new_map_off.to_le_bytes());
    file[0x68..0x6c].copy_from_slice(&(len - data_off).to_le_bytes());
    fix_checksum(&mut file);
    file
}

#[test]
fn dump_shows_hidden_api_flags() {
    // java-arith has one class with 21 direct methods and no fields.
    let original = std::fs::read(fixture("java-arith.dex")).unwrap();
    let mut flags: Vec<u8> = (0..21).map(|i| [0, 1, 2, 3, 4, 5, 6, 7][i % 8]).collect();
    flags[8] = 0x10; // sdk, core-platform API
    flags[9] = 0x21; // unsupported, test API
    flags[10] = 0x08; // a value a later release may define
    let file = with_hiddenapi(original, &flags);
    let dex = Dex::open(&file).unwrap();
    let stats = dex.verify().unwrap();
    assert_eq!(stats.hiddenapi_classes, 1);
    let scratch = Scratch::new("hiddenapi.dex", &file);
    let (summary, text) = run(&sections(&scratch.0, &[Section::HiddenApi]));
    assert_eq!(summary.errors, 0);
    assert!(text.contains(" 1 with flags\n"), "{text}");
    let flagged: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("    direct method_ids["))
        .collect();
    assert_eq!(flagged.len(), 21, "{text}");
    assert!(flagged[0].ends_with("-><init>()V: 0x10001 public constructor [hiddenapi: sdk (0x0)]"));
    assert!(flagged[2].ends_with(" [hiddenapi: blocked (0x2)]"));
    assert!(flagged[7].ends_with(" [hiddenapi: max-target-s (0x7)]"));
    assert!(flagged[8].ends_with(" [hiddenapi: sdk,core-platform-api (0x10)]"));
    assert!(flagged[9].ends_with(" [hiddenapi: unsupported,test-api (0x21)]"));
    // A value a later release may define: the name is the format crate's
    // to choose, and the bits show what the file holds.
    let future = format!(" [hiddenapi: {} (0x8)]", HiddenApiFlag(0x08));
    assert!(flagged[10].ends_with(&future), "{}", flagged[10]);
    // The flags also annotate the class data listing of a full dump.
    let (summary, text) = run_all(&scratch.0);
    assert_eq!(summary.errors, 0);
    assert!(
        text.contains(", code @0x848 [hiddenapi: sdk (0x0)]\n"),
        "{text}"
    );
}

#[test]
fn dump_pairs_hidden_api_flags_with_members_in_class_data_order() {
    // java-types has one class with members in all four lists, so a flag
    // paired with the wrong list or position shows.
    let original = std::fs::read(fixture("java-types.dex")).unwrap();
    let sizes = {
        let dex = Dex::open(&original).unwrap();
        let def = dex.class_def(ClassDefIdx(0)).unwrap();
        let data = dex.class_data(&def).unwrap().unwrap();
        [
            data.static_fields_size(),
            data.instance_fields_size(),
            data.direct_methods_size(),
            data.virtual_methods_size(),
        ]
    };
    assert!(sizes.iter().all(|&n| n > 1), "{sizes:?}");
    // Member `i` in class-data order gets a flag that encodes `i`.
    let flag = |i: u32| ((i % 8) | (((i / 8) % 4) << 4)) as u8;
    let total: u32 = sizes.iter().sum();
    let flags: Vec<u8> = (0..total).map(flag).collect();
    let file = with_hiddenapi(original, &flags);
    assert_eq!(
        Dex::open(&file)
            .unwrap()
            .verify()
            .unwrap()
            .hiddenapi_classes,
        1
    );
    let scratch = Scratch::new("hiddenapi-types.dex", &file);
    for selected in [&[Section::HiddenApi][..], &[]] {
        let (summary, text) = run(&sections(&scratch.0, selected));
        assert_eq!(summary.errors, 0);
        let mut position = 0;
        let lists = [
            "    static field_ids[",
            "    instance field_ids[",
            "    direct method_ids[",
            "    virtual method_ids[",
        ];
        for (prefix, size) in lists.iter().zip(sizes) {
            let lines: Vec<&str> = text.lines().filter(|l| l.starts_with(prefix)).collect();
            assert_eq!(lines.len(), size as usize, "{prefix}");
            for line in lines {
                let suffix = format!(" ({:#x})]", flag(position));
                assert!(line.ends_with(&suffix), "member {position}: {line}");
                position += 1;
            }
        }
        assert_eq!(position, total);
    }
}

#[test]
fn dump_fails_on_a_checksum_mismatch_unless_told_to_ignore_it() {
    let mut file = std::fs::read(fixture("java-arith.dex")).unwrap();
    file[12] ^= 0xff;
    let scratch = Scratch::new("dump-checksum.dex", &file);
    let options = sections(&scratch.0, &[Section::Header]);
    let (summary, text) = run_any(&options);
    assert_eq!(summary.bad_checksums, 1);
    assert_eq!(summary.invalid, 0);
    assert!(
        text.contains(" bytes ====\nchecksum: MISMATCH: header 0x"),
        "{text}"
    );
    assert!(text.contains("\nverify: ok\n"), "{text}");
    assert!(text.contains("  checksum        : 0x"), "{text}");
    assert!(text.contains(" (MISMATCH: computed 0x"), "{text}");
    assert!(
        matches!(
            summary.faults[..],
            [dexrs::Fault {
                kind: FaultKind::Checksum { .. },
                ..
            }]
        ),
        "{:?}",
        summary.faults
    );
    let error = summary.first_error().unwrap();
    assert!(matches!(error, Error::ChecksumMismatch { .. }), "{error:?}");
    // The section printed does not matter: the check is the file's.
    let error = common::dump_error(&sections(&scratch.0, &[Section::Strings]));
    assert!(matches!(error, Error::ChecksumMismatch { .. }), "{error:?}");
    let (summary, text) = run(&DumpOptions {
        ignore_checksum: true,
        ..options
    });
    assert_eq!(summary.bad_checksums, 1);
    assert!(text.contains(" (ignored)\nverify: ok\n"), "{text}");
}

#[test]
fn dump_keeps_the_summary_and_goes_on_past_bad_dex_files() {
    let arith = std::fs::read(fixture("java-arith.dex")).unwrap();
    let strings = std::fs::read(fixture("java-strings.dex")).unwrap();
    let apk = common::stored_zip(&[
        (b"classes.dex", &arith),
        (b"classes2.dex", &common::unsorted_strings(strings.clone())),
        (b"classes3.dex", &arith[..0x40]),
        (b"classes4.dex", &strings),
    ]);
    let scratch = Scratch::new("dump-bad.apk", &apk);
    let (summary, text) = run_any(&sections(&scratch.0, &[Section::Classes]));
    assert_eq!(summary.entries, 4);
    assert_eq!(summary.invalid, 2);
    assert_eq!(summary.errors, 1);
    assert_eq!(summary.classes, 3);
    assert!(text.contains("==== classes2.dex (#1): version "), "{text}");
    assert!(text.contains("\nverify: FAILED: "), "{text}");
    assert!(
        text.contains("==== classes3.dex (#2): cannot be opened ====\n!! open: "),
        "{text}"
    );
    assert!(text.contains("==== classes4.dex (#3): version "), "{text}");
    let faults: Vec<(&str, &FaultKind)> = summary
        .faults
        .iter()
        .map(|f| (f.entry.as_str(), &f.kind))
        .collect();
    assert!(
        matches!(
            faults[..],
            [
                ("classes2.dex", FaultKind::Invalid(_)),
                ("classes3.dex", FaultKind::Unopened(_))
            ]
        ),
        "{faults:?}"
    );
    let error = summary.first_error().unwrap();
    assert!(
        matches!(&error, Error::Invalid { entry, .. } if entry == "classes2.dex"),
        "{error:?}"
    );
}
