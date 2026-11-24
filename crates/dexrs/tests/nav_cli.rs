//! CLI integration tests for N1 flags (`export --nav`, `export --progress=json`,
//! `disasm --offsets`), default neutrality against the K01 base binary, plugin determinism
//! (`smart-naming` + `string-decrypt`), and cross-checking against `dexrs.nvim`'s Go indexer.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    reason = "test assertions and output"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use dexrs_container::Artifact;
use dexrs_decompile::{NAV_FILE, REPORT_FILE};
use dexrs_testkit::{JsonValue, ScratchDir};

const BASE_CLI: &str = "/opt/github/dex-rs/target-shared/k1-base/dexrs";
const NVIM_INDEXER_DIR: &str = "/opt/github/dexrs.nvim/indexer";

fn fixture(name: &str) -> PathBuf {
    dexrs_testkit::fixtures_dir().join(name)
}

struct RunOut {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run_bin(bin: &Path, args: &[&str]) -> RunOut {
    let out = Command::new(bin).args(args).output().unwrap();
    RunOut {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    }
}

fn dexrs(args: &[&str]) -> RunOut {
    run_bin(Path::new(env!("CARGO_BIN_EXE_dexrs")), args)
}

/// Every file under `dir` except `report.json`, mapped by relative path to bytes.
fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let rel = p.strip_prefix(dir).unwrap().to_path_buf();
                if rel != Path::new(REPORT_FILE) {
                    out.insert(rel, std::fs::read(&p).unwrap());
                }
            }
        }
    }
    out
}

/// Strips the `timings` object from `report.json` so two runs can be compared deterministically.
fn report_without_timings(dir: &Path) -> String {
    let raw = std::fs::read_to_string(dir.join(REPORT_FILE)).unwrap();
    let v = JsonValue::parse(&raw).unwrap();
    let JsonValue::Object(entries) = v else {
        panic!("report.json is not a JSON object");
    };
    let filtered: Vec<(String, JsonValue)> = entries
        .into_iter()
        .filter(|(k, _)| k != "timings")
        .collect();
    JsonValue::Object(filtered).to_json()
}

#[test]
fn default_export_and_disasm_are_byte_identical_to_base() {
    let base = Path::new(BASE_CLI);
    if !base.exists() {
        println!("skipping base binary comparison: {BASE_CLI} not present");
        return;
    }
    let scratch = ScratchDir::new("dexrs-n1-neutral");
    for (fx, extra) in [
        ("java-generics.dex", &[][..]),
        ("java-inner.dex", &[][..]),
        ("kotlin-classes.dex", &["--target", "kotlin"][..]),
    ] {
        let fx_path = fixture(fx);
        let fx_s = fx_path.to_str().unwrap();
        let dir_base = scratch.join(format!("{fx}.base"));
        let dir_new = scratch.join(format!("{fx}.new"));
        let mut args_base = vec!["export", "--threads", "3", "-o", dir_base.to_str().unwrap()];
        args_base.extend_from_slice(extra);
        args_base.push(fx_s);
        let mut args_new = vec!["export", "--threads", "3", "-o", dir_new.to_str().unwrap()];
        args_new.extend_from_slice(extra);
        args_new.push(fx_s);

        let r_base = run_bin(base, &args_base);
        let r_new = dexrs(&args_new);
        assert_eq!(r_base.code, 0, "{fx} base: {}", r_base.stderr);
        assert_eq!(r_new.code, 0, "{fx} new: {}", r_new.stderr);
        assert!(
            r_new.stderr.is_empty(),
            "{fx} unexpected stderr: {}",
            r_new.stderr
        );
        assert!(
            !dir_new.join(NAV_FILE).exists(),
            "{fx}: nav.jsonl must not be created without --nav"
        );
        assert_eq!(
            tree(&dir_base),
            tree(&dir_new),
            "{fx}: exported files differ from K01 base without --nav"
        );
        assert_eq!(
            report_without_timings(&dir_base),
            report_without_timings(&dir_new),
            "{fx}: report.json (sans timings) differs from K01 base without --nav"
        );
    }

    // Disasm without --offsets must be byte-identical to base.
    for fx in ["java-arith.dex", "java-switches.dex", "java-arrays.dex"] {
        let fx_path = fixture(fx);
        let fx_s = fx_path.to_str().unwrap();
        let r_base = run_bin(base, &["disasm", fx_s]);
        let r_new = dexrs(&["disasm", fx_s]);
        assert_eq!(r_base.code, 0, "{fx} base: {}", r_base.stderr);
        assert_eq!(r_new.code, 0, "{fx} new: {}", r_new.stderr);
        assert_eq!(
            r_base.stdout, r_new.stdout,
            "{fx}: disasm without --offsets differs from K01 base"
        );
    }
}

#[test]
fn export_progress_json_emits_valid_stderr_and_keeps_files_unchanged() {
    let scratch = ScratchDir::new("dexrs-n1-progress");
    let fx_path = fixture("java-inner.dex");
    let fx_s = fx_path.to_str().unwrap();
    let dir_plain = scratch.join("plain");
    let dir_prog = scratch.join("prog");

    let r1 = dexrs(&[
        "export",
        "--threads",
        "3",
        "-o",
        dir_plain.to_str().unwrap(),
        fx_s,
    ]);
    assert_eq!(r1.code, 0, "{}", r1.stderr);
    assert!(r1.stderr.is_empty(), "unexpected stderr: {}", r1.stderr);

    let r2 = dexrs(&[
        "export",
        "--threads",
        "3",
        "--progress=json",
        "-o",
        dir_prog.to_str().unwrap(),
        fx_s,
    ]);
    assert_eq!(r2.code, 0, "{}", r2.stderr);
    assert_eq!(
        tree(&dir_plain),
        tree(&dir_prog),
        "--progress=json changed exported files"
    );
    assert_eq!(
        report_without_timings(&dir_plain),
        report_without_timings(&dir_prog)
    );
    // Stdout format should still match (only the out_dir path differs).
    assert!(
        r2.stdout.starts_with("exported ") && r2.stdout.contains("report: "),
        "stdout: {}",
        r2.stdout
    );
    assert!(
        !r2.stdout.contains("\"phase\""),
        "progress JSON leaked into stdout: {}",
        r2.stdout
    );

    let lines: Vec<&str> = r2.stderr.lines().collect();
    assert!(
        lines.len() >= 3,
        "expected plan + export progress lines, got: {lines:?}"
    );
    let mut saw_plan = false;
    let mut saw_export_start = false;
    let mut saw_export_end = false;
    for l in &lines {
        let v =
            JsonValue::parse(l).unwrap_or_else(|e| panic!("invalid JSON progress line {l:?}: {e}"));
        let phase = v.get("phase").and_then(JsonValue::as_string).unwrap();
        let done = v.get("done").and_then(JsonValue::as_i64).unwrap();
        let total = v.get("total").and_then(JsonValue::as_i64).unwrap();
        assert!(done >= 0 && total >= 0 && done <= total, "bad counts: {l}");
        match phase.as_str() {
            "plan" => saw_plan = true,
            "export" => {
                if done == 0 {
                    saw_export_start = true;
                }
                if total > 0 && done == total {
                    saw_export_end = true;
                }
            }
            other => panic!("unexpected progress phase {other:?}"),
        }
    }
    assert!(saw_plan, "missing plan progress line: {lines:?}");
    assert!(saw_export_start, "missing export start line: {lines:?}");
    assert!(saw_export_end, "missing export completion line: {lines:?}");
}

#[cfg(all(feature = "smart-naming", feature = "string-decrypt"))]
#[test]
fn export_nav_with_plugins_determinism_renames_and_folds() {
    let scratch = ScratchDir::new("dexrs-n1-plugins");

    // 1. smart-naming + --rename-short: 1 vs 16 threads, renames populated, sha256 exact.
    {
        let fx_path = fixture("java-naming.dex");
        let sha = Artifact::open(&fx_path).unwrap().sha256_hex();
        let fx_s = fx_path.to_str().unwrap();
        let d1 = scratch.join("naming.1");
        let d16 = scratch.join("naming.16");
        for (threads, dir) in [("1", &d1), ("16", &d16)] {
            let r = dexrs(&[
                "export",
                "--nav",
                "--rename-short",
                "--plugins",
                "smart-naming",
                "--threads",
                threads,
                "-o",
                dir.to_str().unwrap(),
                fx_s,
            ]);
            assert_eq!(r.code, 0, "smart-naming {threads}: {}", r.stderr);
        }
        assert_eq!(
            tree(&d1),
            tree(&d16),
            "smart-naming --nav differs between 1 and 16 threads"
        );
        let nav = std::fs::read_to_string(d1.join(NAV_FILE)).unwrap();
        let header = JsonValue::parse(nav.lines().next().unwrap()).unwrap();
        assert_eq!(
            header
                .get("input_sha256")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some(sha.as_str())
        );
        let mut total_renames = 0usize;
        for line in nav.lines().skip(1) {
            let v = JsonValue::parse(line).unwrap();
            if v.get("kind").and_then(JsonValue::as_string).as_deref() == Some("unit") {
                total_renames += v.get("renames").unwrap().items().len();
            }
        }
        assert!(
            total_renames > 0,
            "expected smart-naming + --rename-short to produce renames in nav.jsonl"
        );
    }

    // 2. string-decrypt: 1 vs 16 threads, folds populated with both UTF-16 ranges and null
    //    ranges (for removed/dead instructions).
    {
        let fx_path = fixture("deobf-overhaul.dex");
        let fx_s = fx_path.to_str().unwrap();
        let d1 = scratch.join("deobf.1");
        let d16 = scratch.join("deobf.16");
        for (threads, dir) in [("1", &d1), ("16", &d16)] {
            let r = dexrs(&[
                "export",
                "--nav",
                "--plugins",
                "string-decrypt",
                "--no-jdk-helper",
                "--threads",
                threads,
                "-o",
                dir.to_str().unwrap(),
                fx_s,
            ]);
            assert_eq!(r.code, 0, "string-decrypt {threads}: {}", r.stderr);
        }
        assert_eq!(
            tree(&d1),
            tree(&d16),
            "string-decrypt --nav differs between 1 and 16 threads"
        );
        let nav = std::fs::read_to_string(d1.join(NAV_FILE)).unwrap();
        let mut total_folds = 0usize;
        let mut ranged_folds = 0usize;
        for line in nav.lines().skip(1) {
            let v = JsonValue::parse(line).unwrap();
            if v.get("kind").and_then(JsonValue::as_string).as_deref() == Some("unit") {
                let path = v.get("path").unwrap().as_string().unwrap();
                let src = std::fs::read_to_string(d1.join(&path)).unwrap();
                let u16s: Vec<u16> = src.encode_utf16().collect();
                for f in v.get("folds").unwrap().items() {
                    total_folds += 1;
                    assert!(f.get("fold").is_some());
                    if let (Some(s), Some(e)) = (
                        f.get("start").and_then(JsonValue::as_i64),
                        f.get("end").and_then(JsonValue::as_i64),
                    ) {
                        let s = usize::try_from(s).unwrap();
                        let e = usize::try_from(e).unwrap();
                        assert!(s < e && e <= u16s.len());
                        let text = String::from_utf16(&u16s[s..e]).unwrap();
                        assert!(!text.is_empty());
                        ranged_folds += 1;
                    }
                }
            }
        }
        assert!(
            total_folds > 0 && ranged_folds > 0,
            "expected string-decrypt folds with UTF-16 ranges in nav.jsonl (total={total_folds}, ranged={ranged_folds})"
        );
    }

    // 3. Kotlin + smart-naming: 1 vs 16 threads determinism.
    {
        let fx_path = fixture("kotlin-classes.dex");
        let fx_s = fx_path.to_str().unwrap();
        let d1 = scratch.join("kt.1");
        let d16 = scratch.join("kt.16");
        for (threads, dir) in [("1", &d1), ("16", &d16)] {
            let r = dexrs(&[
                "export",
                "--target",
                "kotlin",
                "--nav",
                "--plugins",
                "smart-naming",
                "--threads",
                threads,
                "-o",
                dir.to_str().unwrap(),
                fx_s,
            ]);
            assert_eq!(r.code, 0, "kotlin smart-naming {threads}: {}", r.stderr);
        }
        assert_eq!(
            tree(&d1),
            tree(&d16),
            "kotlin --nav + smart-naming differs between 1 and 16 threads"
        );
    }
}

#[test]
fn disasm_offsets_tags_every_instruction_and_payload_1_to_1() {
    for fx in ["java-arith.dex", "java-switches.dex", "java-arrays.dex"] {
        let fx_path = fixture(fx);
        let artifact = Artifact::open(&fx_path).unwrap();
        let entries = artifact.dex_entries().unwrap();
        let dex = entries[0].open().unwrap();

        // Collect expected code-unit offsets per (class_desc, method_name, proto_desc) directly
        // from dexrs_insn::insns(&code) (instructions + payloads).
        let mut expected: BTreeMap<(String, String), Vec<u32>> = BTreeMap::new();
        for cdef in &dex.class_defs() {
            let cdesc = dex.type_desc(cdef.class).unwrap().decode().unwrap();
            let Some(data) = dex.class_data(&cdef).unwrap() else {
                continue;
            };
            for m in data.methods() {
                let m = m.unwrap();
                let Some(code_off) = m.code_off else {
                    continue;
                };
                let code = dex.code(code_off).unwrap();
                let mi = dex.method(m.method_idx).unwrap();
                let mname = dex.string(mi.name).unwrap().decode().unwrap();
                let proto = dex.proto(mi.proto).unwrap();
                let mut sig = format!("{mname}(");
                for t in &proto.params {
                    sig.push_str(&dex.type_desc(t).unwrap().decode().unwrap());
                }
                sig.push(')');
                sig.push_str(&dex.type_desc(proto.return_type).unwrap().decode().unwrap());
                let offsets: Vec<u32> = dexrs_insn::insns(code.insns)
                    .map(|r| r.unwrap().at().0)
                    .collect();
                expected.entry((cdesc.clone(), sig)).or_insert(offsets);
            }
        }

        let r = dexrs(&["disasm", "--offsets", fx_path.to_str().unwrap()]);
        assert_eq!(r.code, 0, "{fx}: {}", r.stderr);

        // Parse smali output and extract every `@0x<hex>` tag per method.
        let mut cur_class = String::new();
        let mut cur_sig: Option<String> = None;
        let mut found: BTreeMap<(String, String), Vec<u32>> = BTreeMap::new();
        for line in r.stdout.lines() {
            if let Some(rest) = line.strip_prefix(".class ") {
                cur_class = rest.split_whitespace().last().unwrap_or("").to_owned();
            } else if let Some(rest) = line.strip_prefix(".method ") {
                let sig = rest.split_whitespace().last().unwrap_or("").to_owned();
                cur_sig = Some(sig);
            } else if line.starts_with(".end method") {
                cur_sig = None;
            } else if let Some(sig) = &cur_sig {
                if let Some(idx) = line.find("# @0x") {
                    let hex_part = &line[idx + 5..];
                    let end = hex_part
                        .find(|c: char| !c.is_ascii_hexdigit())
                        .unwrap_or(hex_part.len());
                    assert!(end > 0, "{fx}: malformed offset tag on line: {line}");
                    let val = u32::from_str_radix(&hex_part[..end], 16).unwrap();
                    found
                        .entry((cur_class.clone(), sig.clone()))
                        .or_default()
                        .push(val);
                }
            }
        }

        assert!(!expected.is_empty(), "{fx}: no methods with code");
        for (key, exp_offsets) in &expected {
            let got = found.get(key).map_or(&[][..], Vec::as_slice);
            assert_eq!(
                got,
                exp_offsets.as_slice(),
                "{fx} {key:?}: --offsets tags do not match instruction+payload offsets 1:1"
            );
        }
    }
}

#[test]
fn cross_check_nav_jsonl_against_dexrs_nvim_indexer() {
    let indexer_dir = Path::new(NVIM_INDEXER_DIR);
    if !indexer_dir.join("go.mod").exists() {
        println!("skipping dexrs.nvim cross-check: {NVIM_INDEXER_DIR} not present");
        return;
    }
    let go_ok = Command::new("go")
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !go_ok {
        println!("skipping dexrs.nvim cross-check: `go` not on PATH");
        return;
    }

    let scratch = ScratchDir::new("dexrs-n1-nvim-xcheck");
    // Build dexrs-nav once into scratch so we don't write inside /opt/github/dexrs.nvim.
    let nav_bin = scratch.join("dexrs-nav");
    let build = Command::new("go")
        .args(["build", "-o", nav_bin.to_str().unwrap(), "./cmd/dexrs-nav"])
        .current_dir(indexer_dir)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "failed to build dexrs-nav: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    for fx in ["java-generics.dex", "java-inner.dex", "java-enums.dex"] {
        let fx_path = fixture(fx);
        let export_dir = scratch.join(format!("{fx}.export"));
        let r = dexrs(&[
            "export",
            "--nav",
            "--threads",
            "3",
            "-o",
            export_dir.to_str().unwrap(),
            fx_path.to_str().unwrap(),
        ]);
        assert_eq!(r.code, 0, "{fx}: {}", r.stderr);

        // 1. Run `dexrs-nav index` and `dexrs-nav check -exprs`.
        let idx = Command::new(&nav_bin)
            .args([
                "index",
                "-export",
                export_dir.to_str().unwrap(),
                "-input",
                fx_path.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(
            idx.status.success(),
            "{fx} dexrs-nav index failed: {}",
            String::from_utf8_lossy(&idx.stderr)
        );
        let chk = Command::new(&nav_bin)
            .args([
                "check",
                "-export",
                export_dir.to_str().unwrap(),
                "-input",
                fx_path.to_str().unwrap(),
                "-exprs",
            ])
            .output()
            .unwrap();
        assert!(
            chk.status.success(),
            "{fx} dexrs-nav check failed: {}",
            String::from_utf8_lossy(&chk.stderr)
        );

        // 2. Parse nav.jsonl into descriptor maps and per-file (target_desc -> set of kinds).
        let raw_nav = std::fs::read_to_string(export_dir.join(NAV_FILE)).unwrap();
        let mut class_desc: BTreeMap<u32, String> = BTreeMap::new();
        let mut type_desc: BTreeMap<u32, String> = BTreeMap::new();
        let mut field_desc: BTreeMap<u32, String> = BTreeMap::new();
        let mut method_desc: BTreeMap<u32, String> = BTreeMap::new();
        // Per relative file -> set of referenced descriptor strings in nav.jsonl.
        let mut nav_file_targets: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut declared_methods: Vec<u32> = Vec::new();
        let mut declared_fields: Vec<u32> = Vec::new();
        for line in raw_nav.lines().skip(1) {
            let v = JsonValue::parse(line).unwrap();
            match v.get("kind").unwrap().as_string().unwrap().as_str() {
                "class_id" => {
                    let id = u32::try_from(v.get("id").unwrap().as_i64().unwrap()).unwrap();
                    class_desc.insert(id, v.get("desc").unwrap().as_string().unwrap());
                }
                "type_id" => {
                    let id = u32::try_from(v.get("id").unwrap().as_i64().unwrap()).unwrap();
                    type_desc.insert(id, v.get("desc").unwrap().as_string().unwrap());
                }
                "field_id" => {
                    let id = u32::try_from(v.get("id").unwrap().as_i64().unwrap()).unwrap();
                    let d = format!(
                        "{}->{}:{}",
                        v.get("owner").unwrap().as_string().unwrap(),
                        v.get("name").unwrap().as_string().unwrap(),
                        v.get("desc").unwrap().as_string().unwrap()
                    );
                    field_desc.insert(id, d);
                }
                "method_id" => {
                    let id = u32::try_from(v.get("id").unwrap().as_i64().unwrap()).unwrap();
                    let d = format!(
                        "{}->{}{}",
                        v.get("owner").unwrap().as_string().unwrap(),
                        v.get("name").unwrap().as_string().unwrap(),
                        v.get("desc").unwrap().as_string().unwrap()
                    );
                    method_desc.insert(id, d);
                }
                "unit" => {
                    let path = v.get("path").unwrap().as_string().unwrap();
                    let entry = nav_file_targets.entry(path).or_default();
                    for r in v.get("refs").unwrap().items() {
                        let k = r.get("k").unwrap().as_string().unwrap();
                        let t = r.get("t").unwrap().as_string().unwrap();
                        let id = u32::try_from(r.get("id").unwrap().as_i64().unwrap()).unwrap();
                        if k == "decl_method" && t == "m" {
                            declared_methods.push(id);
                        } else if k == "decl_field" && t == "f" {
                            declared_fields.push(id);
                        }
                        let desc = match t.as_str() {
                            "c" => class_desc.get(&id).cloned(),
                            "t" => type_desc.get(&id).cloned(),
                            "f" => field_desc.get(&id).cloned(),
                            "m" => method_desc.get(&id).cloned(),
                            _ => None,
                        };
                        if let Some(d) = desc {
                            entry.insert(d);
                        }
                    }
                }
                _ => {}
            }
        }

        // 3. Query `dexrs-nav serve` for references to every declared method and field, and
        //    assert every exact reference site dexrs-nav finds in a source file is present in
        //    nav.jsonl with the same target descriptor!
        let mut child = Command::new(&nav_bin)
            .args([
                "serve",
                "-export",
                export_dir.to_str().unwrap(),
                "-input",
                fx_path.to_str().unwrap(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        // Wait for ready event.
        loop {
            let mut line = String::new();
            let n = reader.read_line(&mut line).unwrap();
            assert!(n > 0, "{fx}: dexrs-nav serve exited before ready");
            let v = JsonValue::parse(line.trim()).unwrap();
            if v.get("event").and_then(JsonValue::as_string).as_deref() == Some("ready") {
                break;
            }
        }

        let mut req_id = 0usize;
        let mut checked_exact_refs = 0usize;
        let abs_root = std::fs::canonicalize(&export_dir).unwrap();
        for (kind, ids) in [("method", &declared_methods), ("field", &declared_fields)] {
            for &id in ids {
                req_id += 1;
                writeln!(
                    stdin,
                    "{{\"id\":{req_id},\"op\":\"references\",\"target\":{{\"kind\":\"{kind}\",\"id\":{id}}}}}"
                )
                .unwrap();
                stdin.flush().unwrap();
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let resp = JsonValue::parse(line.trim()).unwrap();
                assert_eq!(
                    resp.get("ok").and_then(JsonValue::as_bool),
                    Some(true),
                    "{line}"
                );
                let result = resp.get("result").unwrap();
                let target_desc = result
                    .get("target")
                    .and_then(|t| t.get("descriptor"))
                    .and_then(JsonValue::as_string);
                let Some(target_desc) = target_desc else {
                    continue;
                };
                for item in result.get("items").unwrap().items() {
                    let exact = item
                        .get("exact")
                        .and_then(JsonValue::as_bool)
                        .unwrap_or(false);
                    if !exact {
                        continue;
                    }
                    let file_abs = item.get("file").unwrap().as_string().unwrap();
                    let rel = Path::new(&file_abs)
                        .strip_prefix(&abs_root)
                        .unwrap_or_else(|_| Path::new(&file_abs))
                        .to_string_lossy()
                        .replace('\\', "/");
                    // Verify nav.jsonl has this exact target in this file!
                    let targets_in_file = nav_file_targets
                        .get(&rel)
                        .unwrap_or_else(|| panic!("{fx}: nav.jsonl missing file {rel}"));
                    assert!(
                        targets_in_file.contains(&target_desc),
                        "{fx}: dexrs-nav found exact {kind} ref {target_desc} in {rel}, missing from nav.jsonl refs"
                    );
                    checked_exact_refs += 1;
                }
            }
        }
        drop(stdin);
        let status = child.wait().unwrap();
        assert!(
            status.success(),
            "{fx}: dexrs-nav serve exited with {status}"
        );
        assert!(
            checked_exact_refs > 0,
            "{fx}: expected at least one exact reference cross-checked with dexrs-nav"
        );
        println!(
            "{fx}: cross-checked {checked_exact_refs} exact dexrs-nav references against nav.jsonl"
        );
    }
}
