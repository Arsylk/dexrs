//! The recompilation oracle (`docs/DECOMPILE.md` §13.2): every Java fixture set in every
//! variant is exported with the platform-matched class set and recompiled with javac under
//! the round protocol; the test prints, per set and variant, the methods and classes
//! recompiling over the denominator, the tier counts, the removed units and the
//! diagnostics grouped by javac code.
//!
//! Acceptance: at least 80% of the denominator recompiles in each variant and at least 50%
//! in every set of every variant. The thresholds are met once the idiom passes converge;
//! until then the test prints the numbers and asserts them only with
//! `DEXRS_ORACLE_ASSERT` set. `DEXRS_ORACLE_SETS=a,b` limits the sets, and
//! `DEXRS_ORACLE_TIDY=0` exports without the tidy passes (`docs/DECOMPILE.md` §8.1), as
//! every oracle built on the protocol does.

mod common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::BTreeMap;

    use super::common::{self, oracle};

    #[test]
    #[ignore = "measurement: prints the oracle's numbers and asserts them only with \
                DEXRS_ORACLE_ASSERT; run with --run-ignored (docs/TESTING.md)"]
    fn recompilation() {
        let Some(inputs) = oracle::inputs("recompilation") else {
            return;
        };
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-recompile");
        let mut failures = Vec::new();
        oracle::run_all(&inputs, scratch.path(), |variant, outcomes, _| {
            println!("== variant {} ==", variant.name);
            let (mut ok, mut den) = (0, 0);
            let mut codes: BTreeMap<String, usize> = BTreeMap::new();
            for o in outcomes {
                let (n, d) = o.rate();
                ok += n;
                den += d;
                let classes_ok = o.classes.iter().filter(|c| c.1).count();
                println!(
                    "{:14} methods {:4}/{:4} ({:5.1}%)  classes {:3}/{:3}  tiers {}/{}/{}/{}  \
                     forced {:3}  removed {:2}  rounds {}  export {:.1}s javac {:.1}s{}",
                    o.set,
                    n,
                    d,
                    oracle::pct(n, d),
                    classes_ok,
                    o.classes.len(),
                    o.tiers.expression,
                    o.tiers.statement,
                    o.tiers.listing,
                    o.tiers.bytecode,
                    o.forced.len(),
                    o.removed.len(),
                    o.rounds,
                    o.export_time.as_secs_f64(),
                    o.javac_time.as_secs_f64(),
                    if o.cached { " (cached)" } else { "" },
                );
                for (unit, why) in &o.removed {
                    println!("    removed {unit}: {why}");
                }
                for (caller, msg, callee) in &o.unreported {
                    println!("    unreported exception in {caller}: {msg}; callee {callee}");
                }
                for (c, n) in &o.codes {
                    *codes.entry(c.clone()).or_default() += n;
                }
                if oracle::pct(n, d) < 50.0 {
                    failures.push(format!(
                        "{} {}: {:.1}% < 50%",
                        variant.name,
                        o.set,
                        oracle::pct(n, d)
                    ));
                }
            }
            println!(
                "variant {}: {ok}/{den} methods recompile ({:.1}%)",
                variant.name,
                oracle::pct(ok, den)
            );
            for (c, n) in &codes {
                println!("    {n:5} {c}");
            }
            if oracle::pct(ok, den) < 80.0 {
                failures.push(format!(
                    "{}: {:.1}% < 80%",
                    variant.name,
                    oracle::pct(ok, den)
                ));
            }
        });
        if !failures.is_empty() {
            println!("acceptance not met:\n  {}", failures.join("\n  "));
            assert!(
                !common::assert_thresholds(),
                "acceptance not met: {failures:?}"
            );
        }
    }
}

/// The protocol helpers' own tests (`common/oracle.rs`), run here once instead of in every
/// binary that includes them.
#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "tests fail by panicking on the inputs they chose"
)]
mod common_oracle {
    use super::common::oracle::*;

    #[test]
    fn only_zero_turns_the_tidy_passes_off() {
        assert!(tidy_from(None));
        assert!(!tidy_from(Some("0")));
        assert!(!tidy_from(Some(" 0\n")));
        for on in ["1", "", "off", "false", "00"] {
            assert!(tidy_from(Some(on)), "{on:?}");
        }
    }

    #[test]
    fn bodies_start_after_the_parameters() {
        let t = utf16("@A({1}) /* ( */ int m(int a) throws X { return a; }");
        let b = body_start(&t, 0, t.len()).unwrap();
        assert_eq!(t[b], u16::from(b'{'));
        assert!(b > 30);
        let s = utf16("static { x = 1; }");
        assert_eq!(body_start(&s, 0, s.len()), Some(7));
        let f = utf16("abstract int m();");
        assert_eq!(body_start(&f, 0, f.len()), None);
    }
}
