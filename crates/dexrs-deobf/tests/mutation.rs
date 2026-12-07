//! Robustness of the stage (`docs/DEOBF.md` §13.2): the code items of every deobf fixture are
//! mutated, as `dexrs-lift/tests/mutation.rs` does, and the stage's `scan`, `merge` and
//! `clean` run over each mutated program. None may panic, every `Cleaned` IR passes
//! `dexrs_ir::verify_with`, and no method is refused `rebuild` (a defect of the stage).
//!
//! Per DEX file, 150 single-bit flips and 15 truncations come from `mutation_plan` over the
//! file's code items laid end to end; a flip changes one bit of the file inside a code item,
//! a truncation lowers that item's `insns_size`. Each mutated file that still opens is built
//! into a program with the platform class set, the stage's facts are computed from it, and
//! every method with code that lifts is cleaned, with `string-decrypt.min-sdk=21`: under the
//! defaults (`trust-statics` on, reflection de-indirected and its scaffolding swept) for the
//! even mutations of the plan, and with `trust-statics=false` (the strict facts) for the odd
//! ones, so that both rule sets meet every file.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::indexing_slicing,
    reason = "tests fail by panicking on the inputs they chose and print what they measured"
)]

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use dexrs_format::{Code, Dex, Offset};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{ClassId, MethodId, Program, Role};
use dexrs_plugin::{IrStage, StageCx, StageOutcome};
use dexrs_testkit::{Mutation, mutation_plan};
use rayon::prelude::*;

/// The byte range of the code item at `off`: header, instructions, tries and handlers.
fn extent(off: Offset, code: &Code<'_>) -> Option<(usize, usize)> {
    let start = off.as_usize();
    let mut end = start + 16 + code.insns.len();
    if code.tries_size() > 0 {
        if code.insns_size() % 2 == 1 {
            end += 2;
        }
        end += 8 * usize::from(code.tries_size());
        let list = code.catch_handlers();
        end = end.max(list.offset().as_usize());
        for h in &list {
            let h = h.ok()?;
            end = end.max(h.offset().as_usize() + h.byte_len());
        }
    }
    Some((start, end))
}

/// What one mutated program gave: methods cleaned, cleaned IRs, failures.
#[derive(Default)]
struct Tally {
    cleaned: u64,
    methods: u64,
}

/// Runs the stage over `program`: scan, merge, then clean every method with code, with the
/// default options or, when `strict`, with `trust-statics=false`.
fn run_stage(program: &Program<'_>, strict: bool, failures: &mut Vec<String>, tally: &mut Tally) {
    let stage = &dexrs_deobf::PLUGIN;
    let opts = if strict {
        common::stage_options(&["string-decrypt.trust-statics=false"])
    } else {
        common::stage_options(&[])
    };
    let lift = |m: MethodId, fuel: &mut Fuel| -> Option<MethodIr> {
        let mut own = Fuel::new(5_000_000);
        let ir = dexrs_lift::lift_method(program, m, &mut own).ok();
        fuel.consume(5_000_000 - own.remaining()).ok()?;
        ir
    };
    let cx = StageCx {
        opts: &opts,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let classes: Vec<ClassId> = program.classes().map(|c| c.id).collect();
    let scans = classes
        .iter()
        .map(|&c| stage.scan(program, c, &cx, &mut Fuel::new(50_000_000)))
        .collect();
    let facts = stage.merge(program, scans, &cx, &mut Fuel::new(50_000_000));
    let methods: Vec<MethodId> = program
        .classes()
        .flat_map(|c| c.methods.iter().filter(|m| m.code.is_some()).map(|m| m.id))
        .collect();
    for m in methods {
        let Ok(ir) = dexrs_lift::lift_method(program, m, &mut Fuel::new(5_000_000)) else {
            continue;
        };
        tally.methods += 1;
        let out = stage.clean(program, &*facts, &ir, &cx, &mut Fuel::new(5_000_000));
        match out {
            StageOutcome::Cleaned { ir: cleaned, .. } => {
                tally.cleaned += 1;
                if let Err(e) = dexrs_ir::verify_with(&cleaned, program.symbols()) {
                    failures.push(format!(
                        "{}: cleaned IR fails verify_with: {e}",
                        program.symbols().method_descriptor(m)
                    ));
                }
            }
            // A new IR the stage could not build consistently is a defect of the stage
            // (`clean_method_with`), on any input.
            StageOutcome::Refused {
                reason: "rebuild", ..
            } => failures.push(format!(
                "{}: refused rebuild",
                program.symbols().method_descriptor(m)
            )),
            _ => {}
        }
    }
}

#[test]
fn mutated_code_items_never_panic_the_stage_and_cleaned_irs_verify() {
    let Some(set) = common::class_set() else {
        return;
    };
    let start = Instant::now();
    let failures = Mutex::new(Vec::new());
    let (inputs, opened, built, cleaned, methods) = (
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
    );
    let mut files = 0;
    for (deobf, variant, path) in common::variants() {
        files += 1;
        let base = std::fs::read(&path).unwrap();
        let dex = Dex::open_at(&base, 0).unwrap();
        // The code items, end to end.
        let mut items: Vec<(usize, usize)> = Vec::new();
        for def in &dex.class_defs() {
            let Ok(Some(data)) = dex.class_data(&def) else {
                continue;
            };
            for m in data.methods() {
                let Ok(m) = m else { continue };
                let Some(off) = m.code_off else { continue };
                let Ok(code) = dex.code(off) else { continue };
                if let Some(e) = extent(off, &code) {
                    items.push(e);
                }
            }
        }
        items.sort_unstable();
        items.dedup();
        let mut starts = Vec::with_capacity(items.len());
        let mut total = 0usize;
        for &(s, e) in &items {
            starts.push(total);
            total += e - s;
        }
        let plan = mutation_plan(total, 150, 15);
        let label = format!("{} {}", deobf.name(), variant.name());
        plan.par_iter().enumerate().for_each(|(index, m)| {
            let pos = match *m {
                Mutation::BitFlip { byte, .. } => byte,
                Mutation::Truncate { len } => len,
            };
            let k = starts.partition_point(|&s| s <= pos).saturating_sub(1);
            let (item_start, _) = items[k];
            let local = pos - starts[k];
            let mut bytes = base.clone();
            let what = match *m {
                Mutation::BitFlip { bit, .. } => {
                    bytes[item_start + local] ^= 1 << bit;
                    format!("flip bit {bit} of byte {:#x}", item_start + local)
                }
                Mutation::Truncate { .. } => {
                    let units = (local.saturating_sub(16) / 2) as u32;
                    let field = item_start + 12;
                    let old = u32::from_le_bytes(bytes[field..field + 4].try_into().unwrap());
                    bytes[field..field + 4].copy_from_slice(&units.min(old).to_le_bytes());
                    format!("insns_size {units} at {item_start:#x}")
                }
            };
            inputs.fetch_add(1, Ordering::Relaxed);
            let mut local_failures = Vec::new();
            let mut tally = Tally::default();
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                let Ok(dex) = Dex::open_at(&bytes, 0) else {
                    return;
                };
                opened.fetch_add(1, Ordering::Relaxed);
                let mut p = Program::new();
                if p.set_framework(set).is_err() {
                    return;
                }
                if p.add_dex_with("mutated", dex, Role::Primary, true).is_err()
                    || p.finish().is_err()
                {
                    return;
                }
                p.build_xrefs();
                built.fetch_add(1, Ordering::Relaxed);
                run_stage(&p, index % 2 == 1, &mut local_failures, &mut tally);
            }));
            cleaned.fetch_add(tally.cleaned, Ordering::Relaxed);
            methods.fetch_add(tally.methods, Ordering::Relaxed);
            let mut f = failures.lock().unwrap();
            if outcome.is_err() {
                f.push(format!("{label}: {what}: panicked"));
            }
            for x in local_failures {
                f.push(format!("{label}: {what}: {x}"));
            }
        });
    }
    let failures = failures.into_inner().unwrap();
    println!(
        "{files} DEX files, {} mutations, {} opened, {} built and run through the stage, {} methods cleaned of {}, in {:.1} s",
        inputs.into_inner(),
        opened.into_inner(),
        built.load(Ordering::Relaxed),
        cleaned.into_inner(),
        methods.into_inner(),
        start.elapsed().as_secs_f64()
    );
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(
        files >= 21,
        "{files} deobf DEX files (seven sets, three variants)"
    );
    assert!(built.into_inner() > 0, "no mutated program was built");
}
