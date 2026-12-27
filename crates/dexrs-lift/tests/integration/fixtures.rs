//! Lifts every method of every fixture and verifies it: the Phase 2 acceptance item
//! "`ir::verify()` passes on every method of every fixture", with the timing of each
//! fixture and, in release builds, the 50 ms bound on every method.
//!
//! Every class definition is lifted, the shadowed ones included, so a code item shared
//! by several methods is lifted once per method. Each lifted method must pass
//! `dexrs_ir::verify` and `dexrs_ir::verify_with` against the program's symbols with no
//! exception (every program interns `java.lang.Throwable`, the type of a catch-all's
//! exception), and every instruction and terminator must sit at a Dalvik instruction
//! that lifts to it.
//!
//! Nine methods of the hand-written smali fixtures are bytecode that ART's verifier
//! rejects, written to exercise the disassembler; [`INVALID`] lists them with the
//! reason, and exactly they must fail, with the error and offset given there.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "tests fail by panicking on the inputs they chose and print what they measured"
)]

use super::common;

use std::time::Duration;

use common::Outcome;

/// The bound of `docs/ROADMAP.md` Phase 2: no method takes more than 50 ms to lift.
const PER_METHOD: Duration = Duration::from_millis(50);

/// The fixture methods ART's verifier rejects: fixture, method, error kind and the code
/// unit the error names.
const INVALID: &[(&str, &str, &str, u32)] = &[
    // `goto/32 :pad_start` makes the `fill-array-data` reachable, and it falls through
    // into its own payload ("encountered data table in instruction stream").
    (
        "smali-control",
        "Lfx/smali/control/Control;->farForward(I)I",
        "malformed",
        0x0007,
    ),
    // `add-long v0, p2, p3`: p3 is the high half of the long in p2:p3.
    (
        "smali-opcodes",
        "Lfx/smali/opcodes/Opcodes;->binary(IIJJFFDD)V",
        "width-mismatch",
        0x0016,
    ),
    // `add-long/2addr p2, p3`, the same pair.
    (
        "smali-opcodes",
        "Lfx/smali/opcodes/Opcodes;->binary2addr(IIJJFFDD)V",
        "width-mismatch",
        0x000b,
    ),
    // `cmpl-double v2, p2, p3`: p3 is the high half of the double in p2:p3.
    (
        "smali-opcodes",
        "Lfx/smali/opcodes/Opcodes;->compares(FFDDJJ)I",
        "width-mismatch",
        0x0004,
    ),
    // `neg-float v0, p2`: p2 is the high half of the long in p1:p2; the float is p3.
    (
        "smali-opcodes",
        "Lfx/smali/opcodes/Opcodes;->unary(IJFD)V",
        "width-mismatch",
        0x0004,
    ),
    // `fill-array-data v1, :empty` fills a byte[] from a payload of 4-byte elements
    // ("array-data size mismatch"; ART checks the width of an empty payload too).
    (
        "smali-payloads",
        "Lfx/smali/payloads/Payloads;->fills()V",
        "malformed",
        0x0034,
    ),
    // `add-int/lit16 v15, v14, 0x500`: nothing writes v14.
    (
        "smali-registers",
        "Lfx/smali/registers/Registers;->byteWide()V",
        "undefined-register",
        0x000a,
    ),
    // `add-long/2addr v0, p3`: p3 is the second int; the second long is p4:p5.
    (
        "smali-registers",
        "Lfx/smali/registers/Registers;->oddParams(IJIJ)J",
        "width-mismatch",
        0x0001,
    ),
    // `long-to-int v0, v15` kills the pair v0:v1, which `add-long v15, v15, v0` then reads.
    (
        "smali-registers",
        "Lfx/smali/registers/Registers;->straddle()V",
        "width-mismatch",
        0x001c,
    ),
];

#[test]
fn every_method_of_every_fixture_lifts_and_verifies() {
    let fixtures = dexrs_testkit::require_fixtures();
    let mut total = Outcome::default();
    let mut unexpected = Vec::new();
    for fixture in &fixtures {
        let artifact = common::open(&fixture.path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries);
        let out = common::lift_all(&program);
        println!(
            "{:40} {:5} methods {:7} units {:7} insts {:6} blocks in {:9.3?}",
            fixture.name, out.methods, out.units, out.insts, out.blocks, out.time,
        );
        println!("{:40} {}", "", out.locals);
        let mut failed: Vec<_> = out
            .failed
            .iter()
            .map(|(m, kind, at)| (m.as_str(), *kind, at.map(|a| a.0)))
            .collect();
        failed.sort_unstable();
        let mut want: Vec<_> = INVALID
            .iter()
            .filter(|e| e.0 == fixture.name)
            .map(|e| (e.1, e.2, Some(e.3)))
            .collect();
        want.sort_unstable();
        if failed != want {
            unexpected.push(format!(
                "{}: failed {failed:?}, expected {want:?}",
                fixture.name
            ));
        }
        total.merge(out);
    }
    println!(
        "total: {} fixtures, {} methods, {} lifted, {} units, {} insts, {} blocks, {:.3?}",
        fixtures.len(),
        total.methods,
        total.lifted,
        total.units,
        total.insts,
        total.blocks,
        total.time
    );
    println!("total: {}", total.locals);
    println!(
        "fuel: {} units in all, at most {} for one method ({})",
        total.fuel, total.max_fuel.0, total.max_fuel.1
    );
    for (dt, name, units) in &total.slowest {
        println!("  slow: {dt:9.3?} {units:6} units {name}");
    }
    assert!(
        total.methods > 3000,
        "the fixtures hold thousands of methods"
    );
    assert!(
        total.verify_failures.is_empty(),
        "verifier failures:\n{}",
        total.verify_failures.join("\n")
    );
    assert!(
        total.position_failures.is_empty(),
        "position failures:\n{}",
        total.position_failures.join("\n")
    );
    assert!(
        unexpected.is_empty(),
        "lift errors other than the expected ones:\n{}\n{}",
        unexpected.join("\n"),
        total.error_summary()
    );
    assert_eq!(total.lifted + INVALID.len(), total.methods);
    if !cfg!(debug_assertions) {
        if let Some((dt, name, _)) = total.slowest.first() {
            assert!(*dt <= PER_METHOD, "{name} took {dt:?} to lift");
        }
    }
}
