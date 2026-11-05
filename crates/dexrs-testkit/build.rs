//! Fingerprints the sources that decide the bytes of the platform-matched
//! class set (`src/classset.rs`): the `classset` command, the class-set
//! writer of `dexrs-model`, `dexrs-classfile` and `src/classset.rs` itself.
//! The set's cache name carries the fingerprint, so it describes the code
//! compiled into the test binary rather than the files on disk when the
//! test runs, and Cargo rebuilds this crate when any of them changes.

// A build script reports to Cargo on stdout and has no caller to return an error to.
#![allow(clippy::print_stdout, clippy::expect_used)]

use std::path::{Path, PathBuf};

fn fnv1a(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The `.rs` files under `dir`, recursively, sorted.
fn rust_files(dir: &Path, into: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            rust_files(&path, into);
        } else if path.extension().is_some_and(|x| x == "rs") {
            into.push(path);
        }
    }
}

fn main() {
    let manifest =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let crates = manifest.parent().expect("crates directory").to_path_buf();
    let mut files = vec![
        crates.join("dexrs/src/commands/classset.rs"),
        manifest.join("src/classset.rs"),
    ];
    for dir in ["dexrs-model/src/classset", "dexrs-classfile/src"] {
        let dir = crates.join(dir);
        // A directory: Cargo reruns the script when any file under it changes.
        println!("cargo:rerun-if-changed={}", dir.display());
        rust_files(&dir, &mut files);
    }
    let mut hash = 0xcbf2_9ce4_8422_2325;
    for file in &files {
        println!("cargo:rerun-if-changed={}", file.display());
        if let Ok(bytes) = std::fs::read(file) {
            let name = file.strip_prefix(&crates).unwrap_or(file);
            hash = fnv1a(hash, name.to_string_lossy().as_bytes());
            hash = fnv1a(hash, &bytes);
        }
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(
        out.join("classset_sources.rs"),
        format!(
            "/// Fingerprint of the sources that decide the platform set's bytes, taken when\n\
             /// this crate was built (`build.rs`).\n\
             const SOURCES_FINGERPRINT: u64 = 0x{:04x}_{:04x}_{:04x}_{:04x};\n",
            hash >> 48,
            (hash >> 32) & 0xffff,
            (hash >> 16) & 0xffff,
            hash & 0xffff
        ),
    )
    .expect("write the sources fingerprint");
}
