//! The model of the real applications named by `DEXRS_APKS` (ignored by
//! default, run by `scripts/check.sh --apk`): the budgets of
//! docs/MODEL.md §7, measured and printed, and the consistency of the
//! model on real code.
//!
//! Budgets on the 151 MB application (10 DEX files, 113k classes): `add_dex`
//! of every entry plus `finish` under 1.0 s, `build_xrefs` under 0.5 s on 16
//! threads, and under 400 MB of resident memory for the model and its index
//! (the growth of `VmRSS` across building them, and the peak growth while
//! building them; the mapped file and the inflated DEX entries, which the
//! container holds, are not the model's).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::cast_precision_loss,
    reason = "tests fail by panicking on the inputs they chose and print what they measured"
)]

mod common;

use std::time::Instant;

use dexrs_model::{Anomaly, ExternalKind, InvokeKind, Resolution, Subtype};
use dexrs_testkit::{CpuTimer, real_apks, strict_wall_clock};

/// Resets `VmHWM` to the current `VmRSS` (Linux 4.0 and later); false
/// where the kernel or a sandbox does not allow it.
fn reset_peak() -> bool {
    std::fs::write("/proc/self/clear_refs", "5").is_ok()
}

/// `VmRSS` and `VmHWM` of this process, in KiB.
fn memory() -> (u64, u64) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |name: &str| {
        status
            .lines()
            .find_map(|l| l.strip_prefix(name))
            .and_then(|v| v.split_whitespace().next())
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    };
    (field("VmRSS:"), field("VmHWM:"))
}

const ADD_AND_FINISH_BUDGET: f64 = 1.0;
const XREFS_WALL_BUDGET: f64 = 0.5;
/// Process CPU-time budget for `build_xrefs` summed across all rayon worker threads (invariant to
/// host contention and `RAYON_NUM_THREADS`; mobywatel measures ~0.8 s CPU).
const XREFS_CPU_BUDGET: f64 = 2.5;
const MEMORY_BUDGET_MIB: f64 = 400.0;

#[test]
#[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
fn apk_model_budgets() {
    let apks = real_apks();
    assert!(!apks.is_empty(), "DEXRS_APKS names no application");
    let mut over = Vec::new();
    for apk in &apks {
        let context = apk.display().to_string();
        let artifact = common::open(apk);
        let t = Instant::now();
        let entries = common::entries(&artifact);
        let extract = t.elapsed().as_secs_f64();
        // The peak while building counts, not only what stays afterwards:
        // build_xrefs holds its buffers and the index together for a while.
        let reset = reset_peak();
        let (rss0, _) = memory();

        let t = CpuTimer::start_process();
        let mut program = common::load(&entries);
        let add_m = t.finish();
        let t = CpuTimer::start_process();
        program.finish().unwrap();
        let finish_m = t.finish();
        let (rss1, _) = memory();
        let t = CpuTimer::start_process();
        program.build_xrefs();
        let xrefs_m = t.finish();
        let (rss2, hwm) = memory();

        let add = add_m.wall.as_secs_f64();
        let finish = finish_m.wall.as_secs_f64();
        let xrefs = xrefs_m.wall.as_secs_f64();
        let add_finish_cpu = (add_m.cpu_or_wall() + finish_m.cpu_or_wall()).as_secs_f64();
        let xrefs_cpu = xrefs_m.cpu_or_wall().as_secs_f64();

        let s = program.symbols();
        let stats = program.xref_stats().unwrap();
        let mib = |kib: u64| kib as f64 / 1024.0;
        let model_mib = mib(rss2.saturating_sub(rss0));
        // Without the reset the peak may be an earlier one of this process,
        // which only makes the check stricter.
        let peak_mib = mib(hwm.saturating_sub(rss0));
        println!(
            "{context}: {} DEX files, {} classes ({} definitions), {} strings, {} types, \
             {} protos, {} fields, {} methods",
            program.dex_count(),
            program.class_count(),
            program.definitions().len(),
            s.string_count(),
            s.type_count(),
            s.proto_count(),
            s.field_count(),
            s.method_count()
        );
        println!(
            "  {} methods with code ({} code items), {} instructions, {} sites: {} method, {} \
             field reads, {} field writes, {} type, {} string, {} proto, {} call site, {} \
             method handle",
            stats.methods_with_code,
            stats.code_items,
            stats.instructions,
            stats.sites,
            stats.method_sites,
            stats.field_reads,
            stats.field_writes,
            stats.type_sites,
            stats.string_sites,
            stats.proto_sites,
            stats.call_site_sites,
            stats.method_handle_sites
        );
        println!(
            "  extract {extract:.3} s; add_dex {add:.3} s + finish {finish:.3} s = {:.3} s wall, \
             {add_finish_cpu:.3} s cpu (budget {ADD_AND_FINISH_BUDGET} s); build_xrefs \
             {xrefs:.3} s wall, {xrefs_cpu:.3} s cpu on {} threads (cpu budget \
             {XREFS_CPU_BUDGET} s, strict wall budget {XREFS_WALL_BUDGET} s)",
            add + finish,
            rayon::current_num_threads()
        );
        println!(
            "  VmRSS {:.1} MiB before, +{:.1} MiB after finish, +{model_mib:.1} MiB after \
             build_xrefs, peak +{peak_mib:.1} MiB{} (budget {MEMORY_BUDGET_MIB} MiB), VmHWM \
             {:.1} MiB; model heap {:.1} MiB of which index {:.1} MiB",
            mib(rss0),
            mib(rss1.saturating_sub(rss0)),
            if reset { "" } else { " (VmHWM not reset)" },
            mib(hwm),
            program.heap_bytes() as f64 / (1024.0 * 1024.0),
            stats.index_bytes as f64 / (1024.0 * 1024.0)
        );
        let mut by_kind = std::collections::BTreeMap::new();
        for a in program.anomalies() {
            let kind = format!("{a:?}");
            let kind = kind.split([' ', '{']).next().unwrap().to_owned();
            *by_kind.entry(kind).or_insert(0) += 1;
        }
        println!("  anomalies: {by_kind:?}");

        // The format layer reports nothing, every reference is indexed, and
        // no limit for hostile input is reached.
        assert_eq!(stats.bad_code, 0, "{context}: unreadable code");
        assert_eq!(stats.bad_references, 0, "{context}: bad indices");
        assert!(!stats.truncated, "{context}: truncated index");
        assert!(
            program.anomalies().iter().all(|a| !matches!(
                a,
                Anomaly::BadCode { .. }
                    | Anomaly::BadReference { .. }
                    | Anomaly::ImplementersTruncated { .. }
                    | Anomaly::XrefsTruncated { .. }
            )),
            "{context}"
        );

        // Every invoke resolves consistently with its own kind.
        let t = Instant::now();
        let mut outcome = [0u64; 4];
        for m in s.method_ids() {
            let sym = s.method(m);
            let mut kinds: Vec<InvokeKind> = program
                .xrefs_to_method(m)
                .iter()
                .filter_map(dexrs_model::Site::invoke_kind)
                .collect();
            kinds.sort_unstable_by_key(|k| k.name());
            kinds.dedup();
            for kind in kinds {
                match program.resolve_method(m, kind) {
                    Resolution::Defined { class, def }
                    | Resolution::DefinedInSuper {
                        found: class, def, ..
                    } => {
                        let found = program.class_by_id(class);
                        let declared = s.method(found.methods[def].id);
                        assert_eq!((declared.name, declared.proto), (sym.name, sym.proto));
                        if !s.is_array(sym.class) {
                            assert_eq!(program.is_subtype(sym.class, found.ty), Subtype::Yes);
                        }
                        outcome[0] += 1;
                    }
                    Resolution::External {
                        kind: ExternalKind::Unknown,
                    } => outcome[1] += 1,
                    Resolution::External { .. } => panic!("{context}: no framework is loaded"),
                    Resolution::Unresolved => outcome[2] += 1,
                }
                outcome[3] += program.possible_targets(m, kind).len() as u64;
            }
        }
        println!(
            "  resolved every invoked method with its kinds in {:.2} s: {} defined, {} external, \
             {} unresolved, {} dispatch targets",
            t.elapsed().as_secs_f64(),
            outcome[0],
            outcome[1],
            outcome[2],
            outcome[3]
        );

        if program.dex_count() >= 10 {
            if add_finish_cpu > ADD_AND_FINISH_BUDGET {
                over.push(format!(
                    "{context}: add_dex + finish cpu {add_finish_cpu:.3} s (wall {:.3} s)",
                    add + finish
                ));
            }
            if xrefs_cpu > XREFS_CPU_BUDGET {
                over.push(format!(
                    "{context}: build_xrefs cpu {xrefs_cpu:.3} s (wall {xrefs:.3} s)"
                ));
            }
            if strict_wall_clock() {
                if add + finish > ADD_AND_FINISH_BUDGET {
                    over.push(format!(
                        "{context}: add_dex + finish strict wall {:.3} s",
                        add + finish
                    ));
                }
                if xrefs > XREFS_WALL_BUDGET {
                    over.push(format!("{context}: build_xrefs strict wall {xrefs:.3} s"));
                }
            }
            if model_mib > MEMORY_BUDGET_MIB {
                over.push(format!("{context}: {model_mib:.1} MiB"));
            }
            if peak_mib > MEMORY_BUDGET_MIB {
                over.push(format!("{context}: peak {peak_mib:.1} MiB"));
            }
        }
    }
    assert!(
        over.is_empty(),
        "over budget (on a machine that may be loaded): {}",
        over.join("; ")
    );
}
