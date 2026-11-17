//! The harness of the facts tests (`tests/facts.rs`, `tests/facts_probes.rs`): smali
//! programs assembled with the jadx distribution's `smali` jar into a fresh directory that
//! is removed afterwards (the tests skip, saying why, without the jar or `java`), programs
//! joined to the embedded framework, the plan's lifter and budgets, and lookups by name.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use dexrs_container::{Artifact, Bytes};
use dexrs_deobf::{EvalFacts, ID, PLUGIN, merge_scans, scan_class};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{ClassId, ClassSet, FieldId, MethodId, Program, Role, TypeId};
use dexrs_plugin::{ClassScan, PluginOptions, StageCx, WireValue};

/// The jadx distribution's library directory, holding `smali-3.0.10.jar`.
pub const JADX_LIB: &str = "/opt/github/jadx/jadx-cli/build/install/jadx/lib";

/// The scan and merge budgets of the plan (`Budgets::deobf_plan`).
pub const PLAN_FUEL: u64 = 500_000_000;

/// A directory under `TMPDIR`, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Option<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let tmp = std::env::var_os("TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let dir = tmp.join(format!(
            "dexrs-deobf-facts-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).ok()?;
        Some(Self(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Assembles the smali files under `src` for API level `api`; the DEX's bytes. `None` (with
/// the reason printed) when the jar or `java` is missing.
pub fn assemble_dir(src: &Path, api: u32) -> Option<Vec<u8>> {
    let lib = std::env::var_os("SMALI_LIB").map_or_else(|| PathBuf::from(JADX_LIB), PathBuf::from);
    if !lib.join("smali-3.0.10.jar").is_file() {
        eprintln!("skipped: no smali-3.0.10.jar in {}", lib.display());
        return None;
    }
    let dir = TempDir::new()?;
    let out = dir.0.join("classes.dex");
    let run = Command::new("java")
        .arg("-cp")
        .arg(format!("{}/*", lib.display()))
        .arg("com.android.tools.smali.smali.Main")
        .args(["a", "--api", &api.to_string(), "-o"])
        .arg(&out)
        .arg(src)
        .output();
    match run {
        Ok(o) if o.status.success() && out.is_file() => std::fs::read(&out).ok(),
        Ok(o) => panic!("smali failed: {}", String::from_utf8_lossy(&o.stderr)),
        Err(e) => {
            eprintln!("skipped: java cannot run: {e}");
            None
        }
    }
}

/// Assembles smali `sources` (file name, text) for API level `api`.
pub fn assemble(sources: &[(String, String)], api: u32) -> Option<Vec<u8>> {
    let dir = TempDir::new()?;
    let src = dir.0.join("src");
    std::fs::create_dir_all(&src).ok()?;
    for (name, text) in sources {
        std::fs::write(src.join(name), text).ok()?;
    }
    assemble_dir(&src, api)
}

/// The assembled smali program of `tests/data/facts`, once per test binary; `None` when it
/// cannot be built.
pub fn smali_dex() -> Option<&'static [u8]> {
    static DEX: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    DEX.get_or_init(|| {
        assemble_dir(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/facts"),
            26,
        )
    })
    .as_deref()
}

/// The embedded framework class set.
pub fn framework() -> &'static ClassSet {
    static SET: OnceLock<ClassSet> = OnceLock::new();
    SET.get_or_init(|| dexrs_decompile::embedded_framework().expect("embedded framework"))
}

/// A fixture DEX file of `fixtures/dex`.
pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/dex")
        .join(name)
}

/// Runs `f` over the program of every DEX entry of `artifact` joined to the framework.
fn with_artifact<R>(artifact: &Artifact, f: impl FnOnce(&Program<'_>) -> R) -> R {
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    f(&program)
}

/// Runs `f` over the program of every DEX entry of `path` joined to the framework.
pub fn with_program<R>(path: &Path, f: impl FnOnce(&Program<'_>) -> R) -> R {
    with_artifact(&Artifact::open(path).expect("open"), f)
}

/// Runs `f` over the program of DEX file `bytes` joined to the framework.
pub fn with_dex<R>(bytes: &[u8], f: impl FnOnce(&Program<'_>) -> R) -> R {
    let artifact =
        Artifact::from_bytes("classes.dex", Bytes::from(bytes.to_vec())).expect("artifact");
    with_artifact(&artifact, f)
}

/// A program the tests run over: a fixture file, or an assembled DEX file in memory.
#[derive(Clone, Debug)]
pub enum Input {
    /// A file.
    Path(PathBuf),
    /// The bytes of a DEX file, named.
    Dex(&'static str, &'static [u8]),
}

impl std::fmt::Display for Input {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Path(p) => write!(f, "{}", p.display()),
            Self::Dex(name, _) => f.write_str(name),
        }
    }
}

/// Runs `f` over the program of `input` joined to the framework.
pub fn with_input<R>(input: &Input, f: impl FnOnce(&Program<'_>) -> R) -> R {
    match input {
        Input::Path(p) => with_program(p, f),
        Input::Dex(_, bytes) => with_dex(bytes, f),
    }
}

/// The fixture `name` and, when it can be assembled, the smali program.
pub fn inputs(fixtures: &[&str]) -> Vec<Input> {
    let mut out: Vec<Input> = fixtures.iter().map(|n| Input::Path(fixture(n))).collect();
    out.extend(smali_dex().map(|d| Input::Dex("tests/data/facts", d)));
    out
}

/// The smali program's facts; `None` when it cannot be assembled.
pub fn with_smali<R>(f: impl FnOnce(&Program<'_>) -> R) -> Option<R> {
    let dex = smali_dex()?;
    Some(with_dex(dex, f))
}

/// The program of smali `sources` assembled for API level `api`; `None` when it cannot be
/// assembled.
pub fn with_sources<R>(
    sources: &[(String, String)],
    api: u32,
    f: impl FnOnce(&Program<'_>) -> R,
) -> Option<R> {
    let dex = assemble(sources, api)?;
    Some(with_dex(&dex, f))
}

/// The plan's lifter: the method's IR on its own lift budget, the cost charged to `fuel`.
pub fn lift(p: &Program<'_>, m: MethodId, fuel: &mut Fuel) -> Option<MethodIr> {
    let mut own = Fuel::new(5_000_000);
    let ir = dexrs_lift::lift_method(p, m, &mut own).ok();
    fuel.consume(5_000_000 - own.remaining()).ok()?;
    ir
}

/// The plugin options with `extra` (`min-sdk` 21 unless `extra` sets it).
pub fn options(extra: &[&str]) -> PluginOptions {
    let mut all: Vec<&str> = extra.to_vec();
    if !extra
        .iter()
        .any(|e| e.starts_with("string-decrypt.min-sdk="))
    {
        all.push("string-decrypt.min-sdk=21");
    }
    PluginOptions::resolve(&[&PLUGIN], &[ID], &all).expect("options")
}

/// The scans of every class with `threads` threads (classes split in contiguous chunks),
/// in `ClassId` order.
pub fn scans(p: &Program<'_>, cx: &StageCx<'_>, threads: usize, budget: u64) -> Vec<ClassScan> {
    let ids: Vec<ClassId> = p.classes().map(|c| c.id).collect();
    let chunk = ids.len().div_ceil(threads.max(1)).max(1);
    std::thread::scope(|sc| {
        let handles: Vec<_> = ids
            .chunks(chunk)
            .map(|ch| {
                sc.spawn(move || {
                    ch.iter()
                        .map(|&c| scan_class(p, c, cx, &mut Fuel::new(budget)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("scan thread"))
            .collect()
    })
}

/// Runs `f` with the stage context of `p` under options `extra`.
pub fn with_cx<R>(p: &Program<'_>, extra: &[&str], f: impl FnOnce(&StageCx<'_>) -> R) -> R {
    let opts = options(extra);
    let l = |m: MethodId, fuel: &mut Fuel| lift(p, m, fuel);
    let cx = StageCx {
        opts: &opts,
        jdk: None,
        pipelines: None,
        lift: &l,
    };
    f(&cx)
}

/// The facts of `p` under options `extra`, scanned on `threads` threads.
pub fn facts_with(p: &Program<'_>, extra: &[&str], threads: usize) -> EvalFacts {
    with_cx(p, extra, |cx| {
        let s = scans(p, cx, threads, PLAN_FUEL);
        merge_scans(p, s, cx, &mut Fuel::new(PLAN_FUEL))
    })
}

/// The facts of `p` under the default options.
pub fn facts(p: &Program<'_>) -> EvalFacts {
    facts_with(p, &[], 2)
}

/// The facts of `p` with a merge budget of `merge`, and the merge fuel it used.
pub fn facts_merged_with(p: &Program<'_>, merge: u64) -> (EvalFacts, u64) {
    with_cx(p, &[], |cx| {
        let s = scans(p, cx, 2, PLAN_FUEL);
        let mut fuel = Fuel::new(merge);
        let f = merge_scans(p, s, cx, &mut fuel);
        (f, merge - fuel.remaining())
    })
}

/// The scan fuel of class `class`.
pub fn scan_fuel(p: &Program<'_>, class: &str) -> u64 {
    let c = p
        .class(ty(p, class))
        .map_or_else(|| panic!("no class {class}"), |c| c.id);
    with_cx(p, &[], |cx| {
        let mut fuel = Fuel::new(PLAN_FUEL);
        let _ = scan_class(p, c, cx, &mut fuel);
        PLAN_FUEL - fuel.remaining()
    })
}

pub fn ty(p: &Program<'_>, desc: &str) -> TypeId {
    p.symbols()
        .lookup_type(desc)
        .unwrap_or_else(|| panic!("no type {desc}"))
}

pub fn field(p: &Program<'_>, class: &str, name: &str, desc: &str) -> FieldId {
    let s = p.symbols();
    let t = ty(p, class);
    let ft = ty(p, desc);
    s.lookup_field(t, name, ft)
        .unwrap_or_else(|| panic!("no field {class}.{name}"))
}

pub fn method(p: &Program<'_>, class: &str, name: &str, desc: &str) -> MethodId {
    let s = p.symbols();
    let t = ty(p, class);
    let proto = s.lookup_proto_desc(desc).expect("proto");
    s.lookup_method(t, name, proto)
        .unwrap_or_else(|| panic!("no method {class}.{name}{desc}"))
}

/// The recorded value of static `class.name`, whatever the site.
pub fn value<'f>(
    f: &'f EvalFacts,
    p: &Program<'_>,
    class: &str,
    name: &str,
    desc: &str,
) -> Option<&'f WireValue> {
    f.static_fact(field(p, class, name, desc)).map(|s| &s.value)
}

/// The recorded instance string of `class.name`.
pub fn instance(f: &EvalFacts, p: &Program<'_>, class: &str, name: &str) -> Option<String> {
    f.instance_string(field(p, class, name, "Ljava/lang/String;"))
        .map(String::from_utf16_lossy)
}

pub fn string(text: &str) -> WireValue {
    WireValue::String(text.encode_utf16().collect::<Vec<_>>().into_boxed_slice())
}

/// Every recorded fact of `low` is one of `full` (fewer facts are sound, other ones are not),
/// and every class `low` knows may run, during its initialisation, every method `full` says
/// it may.
pub fn assert_subset(low: &EvalFacts, full: &EvalFacts, what: &str) {
    for (f, s) in low.statics() {
        assert_eq!(full.static_fact(f), Some(s), "{what}: static {f:?}");
    }
    for (f, t) in low.instance_strings() {
        assert_eq!(full.instance_string(f), Some(t), "{what}: instance {f:?}");
    }
    for (f, k) in low.static_kinds() {
        assert_eq!(full.static_kind(f), Some(k), "{what}: kind of {f:?}");
    }
    for (f, decl, class) in low.singletons() {
        assert_eq!(
            full.singleton_class(f),
            Some(class),
            "{what}: singleton {f:?}"
        );
        assert!(
            full.singletons().any(|(g, d, _)| g == f && d == decl),
            "{what}: singleton {f:?} of {decl:?}"
        );
        for (x, v) in low.frozen_fields(f) {
            assert_eq!(
                full.frozen_field(f, x),
                Some(v),
                "{what}: frozen {f:?}.{x:?}"
            );
        }
    }
    for (t, c) in low.classes() {
        if c.init_pure {
            assert!(full.init_pure(t), "{what}: init-pure {t:?}");
        }
        if let Some(fc) = full.class(t) {
            if !c.during_everything {
                assert!(
                    !fc.during_everything && fc.during.is_subset(&c.during),
                    "{what}: during({t:?}) of the reduced run misses methods of the full one"
                );
            }
        }
    }
}
