//! Shared support for the integration tests: the committed class files, the
//! two oracle corpora (the SDK's `android.jar` and the running JDK's
//! `java.base`), the JDK's `ct.sym`, and the javap oracle in [`javap`].

// Each test binary uses part of this module.
#![allow(dead_code)]

pub mod javap;

use std::path::{Path, PathBuf};

use dexrs_container::{Bytes, ZipArchive};

/// The `android.jar` of the oracle.
pub const ANDROID_JAR: &str = "/opt/android-sdk/platforms/android-37.0/android.jar";

/// One class file and where it came from.
#[derive(Debug, Clone)]
pub struct ClassEntry {
    /// The corpus: `android.jar`, `java.base`, `ct.sym` or `data`.
    pub corpus: &'static str,
    /// The entry name in its archive, or the path under `tests/data`.
    pub name: String,
    /// The class file.
    pub bytes: Vec<u8>,
}

/// The committed class files under `tests/data/classes`, in path order.
pub fn data_classes() -> Vec<ClassEntry> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/classes");
    let mut paths = Vec::new();
    collect(&root, &mut paths);
    paths.sort();
    assert!(!paths.is_empty(), "no class files under {}", root.display());
    paths
        .into_iter()
        .map(|p| ClassEntry {
            corpus: "data",
            name: p
                .strip_prefix(&root)
                .unwrap_or(&p)
                .to_string_lossy()
                .into_owned(),
            bytes: std::fs::read(&p).unwrap(),
        })
        .collect()
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|e| e == "class") {
            out.push(path);
        }
    }
}

/// The JDK whose `javap` is on `PATH`.
#[derive(Debug, Clone)]
pub struct Jdk {
    /// The `javap` executable.
    pub javap: PathBuf,
    /// The JDK home: the directory above `bin`.
    pub home: PathBuf,
}

impl Jdk {
    /// The JDK of the `javap` on `PATH`, or why there is none.
    pub fn find() -> Result<Self, String> {
        let path = std::env::var_os("PATH").ok_or("PATH is not set")?;
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join("javap");
            if candidate.is_file() {
                let javap = candidate.canonicalize().map_err(|e| e.to_string())?;
                let home = javap
                    .parent()
                    .and_then(Path::parent)
                    .ok_or("javap has no JDK home")?
                    .to_path_buf();
                return Ok(Self { javap, home });
            }
        }
        Err("no javap on PATH".into())
    }

    /// `jmods/java.base.jmod` of this JDK.
    pub fn java_base_jmod(&self) -> PathBuf {
        self.home.join("jmods/java.base.jmod")
    }

    /// `lib/ct.sym` of this JDK.
    pub fn ct_sym(&self) -> PathBuf {
        self.home.join("lib/ct.sym")
    }
}

/// The entries of the ZIP archive at `path` whose names `keep` accepts,
/// read with `dexrs-container`. `header` bytes are skipped first: 4 for a
/// `.jmod` file, whose ZIP offsets count from after its `JM` header.
pub fn archive_entries(
    path: &Path,
    header: usize,
    corpus: &'static str,
    keep: impl Fn(&str) -> bool,
) -> Result<Vec<ClassEntry>, String> {
    if !path.is_file() {
        return Err(format!("{} is missing", path.display()));
    }
    let bytes = Bytes::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let data = bytes.as_slice();
    if header == 4 && data.get(..4) != Some(b"JM\x01\x00") {
        return Err(format!("{}: no JM header", path.display()));
    }
    let zip = data
        .get(header..)
        .ok_or_else(|| format!("{}: shorter than its header", path.display()))?;
    let archive = ZipArchive::parse(zip).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = Vec::new();
    for entry in archive.entries() {
        let entry = entry.map_err(|e| format!("{}: {e}", path.display()))?;
        let name = entry.name().into_owned();
        if entry.is_dir() || !keep(&name) {
            continue;
        }
        let data = entry
            .read()
            .map_err(|e| format!("{}: {name}: {e}", path.display()))?;
        out.push(ClassEntry {
            corpus,
            name,
            bytes: data.into_owned(),
        });
    }
    Ok(out)
}

/// Whether the entry name `name` ends in `.{ext}` (entries are named
/// case-sensitively, as the JVM and javac name them).
fn has_extension(name: &str, ext: &str) -> bool {
    Path::new(name).extension().is_some_and(|e| e == ext)
}

/// Every `.class` entry of `android.jar`.
pub fn android_jar() -> Result<Vec<ClassEntry>, String> {
    archive_entries(Path::new(ANDROID_JAR), 0, "android.jar", |n| {
        has_extension(n, "class")
    })
}

/// Every `.class` entry under `classes/` of the JDK's `java.base.jmod`.
pub fn java_base(jdk: &Jdk) -> Result<Vec<ClassEntry>, String> {
    archive_entries(&jdk.java_base_jmod(), 4, "java.base", |n| {
        n.starts_with("classes/") && has_extension(n, "class")
    })
}

/// Every `.sig` entry of the JDK's `ct.sym`.
pub fn ct_sym(jdk: &Jdk) -> Result<Vec<ClassEntry>, String> {
    archive_entries(&jdk.ct_sym(), 0, "ct.sym", |n| has_extension(n, "sig"))
}

/// A deterministic sample of about `n` entries: every k-th.
pub fn stride<T: Clone>(items: &[T], n: usize) -> Vec<T> {
    if items.len() <= n {
        return items.to_vec();
    }
    let step = items.len().div_ceil(n);
    items.iter().step_by(step).cloned().collect()
}
