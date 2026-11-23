//! `dexrs decompile` and `dexrs export`: argument parsing, one unit or all to the output,
//! an export directory with sources, source maps and `report.json`, the oracle options'
//! list files, the framework choice, and the binary's exit codes.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    reason = "test assertions and output"
)]

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::Command;

use dexrs::cli::{self, Command as Cli};
use dexrs::commands::{
    DecompileArgs, ExportArgs, FrameworkChoice, decompile, export, read_method_list, with_program,
};
use dexrs_testkit::{JsonValue, ScratchDir};

fn fixture(name: &str) -> PathBuf {
    dexrs_testkit::fixtures_dir().join(name)
}

#[test]
fn decompile_and_export_arguments_parse() {
    let Cli::Decompile(d) = cli::parse(["decompile", "a.dex", "--class", "com.x.Y"]).unwrap()
    else {
        panic!("not decompile");
    };
    assert_eq!(d.path, PathBuf::from("a.dex"));
    assert_eq!(d.class.as_deref(), Some("com.x.Y"));
    assert_eq!(d.framework, FrameworkChoice::Embedded);
    let Cli::Decompile(d) = cli::parse(["decompile", "--no-framework", "a.dex"]).unwrap() else {
        panic!("not decompile");
    };
    assert_eq!(d.framework, FrameworkChoice::None);
    let Cli::Export(e) = cli::parse([
        "export",
        "a.apk",
        "-o",
        "out",
        "--threads=4",
        "--framework",
        "f.dxcs",
        "--force-fallback",
        "m.txt",
        "--erase-class",
        "c.txt",
        "--qualify-all",
        "q.txt",
    ])
    .unwrap() else {
        panic!("not export");
    };
    assert_eq!(e.out_dir, PathBuf::from("out"));
    assert_eq!(e.threads, 4);
    assert_eq!(e.framework, FrameworkChoice::File(PathBuf::from("f.dxcs")));
    assert_eq!(e.force_fallback, Some(PathBuf::from("m.txt")));
    assert_eq!(e.erase_class, Some(PathBuf::from("c.txt")));
    assert_eq!(e.qualify_all, Some(PathBuf::from("q.txt")));
    for bad in [
        vec!["export", "a.apk"],
        vec!["export", "-o", "out"],
        vec!["export", "a.apk", "-o", "out", "--threads", "0"],
        vec!["export", "a.apk", "-o", "out", "--threads", "x"],
        vec!["decompile"],
        vec!["decompile", "a.dex", "--framework", "f", "--no-framework"],
        vec!["decompile", "a.dex", "--no-framework=1"],
        vec!["decompile", "a.dex", "--bogus"],
    ] {
        let e = cli::parse(&bad).unwrap_err();
        assert_eq!(e.exit_code(), 2, "{bad:?}: {e}");
    }
    assert!(
        matches!(cli::parse(["decompile", "--help"]).unwrap(), Cli::Help(t) if t.contains("--class"))
    );
    assert!(
        matches!(cli::parse(["export", "-h"]).unwrap(), Cli::Help(t) if t.contains("--qualify-all"))
    );
}

#[test]
fn decompile_writes_one_unit_or_all() {
    let mut args = DecompileArgs::new(fixture("java-arith.dex"));
    args.class = Some("fx.java.arith.Arith".to_owned());
    let mut out = Vec::new();
    let summary = decompile(&args, &mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert_eq!(summary.units, 1);
    assert!(text.starts_with("package fx.java.arith;"), "{text}");
    assert!(text.contains("public class Arith {"));
    assert!(summary.tiers.total() > 0);
    // Every unit, each after its path.
    let mut out = Vec::new();
    let all = decompile(&DecompileArgs::new(fixture("java-inner.dex")), &mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(
        text.starts_with("// fx/java/inner/Inner.java\n"),
        "{}",
        &text[..80]
    );
    assert_eq!(all.units, 1);
    // An unknown class is an error.
    args.class = Some("fx.Nope".to_owned());
    let e = decompile(&args, &mut Vec::new()).unwrap_err();
    assert!(e.to_string().contains("fx.Nope"), "{e}");
}

#[test]
fn every_unit_prints_in_unit_order_as_decompile_unit_prints_it() {
    // Units are decompiled in parallel: the output is still each unit's text in unit order.
    let path = fixture("kotlin-control.dex");
    let mut out = Vec::new();
    let summary = decompile(&DecompileArgs::new(&path), &mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    let expected = with_program(&path, &FrameworkChoice::Embedded, |program| {
        let opts = dexrs_decompile::DecompileOptions::default();
        let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
        let mut s = String::new();
        for id in plan.unit_ids() {
            let u = dexrs_decompile::decompile_unit(
                program,
                &plan,
                id,
                &opts,
                &dexrs_decompile::Hooks::none(),
            )
            .unwrap();
            write!(s, "// {}\n{}\n", u.path, u.text).unwrap();
        }
        Ok(s)
    })
    .unwrap();
    assert!(summary.units > 1, "{}", summary.units);
    assert_eq!(text, expected);
}

#[test]
fn export_writes_sources_maps_and_a_report() {
    let scratch = ScratchDir::new("dexrs-cli-export");
    let dir = scratch.join("out");
    let mut args = ExportArgs::new(fixture("java-enums.dex"), &dir);
    args.threads = 2;
    let mut out = Vec::new();
    let report = export(&args, &mut out).unwrap();
    let summary = String::from_utf8(out).unwrap();
    assert!(summary.starts_with("exported 1 units to"), "{summary}");
    assert!(report.errors.is_empty());
    for u in &report.units {
        assert!(dir.join(&u.path).is_file(), "{}", u.path);
        assert!(dir.join(format!("{}.map", u.path)).is_file());
    }
    let json =
        JsonValue::parse(&std::fs::read_to_string(dir.join("report.json")).unwrap()).unwrap();
    assert!(json.get("tiers").is_some());
    assert!(json.get("timings").is_some());
    assert_eq!(
        json.get("framework")
            .and_then(|f| f.get("label"))
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("android-37.0/android.jar")
    );
    // --force-fallback: a listed method prints at the bytecode tier with the reason.
    let list = scratch.join("force.txt");
    std::fs::write(&list, "# forced\nLfx/java/enums/Enums;->count()I\n\n").unwrap();
    let forced = with_program(&args.path, &FrameworkChoice::None, |p| {
        read_method_list(p, &list)
    })
    .unwrap();
    assert_eq!(forced.len(), 1);
    args.force_fallback = Some(list);
    args.out_dir = scratch.join("forced");
    let report = export(&args, &mut Vec::new()).unwrap();
    let m = report
        .methods()
        .find(|m| m.name == "Lfx/java/enums/Enums;->count()I")
        .unwrap();
    assert_eq!(m.tier.number(), 4);
    assert_eq!(m.reasons, ["forced"]);
    // A list naming no method is refused.
    let bad = scratch.join("bad.txt");
    std::fs::write(&bad, "Lfx/Nope;->m()V\n").unwrap();
    args.force_fallback = Some(bad);
    assert!(export(&args, &mut Vec::new()).is_err());
}

#[test]
fn the_binary_runs_both_commands() {
    let bin = env!("CARGO_BIN_EXE_dexrs");
    let o = Command::new(bin)
        .args([
            "decompile",
            "--no-framework",
            "--class",
            "Lfx/java/loops/Loops;",
        ])
        .arg(fixture("java-loops.dex"))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stdout).contains("class Loops"));
    let scratch = ScratchDir::new("dexrs-cli-bin");
    let o = Command::new(bin)
        .arg("export")
        .arg(fixture("java-loops.dex"))
        .arg("-o")
        .arg(scratch.path())
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(scratch.join("fx/java/loops/Loops.java").is_file());
    let o = Command::new(bin)
        .args(["export", "x.dex"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    let o = Command::new(bin)
        .args(["decompile", "/no/such/file.dex"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
}

#[cfg(feature = "smart-naming")]
#[test]
fn kotlin_export_with_smart_naming_is_deterministic() {
    use std::collections::BTreeMap;

    fn read_tree(dir: &std::path::Path) -> BTreeMap<std::path::PathBuf, Vec<u8>> {
        let mut out = BTreeMap::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.file_name().is_some_and(|n| n != "report.json") {
                    let rel = p.strip_prefix(dir).unwrap().to_path_buf();
                    out.insert(rel, std::fs::read(&p).unwrap());
                }
            }
        }
        out
    }

    let bin = env!("CARGO_BIN_EXE_dexrs");
    let scratch = ScratchDir::new("dexrs-kt-smart-naming-det");
    let fx = fixture("kotlin-classes.dex");
    let mut trees = Vec::new();
    for threads in ["1", "3"] {
        let out = scratch.join(format!("t{threads}"));
        let o = Command::new(bin)
            .args([
                "export",
                "--target",
                "kotlin",
                "--plugins",
                "smart-naming",
                "--threads",
                threads,
                "-o",
            ])
            .arg(&out)
            .arg(&fx)
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "threads={threads}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        trees.push(read_tree(&out));
    }
    assert!(!trees[0].is_empty(), "expected exported files");
    assert_eq!(
        trees[0], trees[1],
        "--target kotlin --plugins smart-naming output differs between 1 and 3 threads"
    );
}
