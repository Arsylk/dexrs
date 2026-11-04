//! Real applications, named by `DEXRS_APKS` and run by
//! `scripts/check.sh --apk`: every DEX entry of every application opens and
//! verifies, in numeric order, with its CRC-32 intact and the same entries
//! read strictly, with sizes and timings printed.

// Tests assert on inputs they read themselves; unwrap and panic are the intended failure mode
// here, and the timings are printed on purpose.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout
)]

use std::time::Instant;

use dexrs_container::{Artifact, ArtifactKind, ZipLimits, classes_dex_number};
use dexrs_testkit::real_apks;

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1e3
}

#[test]
#[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
fn apk_real_applications() {
    let apks = real_apks();
    assert!(!apks.is_empty(), "DEXRS_APKS names no application");
    for path in apks {
        let total = Instant::now();
        let t = Instant::now();
        let artifact = Artifact::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let open_ms = ms(t);
        assert_eq!(artifact.kind(), ArtifactKind::Zip, "{}", path.display());
        let zip = artifact.zip().unwrap();
        let t = Instant::now();
        let listed = zip.entries().count() as u64;
        let list_ms = ms(t);
        assert_eq!(listed, zip.entry_count());
        println!(
            "{}: {} bytes, {}, {} entries; open {open_ms:.2} ms, list {list_ms:.2} ms",
            path.display(),
            artifact.bytes().len(),
            if artifact.is_mapped() {
                "mapped"
            } else {
                "read"
            },
            listed
        );
        let t = Instant::now();
        let entries = artifact
            .dex_entries()
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let extract_ms = ms(t);
        println!(
            "  {} DEX entries extracted in {extract_ms:.2} ms",
            entries.len()
        );
        let mut numbers = Vec::new();
        let mut classes = 0u64;
        for entry in &entries {
            let t = Instant::now();
            let dex = entry
                .open()
                .unwrap_or_else(|e| panic!("{}: {entry}: {e}", path.display()));
            let open_ms = ms(t);
            let t = Instant::now();
            let stats = dex
                .verify()
                .unwrap_or_else(|e| panic!("{}: {entry}: {e}", path.display()));
            let verify_ms = ms(t);
            classes += u64::from(stats.class_defs);
            println!(
                "  {entry}: {} bytes ({}), version {}, {} classes, {} methods; open {open_ms:.3} \
                 ms, verify {verify_ms:.1} ms",
                entry.range().len(),
                if entry.is_borrowed() {
                    "borrowed"
                } else {
                    "inflated"
                },
                dex.version(),
                stats.class_defs,
                stats.methods
            );
            // A published application is well formed: nothing is anomalous about its DEX files.
            assert_eq!(entry.crc_ok(), Some(true), "{}: {entry}", path.display());
            assert_eq!(entry.overlaps(), None, "{}: {entry}", path.display());
            assert!(entry.is_art_loadable(), "{}: {entry}", path.display());
            numbers.push(classes_dex_number(entry.name().as_bytes()).unwrap());
        }
        let t = Instant::now();
        let strict = Artifact::open_with(&path, ZipLimits::DEFAULT.with_strict(true))
            .and_then(|a| a.dex_entries().map(|e| e.len()))
            .unwrap_or_else(|e| panic!("{} read strictly: {e}", path.display()));
        assert_eq!(strict, entries.len(), "{}", path.display());
        println!("  read strictly in {:.2} ms", ms(t));
        let mut sorted = numbers.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            numbers,
            sorted,
            "{}: entries are not in numeric order",
            path.display()
        );
        let t = Instant::now();
        let hash = artifact.sha256_hex();
        let hash_ms = ms(t);
        println!(
            "  sha256 {hash} in {hash_ms:.1} ms; {classes} classes in all; {:.1} ms total",
            ms(total)
        );
    }
}
