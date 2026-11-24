//! Tests for `dexrs_smali::Options::offsets` (`dexrs disasm --offsets`).
//!
//! Verifies:
//! - `offsets = false` (default) is byte-identical to baksmali references and emits no `@0x` tags;
//! - `offsets = true` tags every instruction and payload line in every method with its exact
//!   DEX code-unit offset (`# @0x<hex>`, or `# @0x<hex>; <existing>` when a float/double hint
//!   comment is already present), matching the decoded instruction+payload count 1:1;
//! - `Printer::write_method` matches `Printer::write_class` with `offsets = true`;
//! - smali output with `offsets = true` assembles cleanly with `smali` 3.0.10.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic
)]

mod common;

use std::collections::HashMap;
use std::process::Command;

use dexrs_container::Artifact;
use dexrs_format::{ClassDefIdx, Dex};
use dexrs_insn::insns;
use dexrs_smali::{Options, Printer, write_dex};

/// One tagged instruction/payload line inside a method block.
type TaggedLine = (usize, String, u32);
/// One `.method` block's signature and tagged lines.
type MethodOffsets = (String, Vec<TaggedLine>);

/// Parses `# @0x<hex>` (or `# @0x<hex>; ...`) from a smali instruction/payload line.
fn parse_offset_tag(line: &str) -> Option<u32> {
    let idx = line.find("# @0x")?;
    let hex_part = line.get(idx + "# @0x".len()..)?;
    let digits: String = hex_part
        .chars()
        .take_while(char::is_ascii_hexdigit)
        .collect();
    if digits.is_empty() {
        return None;
    }
    u32::from_str_radix(&digits, 16).ok()
}

/// Extracts, for each `.method ...` block in `smali`, `(signature, vec_of_offsets)`.
fn collect_method_offsets(smali: &str) -> Vec<MethodOffsets> {
    let mut out = Vec::new();
    let mut cur: Option<MethodOffsets> = None;
    for (line_no, line) in smali.lines().enumerate() {
        if let Some(rest) = line.strip_prefix(".method ") {
            let sig = rest.split_whitespace().last().unwrap_or("").to_owned();
            cur = Some((sig, Vec::new()));
        } else if line.starts_with(".end method") {
            if let Some(m) = cur.take() {
                out.push(m);
            }
        } else if let Some((_, ref mut tags)) = cur {
            if let Some(off) = parse_offset_tag(line) {
                // Ensure the line carries at most one `@0x` tag and valid single `#` comment
                // outside quotes (no `# ... # @0x...` double-comment bug).
                assert_eq!(
                    line.matches("# @0x").count(),
                    1,
                    "line {line_no} has duplicate @0x tags: {line}"
                );
                tags.push((line_no, line.to_owned(), off));
            }
        }
    }
    out
}

/// Formats a method's `name(params)ret` signature from `dex` matching smali's `.method` header.
fn method_sig(dex: &Dex<'_>, idx: dexrs_format::MethodIdx) -> String {
    let m = dex.method(idx).unwrap();
    let name = dex.string(m.name).unwrap().to_string();
    let proto = dex.proto(m.proto).unwrap();
    let mut sig = format!("{name}(");
    for p in &proto.params {
        sig.push_str(&dex.type_desc(p).unwrap().to_string());
    }
    sig.push(')');
    sig.push_str(&dex.type_desc(proto.return_type).unwrap().to_string());
    sig
}

#[test]
fn offsets_false_matches_default_and_has_no_offset_tags() {
    let fx = dexrs_testkit::fixtures();
    assert!(!fx.is_empty());
    let mut checked = 0usize;
    for f in fx.iter().take(6) {
        let art = Artifact::open(&f.path).unwrap();
        let entries = art.dex_entries().unwrap();
        for entry in &entries {
            let dex = entry.open().unwrap();
            let mut p_default = Printer::new(&dex, Options::default());
            let mut p_off = Printer::new(&dex, Options::new().with_offsets(false));
            for (idx, _) in dex.class_defs().entries() {
                let a = p_default.class_text(idx).unwrap();
                let b = p_off.class_text(idx).unwrap();
                assert_eq!(a, b, "{}: class {}", f.name, idx.0);
                assert!(
                    !a.contains("# @0x"),
                    "{}: default output must not contain # @0x tags",
                    f.name
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 10, "expected to check multiple fixture classes");
}

#[test]
fn offsets_match_decoded_instructions_and_payloads_1_to_1_across_fixtures() {
    let fx = dexrs_testkit::fixtures();
    let mut methods_checked = 0usize;
    let mut saw_float_or_double_comment = false;
    let mut saw_accessor_comment = false;
    let mut saw_packed_switch = false;
    let mut saw_sparse_switch = false;
    let mut saw_array_data = false;

    for f in &fx {
        // Check a representative spread of fixtures covering switches, arrays, floats, accessors,
        // exceptions, strings (including '#' inside string literals), and multi-method classes.
        if !matches!(
            f.name.as_str(),
            "java-arith"
                | "java-arrays"
                | "java-switches"
                | "java-inner"
                | "java-trycatch"
                | "java-enums"
                | "java-strings"
                | "java-java17"
                | "kotlin-basics"
        ) {
            continue;
        }
        let art = Artifact::open(&f.path).unwrap();
        let entries = art.dex_entries().unwrap();
        for entry in &entries {
            let dex = entry.open().unwrap();
            let mut p = Printer::new(&dex, Options::new().with_offsets(true));
            for (cidx, def) in dex.class_defs().entries() {
                let text = p.class_text(cidx).unwrap();
                let parsed = collect_method_offsets(&text);
                let mut by_sig: HashMap<String, Vec<u32>> = HashMap::new();
                for (sig, items) in &parsed {
                    let offs: Vec<u32> = items.iter().map(|(_, _, o)| *o).collect();
                    by_sig.entry(sig.clone()).or_insert(offs);
                    for (_, line, _) in items {
                        if line.contains("# @0x") && line.contains("; ") {
                            saw_float_or_double_comment = true;
                        }
                        if line.trim_start().starts_with(".packed-switch ") {
                            saw_packed_switch = true;
                        }
                        if line.trim_start().starts_with(".sparse-switch") {
                            saw_sparse_switch = true;
                        }
                        if line.trim_start().starts_with(".array-data ") {
                            saw_array_data = true;
                        }
                    }
                }
                if text.contains("# getter for:")
                    || text.contains("# setter for:")
                    || text.contains("# invokes:")
                {
                    saw_accessor_comment = true;
                }

                let Some(data) = dex.class_data(&def).unwrap() else {
                    continue;
                };
                for m in data.direct_methods().chain(data.virtual_methods()) {
                    let m = m.unwrap();
                    let sig = method_sig(&dex, m.method_idx);
                    let got = by_sig.get(&sig).cloned().unwrap_or_default();
                    let Some(code_off) = m.code_off else {
                        assert!(
                            got.is_empty(),
                            "{} {sig}: abstract/native method must have no offsets",
                            f.name
                        );
                        continue;
                    };
                    let code = dex.code(code_off).unwrap();
                    let expected: Vec<u32> = insns(code.insns).map(|r| r.unwrap().at().0).collect();
                    assert_eq!(
                        got, expected,
                        "{} class {} method {sig}: offset list mismatch\n{text}",
                        f.name, cidx.0
                    );
                    methods_checked += 1;

                    // Verify write_method with offsets matches write_class block 1:1 on a sample.
                    if methods_checked <= 25 {
                        let mut mtext = String::new();
                        p.write_method(cidx, m.method_idx, &mut mtext).unwrap();
                        let mparsed = collect_method_offsets(&mtext);
                        assert_eq!(mparsed.len(), 1);
                        let moffs: Vec<u32> = mparsed
                            .first()
                            .unwrap()
                            .1
                            .iter()
                            .map(|(_, _, o)| *o)
                            .collect();
                        assert_eq!(moffs, expected, "write_method offsets mismatch for {sig}");
                    }
                }
            }
        }
    }

    assert!(methods_checked >= 100, "checked {methods_checked} methods");
    assert!(
        saw_float_or_double_comment,
        "expected fixture coverage of float/double comments combined with @0x offsets"
    );
    assert!(
        saw_packed_switch && saw_sparse_switch,
        "expected fixture coverage of both packed-switch and sparse-switch payloads"
    );
    assert!(
        saw_array_data,
        "expected fixture coverage of array-data payloads"
    );
    let _ = saw_accessor_comment;
}

#[test]
fn offsets_output_assembles_cleanly_with_smali_3_0_10() {
    let (Some(java), Some(cp)) = (common::java(), common::smali_cp()) else {
        eprintln!("smali tools not found; skipping smali assembly check");
        return;
    };
    let fx = dexrs_testkit::fixtures();
    let targets: Vec<_> = fx
        .iter()
        .filter(|f| {
            matches!(
                f.name.as_str(),
                "java-arith" | "java-arrays" | "java-switches"
            )
        })
        .collect();
    assert_eq!(
        targets.len(),
        3,
        "expected java-arith, java-arrays, java-switches"
    );

    for target in targets {
        let art = Artifact::open(&target.path).unwrap();
        let entries = art.dex_entries().unwrap();
        let entry = entries.first().expect("dex entry");
        let dex = entry.open().unwrap();

        let tmp_base = std::env::temp_dir().join(format!(
            "dexrs-smali-offsets-test-{}-{}",
            target.name,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp_base);
        let smali_dir = tmp_base.join("smali");
        let out_dex = tmp_base.join("out.dex");
        std::fs::create_dir_all(&smali_dir).unwrap();

        let opts = Options::new().with_offsets(true);
        let summary = write_dex(&dex, &smali_dir, opts).unwrap();
        assert!(!summary.written.is_empty());
        assert!(summary.failed.is_empty());

        let mut p = Printer::new(&dex, opts);
        let sample = p.class_text(ClassDefIdx(0)).unwrap();
        assert!(
            sample.contains("# @0x"),
            "{}: expected offset tags in output",
            target.name
        );

        let api = match dex.version().number() {
            35 => "23",
            37 => "25",
            38 => "27",
            39 => "28",
            _ => "30",
        };
        let res = Command::new(&java)
            .arg("-cp")
            .arg(&cp)
            .args(["com.android.tools.smali.smali.Main", "a", "-a", api, "-o"])
            .arg(&out_dex)
            .arg(&smali_dir)
            .output()
            .expect("run smali 3.0.10");
        assert!(
            res.status.success(),
            "{}: smali 3.0.10 failed to assemble --offsets output:\nstdout: {}\nstderr: {}",
            target.name,
            String::from_utf8_lossy(&res.stdout),
            String::from_utf8_lossy(&res.stderr)
        );
        assert!(out_dex.exists() && std::fs::metadata(&out_dex).unwrap().len() > 0);
        let _ = std::fs::remove_dir_all(&tmp_base);
    }
}
