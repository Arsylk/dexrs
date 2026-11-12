//! The R8 and Kotlin shapes of `docs/DECOMPILE.md` §8 (inner, local and anonymous classes
//! recognised by use, Kotlin lambda classes, the constructor prologue, enums recognised by
//! their `<clinit>`) over the real applications named by `DEXRS_APKS` (ignored by default,
//! run by `scripts/check.sh --apk`). Each application is planned and decompiled in full
//! with the embedded framework class set, as `dexrs export` does, and the test prints what
//! an export's report would count: the methods with code at each tier, the constructors
//! that still fail `verify` as "constructor without a constructor call", the enum
//! class-level fallbacks and the main fallback reasons, next to the counts the same
//! applications gave before this unit (commit 6e75840, measured with its `dexrs export`).
//! It requires no count to be worse than before. The machine is shared: times are as
//! measured.
//!
//! It also reports the stub counts the Phase 3 backlog lists (the plugin phase's stage 1,
//! `docs/ROADMAP.md`), next to their values at the Phase 3 commit 483f091 (its final gate's
//! report), none of which may be higher: constructors without a constructor call, enum
//! class-level fallbacks, 'types', irreducible methods, invoke-super on another object and
//! classes named outside their enclosing class; and that hink's
//! `androidx.activity.result.d$a.<init>`, which finish stubbed while the inner-classes pass
//! placed that class as a local class, prints at tier 1 or 2.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::indexing_slicing,
    clippy::cast_precision_loss,
    reason = "a test that prints what it measured and fails with the reason"
)]

use std::collections::BTreeMap;
use std::time::Instant;

use dexrs_ast::Tier;
use dexrs_container::Artifact;
use dexrs_decompile::{DecompileOptions, decompile_units};
use dexrs_model::{Program, Role};

/// What an export of one application counts.
#[derive(Debug, Default)]
struct Counts {
    /// Methods with code, not hidden, at tiers 1 and 2 together, 3 and 4.
    structured: u64,
    listing: u64,
    bytecode: u64,
    /// Constructors whose fallback details name a constructor without a constructor call.
    no_ctor_call: u64,
    /// Classes printed through the enum class-level fallback.
    enum_fallbacks: u64,
    /// Methods whose reasons name the type check, an irreducible region, an invoke-super on
    /// another object, and a class named outside its enclosing class.
    types: u64,
    irreducible: u64,
    invoke_super: u64,
    named_outside: u64,
}

/// The backlog's counts at the Phase 3 commit 483f091 (its final gate's report):
/// (file name, constructors without a constructor call, enum fallbacks, 'types',
/// irreducible, invoke-super on another object, class named outside its enclosing class).
const AT_483F091: &[(&str, u64, u64, u64, u64, u64, u64)] = &[
    ("com.hddoc.hink.apk", 44, 12, 0, 1, 3, 1),
    ("pl.nask.mobywatel.apk", 175, 15, 37, 15, 21, 0),
];

/// The constructor of hink that finish stubbed at 483f091 (reason `no Java form: class
/// named outside its enclosing class`).
const HINK_NAMED_OUTSIDE: &str = "Landroidx/activity/result/d$a;-><init>";

/// The counts of commit 6e75840 (before this unit), from its `dexrs export` report:
/// (file name, tier 1 + 2, constructors without a constructor call, enum fallbacks).
const BEFORE: &[(&str, u64, u64, u64)] = &[
    ("com.hddoc.hink.apk", 19_504, 446, 57),
    ("pl.nask.mobywatel.apk", 447_191, 11_080, 1_649),
];

/// How many example names the test prints per reason.
const EXAMPLES: usize = 4;

#[test]
#[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
fn apk_r8_shapes_before_and_after() {
    let apks = dexrs_testkit::real_apks();
    if apks.is_empty() {
        eprintln!("skipping apk_r8_shapes_before_and_after: DEXRS_APKS is not set");
        return;
    }
    let set = dexrs_decompile::embedded_framework().expect("embedded framework");
    for path in apks {
        let t = Instant::now();
        let artifact = Artifact::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let entries = artifact.dex_entries().expect("entries");
        let mut program = Program::new();
        program.set_framework(&set).expect("framework");
        for entry in &entries {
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
        let opts = DecompileOptions::default();
        let plan = dexrs_decompile::plan(&program, &opts, &dexrs_decompile::Hooks::none());
        let units: Vec<_> = plan.unit_ids().collect();
        let mut c = Counts::default();
        let mut reasons: BTreeMap<String, u64> = BTreeMap::new();
        let mut examples: BTreeMap<String, Vec<String>> = BTreeMap::new();
        // The interface `<clinit>` fallback hides the method it drops: counted over every
        // method with code, hidden or not.
        let mut interface_clinits = 0u64;
        // The 'types' stubs by what the type check found, each method once.
        let mut types: BTreeMap<String, Vec<String>> = BTreeMap::new();
        // The tiers of the constructor finish stubbed at 483f091.
        let mut named_outside_ctor: Vec<(String, Tier)> = Vec::new();
        decompile_units(
            &program,
            &plan,
            &units,
            &opts,
            &dexrs_decompile::Hooks::none(),
            |out| {
                for m in &out.methods {
                    if m.has_code
                        && m.reasons
                            .iter()
                            .any(|r| r.contains("static initializer of an interface"))
                    {
                        interface_clinits += 1;
                    }
                    if !m.has_code || m.hidden.is_some() {
                        continue;
                    }
                    if m.name.starts_with(HINK_NAMED_OUTSIDE) {
                        named_outside_ctor.push((m.name.clone(), m.tier));
                    }
                    let has = |key: &str| m.reasons.iter().any(|r| r.contains(key));
                    c.types += u64::from(m.reasons.iter().any(|r| r == "types"));
                    c.irreducible += u64::from(has("irreducible"));
                    c.invoke_super += u64::from(has("invoke-super on another object"));
                    c.named_outside += u64::from(has("class named outside its enclosing class"));
                    match m.tier {
                        Tier::Expression | Tier::Statement => c.structured += 1,
                        Tier::Listing => c.listing += 1,
                        Tier::Bytecode => c.bytecode += 1,
                    }
                    if m.details
                        .iter()
                        .any(|d| d.contains("constructor without a constructor call"))
                    {
                        c.no_ctor_call += 1;
                    }
                    if let Some(d) = m
                        .reasons
                        .iter()
                        .zip(&m.details)
                        .find(|(r, _)| r.as_str() == "types")
                        .map(|(_, d)| d)
                    {
                        let short: String = d.split(" at statement").next().unwrap_or(d).into();
                        types.entry(short).or_default().push(m.name.clone());
                    }
                    for (i, r) in m.reasons.iter().enumerate() {
                        let detail = m.details.get(i).filter(|_| r == "verify").map_or_else(
                            || r.clone(),
                            |d| {
                                let short: String =
                                    d.split(" at statement").next().unwrap_or(d).into();
                                format!("verify: {short}")
                            },
                        );
                        *reasons.entry(detail.clone()).or_default() += 1;
                        let e = examples.entry(detail).or_default();
                        if e.len() < EXAMPLES {
                            e.push(m.name.clone());
                        }
                    }
                }
                c.enum_fallbacks += out
                    .classes
                    .iter()
                    .filter(|k| k.fallback == Some("enum"))
                    .count() as u64;
                Ok::<(), dexrs_decompile::DecompileError>(())
            },
        )
        .expect("decompile");
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        let total = c.structured + c.listing + c.bytecode;
        println!(
            "== {name}: {} units in {:.1} s; methods with code (not hidden) {total}: tier 1 or 2 \
             {} ({:.2}%), tier 3 {}, tier 4 {}",
            units.len(),
            t.elapsed().as_secs_f64(),
            c.structured,
            c.structured as f64 * 100.0 / total.max(1) as f64,
            c.listing,
            c.bytecode
        );
        println!(
            "   constructors failing verify as 'constructor without a constructor call': {}",
            c.no_ctor_call
        );
        println!("   enum class-level fallbacks: {}", c.enum_fallbacks);
        let mut top: Vec<(&String, &u64)> = reasons.iter().collect();
        top.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
        println!("   fallback reasons (a method may count under several):");
        for (r, n) in top.iter().take(15) {
            let e = examples.get(*r).map(|v| v.join(", ")).unwrap_or_default();
            println!("      {n} {r} (e.g. {e})");
        }
        // The reasons the convergence rounds of the idioms target, whatever their rank.
        println!("   interface static initialisers dropped: {interface_clinits}");
        for key in ["types", "static initializer raising a checked exception"] {
            let n: u64 = reasons
                .iter()
                .filter(|(r, _)| r.as_str() == key || r.contains(key) && key != "types")
                .map(|(_, n)| *n)
                .sum();
            println!("   reason '{key}': {n}");
        }
        let mut by_kind: Vec<(&String, &Vec<String>)> = types.iter().collect();
        by_kind.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(b.0)));
        println!("   'types' methods by what the type check found:");
        for (k, ms) in by_kind {
            let e: Vec<&str> = ms.iter().take(EXAMPLES).map(String::as_str).collect();
            println!("      {} {k} (e.g. {})", ms.len(), e.join(", "));
        }
        println!(
            "   backlog counts: constructors without a call {}, enum fallbacks {}, 'types' {}, \
             irreducible {}, invoke-super on another object {}, class named outside {}",
            c.no_ctor_call,
            c.enum_fallbacks,
            c.types,
            c.irreducible,
            c.invoke_super,
            c.named_outside
        );
        if let Some((_, k, e, ty, irr, sup, out)) = AT_483F091.iter().find(|b| b.0 == name) {
            println!(
                "   at 483f091: constructors without a call {k}, enum fallbacks {e}, 'types' {ty}, \
                 irreducible {irr}, invoke-super on another object {sup}, class named outside {out}"
            );
            assert!(
                c.no_ctor_call <= *k,
                "more constructors without a call than at 483f091"
            );
            assert!(
                c.enum_fallbacks <= *e,
                "more enum fallbacks than at 483f091"
            );
            assert!(c.types <= *ty, "more 'types' stubs than at 483f091");
            assert!(
                c.irreducible <= *irr,
                "more irreducible methods than at 483f091"
            );
            assert!(
                c.invoke_super <= *sup,
                "more invoke-super stubs than at 483f091"
            );
            assert!(
                c.named_outside <= *out,
                "more classes named outside than at 483f091"
            );
        }
        if name == "com.hddoc.hink.apk" {
            println!("   {HINK_NAMED_OUTSIDE}: {named_outside_ctor:?}");
            assert!(
                !named_outside_ctor.is_empty(),
                "{HINK_NAMED_OUTSIDE} not found"
            );
            for (m, tier) in &named_outside_ctor {
                assert!(
                    matches!(tier, Tier::Expression | Tier::Statement),
                    "{m} printed at {tier:?}"
                );
            }
        }
        if let Some((_, s, k, e)) = BEFORE.iter().find(|b| b.0 == name) {
            println!(
                "   before this unit (6e75840): tier 1 or 2 {s}, constructors without a call {k}, \
                 enum fallbacks {e}"
            );
            assert!(
                c.structured >= *s,
                "fewer methods at tier 1 or 2 than before"
            );
            assert!(
                c.no_ctor_call <= *k,
                "more constructors without a call than before"
            );
            assert!(c.enum_fallbacks <= *e, "more enum fallbacks than before");
        }
    }
}
