//! Real applications, named by `DEXRS_APKS` and run by
//! `scripts/check.sh --apk`: `info` reports every application, with the
//! best of three timings printed against the 100 ms budget for the 9 MB
//! application, and `dump` prints every item of every DEX entry without
//! one it cannot read.

// Tests assert on inputs they read themselves; unwrap and panic are the intended failure mode
// here, and the timings are printed on purpose.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout
)]

use std::io::{self, Write};
use std::time::{Duration, Instant};

use dexrs::commands::{DumpOptions, InfoOptions, dump, info};
use dexrs_testkit::real_apks;

/// A sink that counts what is written to it.
#[derive(Default)]
struct Counter {
    bytes: u64,
    lines: u64,
}

impl Write for Counter {
    // The `bytecount` crate this lint suggests is not on the dependency allowlist.
    #[allow(clippy::naive_bytecount)]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.bytes += buf.len() as u64;
        self.lines += buf.iter().filter(|&&b| b == b'\n').count() as u64;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

#[test]
#[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
fn apk_info_timing() {
    let apks = real_apks();
    assert!(!apks.is_empty(), "DEXRS_APKS names no application");
    for path in apks {
        let mut best = Duration::MAX;
        let mut best_elapsed = Duration::MAX;
        let mut report = String::new();
        for _ in 0..3 {
            let mut out = Vec::new();
            let start = Instant::now();
            let summary = info(&InfoOptions::new(&path), &mut out)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let wall = start.elapsed();
            assert!(!summary.entries.is_empty(), "{}", path.display());
            assert!(
                summary.faults.is_empty(),
                "{}: {:?}",
                path.display(),
                summary.faults
            );
            for entry in &summary.entries {
                assert_eq!(
                    (entry.code.decode_errors, entry.code.unreadable),
                    (0, 0),
                    "{}: {}",
                    path.display(),
                    entry.label
                );
                assert!(entry.verify.is_ok(), "{}: {}", path.display(), entry.label);
                assert!(entry.checksum_ok, "{}: {}", path.display(), entry.label);
            }
            best = best.min(wall);
            best_elapsed = best_elapsed.min(summary.elapsed);
            report = String::from_utf8(out).unwrap();
        }
        print!("{report}");
        println!(
            "{}: info best of 3: {:.2} ms (the command's own clock {:.2} ms)",
            path.display(),
            ms(best),
            ms(best_elapsed)
        );
    }
}

#[test]
#[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
fn apk_dump_every_entry() {
    let apks = real_apks();
    assert!(!apks.is_empty(), "DEXRS_APKS names no application");
    for path in apks {
        let mut sink = Counter::default();
        let start = Instant::now();
        let summary = dump(&DumpOptions::new(&path), &mut sink)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let wall = start.elapsed();
        assert_eq!(summary.errors, 0, "{}", path.display());
        assert_eq!(summary.invalid, 0, "{}", path.display());
        assert!(
            summary.faults.is_empty(),
            "{}: {:?}",
            path.display(),
            summary.faults
        );
        println!(
            "{}: dump of {} DEX entries, {} classes, {} methods with code, {} instructions: \
             {} lines, {} bytes in {:.0} ms",
            path.display(),
            summary.entries,
            summary.classes,
            summary.methods_with_code,
            summary.insns,
            sink.lines,
            sink.bytes,
            ms(wall)
        );
    }
}
