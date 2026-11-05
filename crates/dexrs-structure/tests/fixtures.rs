//! Structures every method of every fixture: no panic, the completeness check (which
//! `structure_tier` runs) holds for every method it accepts, the same result twice, and
//! `dexrs_ast::verify` run on every body. Prints, per fixture, how many methods reach the
//! expression tier, the statement tier, or fail and why, and what verify says.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::indexing_slicing,
    clippy::print_stderr,
    clippy::cast_precision_loss,
    reason = "tests fail by panicking on the inputs they chose and print what they measured"
)]

mod common;

use common::Tally;

#[test]
fn every_fixture_method_structures() {
    let set = common::class_set();
    let mut total = Tally::default();
    let mut verify_examples: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    let only = std::env::var("DEXRS_FIXTURES").ok();
    for f in dexrs_testkit::fixtures() {
        if only
            .as_ref()
            .is_some_and(|o| !o.split(',').any(|x| x == f.name))
        {
            continue;
        }
        let artifact = common::open(&f.path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, set);
        let mut tally = Tally::default();
        for (k, class) in program.classes().enumerate() {
            // Structuring is deterministic: every eighth class twice, compared whole.
            if k % 8 == 0 {
                let (a, _) = common::structure_class(&program, class, true);
                let (b, _) = common::structure_class(&program, class, true);
                for (x, y) in a.iter().zip(&b) {
                    assert_eq!(x.body, y.body, "{}: not deterministic", x.name);
                    assert_eq!(x.fail1, y.fail1, "{}", x.name);
                }
            }
            let (outs, failed) = common::structure_class(&program, class, false);
            tally.lift_failed += failed;
            for o in &outs {
                tally.add(o);
                if let Some(v) = &o.verify {
                    let ex = verify_examples.entry(v.clone()).or_default();
                    if ex.len() < 4 {
                        ex.push(o.name.clone());
                    }
                }
            }
        }
        println!(
            "{:<32} methods {:>4} tier1 {:>4} tier2 {:>3} failed {:>3} verified {:>4} lift-failed {}",
            f.name,
            tally.methods,
            tally.tier1,
            tally.tier2,
            tally.failed,
            tally.verified,
            tally.lift_failed
        );
        common::write_records(&f.name, &tally);
        total.merge(tally);
    }
    println!(
        "TOTAL methods {} tier1 {} ({:.1}%) tier2 {} failed {} verified {} lift-failed {}",
        total.methods,
        total.tier1,
        100.0 * total.tier1 as f64 / total.methods.max(1) as f64,
        total.tier2,
        total.failed,
        total.verified,
        total.lift_failed
    );
    println!("rules applied: {:?}", total.rules);
    println!("failure reasons (expression tier):");
    for (k, v) in &total.reasons {
        println!("  {v:>5} {k}");
        for e in &total.examples[k] {
            println!("        {e}");
        }
    }
    println!("verify results of structured bodies:");
    for (k, v) in &total.verify_reasons {
        println!("  {v:>5} {k}");
        for e in verify_examples.get(k).map_or(&[][..], Vec::as_slice) {
            println!("        {e}");
        }
    }
    if only.is_none() {
        assert!(total.methods > 9000, "{}", total.methods);
        // A regression that sends methods to the listing tier fails here: nearly every
        // fixture method reaches the expression tier (9340 of 9343 when these bounds were
        // set), none runs out of budget or nests too deep, and verify (another crate's,
        // 97.8% then) accepts most.
        assert!(
            total.tier1 * 1000 >= total.methods * 995,
            "tier 1 for {} of {} methods: {:?}",
            total.tier1,
            total.methods,
            total.reasons
        );
        for (reason, n) in &total.reasons {
            assert!(
                !reason.starts_with("budget") && !reason.contains("too deep"),
                "{n} methods: {reason}"
            );
        }
        let structured = total.tier1 + total.tier2;
        assert!(
            total.verified * 100 >= structured * 95,
            "verify accepts {} of {structured}: {:?}",
            total.verified,
            total.verify_reasons
        );
    }
}
