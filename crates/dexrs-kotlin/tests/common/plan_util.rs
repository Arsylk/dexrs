//! Shared helpers for Kotlin plan, runtime-map, census and APK integration tests.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use dexrs_container::Artifact;
use dexrs_idioms::{Plan, PlanParts, UnitParts};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{ClassId, MethodId, Program, Role};

/// Opens `path` through `dexrs-container`, builds a `Program` with `xrefs`, and invokes `f`.
pub fn with_program<R>(path: &Path, f: impl FnOnce(&Program<'_>) -> R) -> R {
    let artifact = Artifact::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let entries = artifact
        .dex_entries()
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut program = Program::new();
    for entry in &entries {
        let dex = entry
            .open()
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        program
            .add_dex(&entry.to_string(), dex, Role::Primary)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    }
    program
        .finish()
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    program.build_xrefs();
    f(&program)
}

/// Default `lift_other` callback using `dexrs_lift::lift_method` under a per-method fuel cap.
pub fn lift_method(program: &Program<'_>, m: MethodId) -> Option<MethodIr> {
    let mut fuel = Fuel::new(2_000_000);
    dexrs_lift::lift_method(program, m, &mut fuel).ok()
}

/// Groups classes into top-level units for testing `languages()` and `census()`: any class
/// whose descriptor `La/b/Outer$...;` has a defined `La/b/Outer;` joins that top-level class's
/// unit; otherwise it is its own unit.
pub fn build_units(program: &Program<'_>) -> Plan {
    let symbols = program.symbols();
    let mut top_of: BTreeMap<ClassId, ClassId> = BTreeMap::new();
    for class in program.classes() {
        let desc = symbols.type_desc(class.ty);
        let top = find_top_class(program, desc).unwrap_or(class.id);
        top_of.insert(class.id, top);
    }
    let mut by_top: BTreeMap<ClassId, Vec<ClassId>> = BTreeMap::new();
    for (cid, top) in top_of {
        by_top.entry(top).or_default().push(cid);
    }
    let units: Vec<UnitParts> = by_top
        .into_iter()
        .map(|(top, classes)| UnitParts { top, classes })
        .collect();
    Plan::new(
        program,
        PlanParts {
            units,
            ..PlanParts::default()
        },
    )
    .expect("Plan::new")
}

fn find_top_class(program: &Program<'_>, desc: &str) -> Option<ClassId> {
    let stem = desc.strip_suffix(';')?;
    let mut cur = stem;
    let mut best = None;
    while let Some(idx) = cur.rfind('$') {
        cur = &cur[..idx];
        let cand = format!("{cur};");
        if let Some(cid) = program
            .symbols()
            .lookup_type(&cand)
            .and_then(|t| program.class_id(t))
        {
            best = Some(cid);
        }
    }
    best
}

/// Locates `kotlin-stdlib` on this machine, if installed.
pub fn kotlin_stdlib_jar() -> Option<PathBuf> {
    let candidates = [
        "/opt/github/jadx/jadx-cli/build/install/jadx/lib/kotlin-stdlib-2.4.21.jar",
        "/usr/share/kotlin/lib/kotlin-stdlib.jar",
    ];
    candidates.iter().map(PathBuf::from).find(|p| p.is_file())
}

/// Locates `kotlinx-coroutines-core-jvm` 1.10.2 on this machine, if installed.
pub fn coroutines_jar() -> Option<PathBuf> {
    let candidates = [
        "/opt/github/jadx/jadx-cli/build/install/jadx/lib/kotlinx-coroutines-core-jvm-1.10.2.jar",
        "/usr/share/kotlin/lib/kotlinx-coroutines-core-jvm.jar",
    ];
    candidates.iter().map(PathBuf::from).find(|p| p.is_file())
}

/// Returns the fixtures root directory (`<repo>/fixtures`).
pub fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .parent()
        .expect("repo root")
        .join("fixtures")
}
