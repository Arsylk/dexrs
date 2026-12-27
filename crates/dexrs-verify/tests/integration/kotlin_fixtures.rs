//! Integration tests verifying Kotlin AST re-lowering through the full `dexrs-decompile` pipeline
//! (`docs/ROADMAP.md` Phase 4 V2, `docs/VERIFY.md` §2.2, §5.2, §6, §7, §8, §9).

#![allow(
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration test harness"
)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::LazyLock;

use dexrs_ast::Tier;
use dexrs_container::Artifact;
use dexrs_decompile::{DecompileOptions, Hooks, OutputTarget, VerifyMode};
use dexrs_model::{ClassSet, Program, Role};
use dexrs_verify::{Checked, Unverified, Verdict};

fn embedded_framework() -> &'static ClassSet {
    static SET: LazyLock<ClassSet> =
        LazyLock::new(|| dexrs_decompile::embedded_framework().expect("embedded framework"));
    &SET
}

fn fixture_set_name(file_name: &str) -> &str {
    let rest = file_name.strip_prefix("kotlin-").unwrap_or(file_name);
    for suf in [".r8o.dex", ".r8s.dex", ".r8.dex", ".dex"] {
        if let Some(stem) = rest.strip_suffix(suf) {
            return stem;
        }
    }
    rest
}

fn kotlin_lib_jars(file_name: &str) -> Vec<PathBuf> {
    let set = fixture_set_name(file_name);
    if let Ok(jars) = dexrs_testkit::kotlin_fixture_classpath(set) {
        if !jars.is_empty() {
            return jars;
        }
    }
    let mut jars = Vec::new();
    for p in [
        "/usr/share/kotlin/lib/kotlin-stdlib.jar",
        "/usr/share/kotlin/lib/kotlinx-coroutines-core-jvm.jar",
    ] {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            jars.push(pb);
        }
    }
    jars
}

fn load_fixture_program<'a>(
    entries: &'a [dexrs_container::DexEntry<'a>],
    set: &'a ClassSet,
) -> Program<'a> {
    let mut program = Program::new();
    program.set_framework(set).expect("framework");
    for entry in entries {
        let dex = entry.open().unwrap_or_else(|e| panic!("{entry}: {e}"));
        program
            .add_dex_with(
                &entry.to_string(),
                dex,
                Role::Primary,
                entry.is_art_loadable(),
            )
            .unwrap_or_else(|e| panic!("{entry}: {e}"));
    }
    program.finish().expect("finish");
    program.build_xrefs();
    program
}

#[derive(Default)]
struct KotlinStats {
    t1_checked: usize,
    t1_accepted: usize,
    t1_canonical: usize,
    t1_rejected: Vec<(String, String, String, String)>,
    t1_unverified: Vec<(String, String)>,
    hidden_checked: usize,
    hidden_accepted: usize,
    hidden_rejected: Vec<(String, String, String, String)>,
    hidden_unverified: Vec<(String, String)>,
    param_check_added: u64,
}

fn check_kotlin_fixture(name: &str, set: &ClassSet, libs: &[PathBuf]) -> KotlinStats {
    let path = dexrs_testkit::fixtures_dir().join(name);
    let artifact = Artifact::open(&path).unwrap_or_else(|e| panic!("open {name}: {e}"));
    let entries = artifact.dex_entries().expect("entries");
    let program = load_fixture_program(&entries, set);
    let mut opts = DecompileOptions {
        target: OutputTarget::Kotlin,
        verify: Some(VerifyMode::Report),
        threads: 1,
        ..DecompileOptions::default()
    };
    opts.kotlin_libraries = libs.to_vec();
    let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());
    let mut stats = KotlinStats::default();

    for uid in plan.unit_ids() {
        let out = dexrs_decompile::decompile_unit(&program, &plan, uid, &opts, &Hooks::none())
            .expect("decompile unit");
        let verdicts = out.verify.expect("report mode produces verdicts");
        if !verdicts.kotlin {
            continue;
        }
        stats.param_check_added += verdicts.param_check_added;
        for mv in verdicts.methods {
            let mname = program.symbols().method_descriptor(mv.method);
            match mv.checked {
                Checked::Printed(Tier::Expression) => {
                    stats.t1_checked += 1;
                    match mv.verdict {
                        Verdict::Accepted => stats.t1_accepted += 1,
                        Verdict::AcceptedCanonical => {
                            stats.t1_accepted += 1;
                            stats.t1_canonical += 1;
                        }
                        Verdict::Rejected(r) => {
                            stats.t1_rejected.push((
                                mname,
                                r.kind.into_string(),
                                r.original.into_string(),
                                r.printed.into_string(),
                            ));
                        }
                        Verdict::Unverified(u) => {
                            let reason = match u {
                                Unverified::Budget => "budget".to_owned(),
                                Unverified::NoLowering(s) => s.into_string(),
                            };
                            stats.t1_unverified.push((mname, reason));
                        }
                    }
                }
                Checked::Absorbed | Checked::Regenerated => {
                    stats.hidden_checked += 1;
                    match mv.verdict {
                        Verdict::Accepted | Verdict::AcceptedCanonical => {
                            stats.hidden_accepted += 1;
                        }
                        Verdict::Rejected(r) => {
                            stats.hidden_rejected.push((
                                mname,
                                r.kind.into_string(),
                                r.original.into_string(),
                                r.printed.into_string(),
                            ));
                        }
                        Verdict::Unverified(u) => {
                            let reason = match u {
                                Unverified::Budget => "budget".to_owned(),
                                Unverified::NoLowering(s) => s.into_string(),
                            };
                            stats.hidden_unverified.push((mname, reason));
                        }
                    }
                }
                Checked::Printed(_) => {}
            }
        }
    }
    stats
}

fn run_variant(suffix: &str, label: &str, assert_zero: bool) {
    let set = embedded_framework();
    let dir = dexrs_testkit::fixtures_dir();
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .expect("read fixtures dir")
        .filter_map(std::result::Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            n.starts_with("kotlin-")
                && n.ends_with(suffix)
                && (suffix != ".dex"
                    || (!n.ends_with(".r8.dex")
                        && !n.ends_with(".r8o.dex")
                        && !n.ends_with(".r8s.dex")))
        })
        .collect();
    files.sort();

    let mut tot_t1_chk = 0usize;
    let mut tot_t1_acc = 0usize;
    let mut tot_t1_can = 0usize;
    let mut tot_t1_rej = 0usize;
    let mut tot_t1_unv = 0usize;
    let mut tot_h_chk = 0usize;
    let mut tot_h_acc = 0usize;
    let mut tot_h_rej = 0usize;
    let mut tot_h_unv = 0usize;
    let mut rej_by_kind: BTreeMap<String, usize> = BTreeMap::new();
    let mut unv_by_reason: BTreeMap<String, usize> = BTreeMap::new();

    for f in &files {
        let libs = kotlin_lib_jars(f);
        let st = check_kotlin_fixture(f, set, &libs);
        tot_t1_chk += st.t1_checked;
        tot_t1_acc += st.t1_accepted;
        tot_t1_can += st.t1_canonical;
        tot_t1_rej += st.t1_rejected.len();
        tot_t1_unv += st.t1_unverified.len();
        tot_h_chk += st.hidden_checked;
        tot_h_acc += st.hidden_accepted;
        tot_h_rej += st.hidden_rejected.len();
        tot_h_unv += st.hidden_unverified.len();
        for (_, k, _, _) in &st.t1_rejected {
            *rej_by_kind.entry(k.clone()).or_default() += 1;
        }
        for (_, r) in &st.t1_unverified {
            *unv_by_reason.entry(r.clone()).or_default() += 1;
        }
        eprintln!(
            "{f:32}: t1={:3}/{:3} (can={:2} rej={:2} unv={:2}) hidden={:3}/{:3} (rej={:2} unv={:2}) pca={}",
            st.t1_accepted,
            st.t1_checked,
            st.t1_canonical,
            st.t1_rejected.len(),
            st.t1_unverified.len(),
            st.hidden_accepted,
            st.hidden_checked,
            st.hidden_rejected.len(),
            st.hidden_unverified.len(),
            st.param_check_added,
        );
        for (m, k, o, p) in st.t1_rejected.iter().take(4) {
            eprintln!("    REJ {m}: kind={k} orig={o} printed={p}");
        }
        for (m, r) in st.t1_unverified.iter().take(4) {
            eprintln!("    UNV {m}: {r}");
        }
        if assert_zero && f.contains("clean-compose") {
            assert!(
                st.t1_canonical > 0,
                "expected elided composables in {f} to be AcceptedCanonical"
            );
        }
    }
    eprintln!(
        "TOTAL {label}: t1={tot_t1_acc}/{tot_t1_chk} (can={tot_t1_can} rej={tot_t1_rej} unv={tot_t1_unv}), hidden={tot_h_acc}/{tot_h_chk} (rej={tot_h_rej} unv={tot_h_unv})"
    );
    eprintln!("  REJ kinds: {rej_by_kind:?}");
    eprintln!("  UNV reasons: {unv_by_reason:?}");
    if assert_zero {
        assert_eq!(tot_t1_rej, 0, "tier-1 rejections on {label}");
        assert_eq!(tot_t1_unv, 0, "tier-1 unverified on {label}");
    }
}

#[test]
fn kotlin_fixtures_d8() {
    run_variant(".dex", "kotlin d8", true);
}

#[test]
fn kotlin_fixtures_r8() {
    run_variant(".r8.dex", "kotlin R8", true);
}

#[test]
fn kotlin_clean_compose_canonical() {
    let set = embedded_framework();
    let libs =
        dexrs_testkit::kotlin_fixture_classpath("compose").expect("resolve compose classpath jars");
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../dexrs-kotlin/tests/data/k3_compose/clean-compose.dex");
    let artifact = Artifact::open(&path).unwrap_or_else(|e| panic!("open clean-compose.dex: {e}"));
    let entries = artifact.dex_entries().expect("entries");
    let program = load_fixture_program(&entries, set);
    let mut opts = DecompileOptions {
        target: OutputTarget::Kotlin,
        verify: Some(VerifyMode::Report),
        threads: 1,
        ..DecompileOptions::default()
    };
    opts.kotlin_libraries = libs;
    let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());
    let mut st = KotlinStats::default();
    for uid in plan.unit_ids() {
        let out = dexrs_decompile::decompile_unit(&program, &plan, uid, &opts, &Hooks::none())
            .expect("decompile unit");
        let verdicts = out.verify.expect("report mode produces verdicts");
        if !verdicts.kotlin {
            continue;
        }
        for mv in verdicts.methods {
            let mname = program.symbols().method_descriptor(mv.method);
            match mv.checked {
                Checked::Printed(Tier::Expression) => {
                    st.t1_checked += 1;
                    match mv.verdict {
                        Verdict::Accepted => st.t1_accepted += 1,
                        Verdict::AcceptedCanonical => {
                            st.t1_accepted += 1;
                            st.t1_canonical += 1;
                        }
                        Verdict::Rejected(r) => {
                            st.t1_rejected.push((
                                mname,
                                r.kind.into_string(),
                                r.original.into_string(),
                                r.printed.into_string(),
                            ));
                        }
                        Verdict::Unverified(u) => st.t1_unverified.push((mname, u.to_string())),
                    }
                }
                Checked::Absorbed | Checked::Regenerated => {
                    st.hidden_checked += 1;
                    match mv.verdict {
                        Verdict::Accepted | Verdict::AcceptedCanonical => st.hidden_accepted += 1,
                        Verdict::Rejected(r) => st.hidden_rejected.push((
                            mname,
                            r.kind.into_string(),
                            r.original.into_string(),
                            r.printed.into_string(),
                        )),
                        Verdict::Unverified(u) => st.hidden_unverified.push((mname, u.to_string())),
                    }
                }
                Checked::Printed(_) => {}
            }
        }
    }
    eprintln!(
        "clean-compose.dex               : t1={:3}/{:3} (can={:2} rej={:2} unv={:2}) hidden={:3}/{:3} (rej={:2} unv={:2})",
        st.t1_accepted,
        st.t1_checked,
        st.t1_canonical,
        st.t1_rejected.len(),
        st.t1_unverified.len(),
        st.hidden_accepted,
        st.hidden_checked,
        st.hidden_rejected.len(),
        st.hidden_unverified.len(),
    );
    for (m, k, o, p) in &st.t1_rejected {
        eprintln!("    REJ {m}: kind={k} orig={o} printed={p}");
    }
    for (m, r) in &st.t1_unverified {
        eprintln!("    UNV {m}: {r}");
    }
    assert!(
        st.t1_canonical > 0,
        "expected elided composables in clean-compose.dex to be AcceptedCanonical"
    );
    assert_eq!(
        st.t1_rejected.len(),
        0,
        "tier-1 rejections on clean-compose"
    );
    assert_eq!(
        st.t1_unverified.len(),
        0,
        "tier-1 unverified on clean-compose"
    );
}

#[test]
fn kotlin_fixtures_r8o_report() {
    run_variant(".r8o.dex", "kotlin R8o", false);
}

#[test]
fn kotlin_enforce_matches_report_on_accepted_fixtures() {
    let set = embedded_framework();
    for fname in [
        "kotlin-basics.dex",
        "kotlin-coroutines.dex",
        "kotlin-lambdas.dex",
        "kotlin-runtime.dex",
    ] {
        let libs = kotlin_lib_jars(fname);
        let path = dexrs_testkit::fixtures_dir().join(fname);
        let artifact = Artifact::open(&path).unwrap_or_else(|e| panic!("open {fname}: {e}"));
        let entries = artifact.dex_entries().expect("entries");
        let program = load_fixture_program(&entries, set);

        let mut rep_opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            verify: Some(VerifyMode::Report),
            threads: 1,
            ..DecompileOptions::default()
        };
        rep_opts.kotlin_libraries = libs.clone();
        let mut enf_opts = rep_opts.clone();
        enf_opts.verify = None; // Kotlin default = Enforce

        let rep_plan = dexrs_decompile::plan(&program, &rep_opts, &Hooks::none());
        let enf_plan = dexrs_decompile::plan(&program, &enf_opts, &Hooks::none());

        for uid in rep_plan.unit_ids() {
            let r_out = dexrs_decompile::decompile_unit(
                &program,
                &rep_plan,
                uid,
                &rep_opts,
                &Hooks::none(),
            )
            .expect("report unit");
            let e_out = dexrs_decompile::decompile_unit(
                &program,
                &enf_plan,
                uid,
                &enf_opts,
                &Hooks::none(),
            )
            .expect("enforce unit");
            assert_eq!(
                e_out.text, r_out.text,
                "enforce and report output must match identically on 0-rejection fixture {fname} ({})",
                r_out.path
            );
            assert!(
                !e_out.text.contains("dex-rs: not verified:"),
                "unexpected not-verified marker in {fname} ({})",
                e_out.path
            );
        }
    }
}
