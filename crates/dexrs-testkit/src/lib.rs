//! Shared test support.
//!
//! Enumerates the fixtures under `fixtures/dex`, locates reference output
//! under `fixtures/ref`, and exposes the real applications named by the
//! `DEXRS_APKS` environment variable for the env-gated integration tests.
//! Every crate iterates the same fixture set through this crate.

#![forbid(unsafe_code)]
// Test support: a missing or unreadable fixture is a test failure, so panicking with a clear
// message is the intended behaviour here.
#![allow(clippy::panic)]

use std::path::{Path, PathBuf};

/// Absolute path of the workspace root (the directory holding `Cargo.toml`).
pub fn workspace_root() -> PathBuf {
    // CARGO_MANIFEST_DIR is crates/dexrs-testkit at compile time of this crate.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// Directory holding the built fixture DEX files.
pub fn fixtures_dir() -> PathBuf {
    workspace_root().join("fixtures").join("dex")
}

/// Directory holding reference output (`dexdump`, `baksmali`) for fixtures.
pub fn refs_dir() -> PathBuf {
    workspace_root().join("fixtures").join("ref")
}

/// One built fixture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fixture {
    /// File stem, e.g. `java-arith` or `java-arith.release`.
    pub name: String,
    /// Path of the `.dex` or `.apk` file.
    pub path: PathBuf,
}

impl Fixture {
    /// Reads the fixture bytes.
    pub fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.path).unwrap_or_else(|e| panic!("read {}: {e}", self.path.display()))
    }

    /// Path of the `dexdump -d -f` reference output, if recorded.
    pub fn dexdump_ref(&self) -> Option<PathBuf> {
        let p = refs_dir().join(format!("{}.dexdump.txt", self.name));
        p.is_file().then_some(p)
    }

    /// Directory of the `baksmali` reference output, if recorded.
    pub fn baksmali_ref(&self) -> Option<PathBuf> {
        let p = refs_dir().join(format!("{}.baksmali", self.name));
        p.is_dir().then_some(p)
    }
}

/// Every fixture under `fixtures/dex`, sorted by name. Empty if the fixtures
/// have not been built; tests that need them should call
/// [`require_fixtures`] instead so the failure is explicit.
pub fn fixtures() -> Vec<Fixture> {
    let dir = fixtures_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<Fixture> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("dex" | "apk")))
        .map(|path| Fixture {
            name: path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string(),
            path,
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Like [`fixtures`] but panics with a clear message when none are built.
pub fn require_fixtures() -> Vec<Fixture> {
    let f = fixtures();
    assert!(
        !f.is_empty(),
        "no fixtures under {}; run scripts/build-fixtures.sh",
        fixtures_dir().display()
    );
    f
}

/// Fixtures whose name ends with `.dex` only (no APKs).
pub fn dex_fixtures() -> Vec<Fixture> {
    fixtures()
        .into_iter()
        .filter(|f| f.path.extension().is_some_and(|e| e == "dex"))
        .collect()
}

/// Real applications named by `DEXRS_APKS` (colon separated), for tests
/// marked `#[ignore]` and run by `scripts/check.sh --apk`.
pub fn real_apks() -> Vec<PathBuf> {
    std::env::var("DEXRS_APKS")
        .map(|v| {
            v.split(':')
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_root_has_manifest() {
        assert!(workspace_root().join("Cargo.toml").is_file());
    }
}
