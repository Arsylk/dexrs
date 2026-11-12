//! The recompilation protocol of `docs/DECOMPILE.md` §13.2 with a run's plugin hooks: the
//! protocol of `dexrs-decompile`'s `tests/common/oracle.rs` (`recompile`), whose exports
//! take `Hooks::none()` and the default options, here exporting with the options and hooks
//! of the plan instead, so that a plan made with the smart-naming plugin is checked as the
//! binary would export it. Everything else is that module's, reused through the `dcommon`
//! module of the test crate.

#![allow(
    dead_code,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "test support, copied from the protocol it mirrors"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dexrs_ast::{SourceMap, SpanId};
use dexrs_decompile::{DecompileOptions, ExportReport, Hooks};
use dexrs_idioms::{Plan, UnitId};
use dexrs_model::{ClassId, MethodId, Program};
use dexrs_testkit::{Javacheck, JsonValue};

use crate::dcommon::oracle::{
    JAVACHECK_TIMEOUT, MethodOutcome, Place, ROUNDS, SetOutcome, Variant, place, read_map, utf16,
};

/// A javac diagnostic.
#[derive(Clone, Debug)]
struct Diag {
    code: String,
    source: Option<String>,
    pos: Option<u64>,
    message: String,
}

fn diags(result: &JsonValue, key: &str) -> Vec<Diag> {
    result
        .get(key)
        .map(JsonValue::items)
        .unwrap_or_default()
        .iter()
        .filter(|d| d.get("kind").and_then(JsonValue::as_string).as_deref() == Some("ERROR"))
        .map(|d| Diag {
            code: d
                .get("code")
                .and_then(JsonValue::as_string)
                .unwrap_or_default(),
            source: d.get("source").and_then(JsonValue::as_string),
            pos: d
                .get("position")
                .and_then(JsonValue::as_u64)
                .or_else(|| d.get("start").and_then(JsonValue::as_u64)),
            message: d
                .get("message")
                .and_then(JsonValue::as_string)
                .unwrap_or_default(),
        })
        .collect()
}

/// Runs a javacheck command.
fn javacheck(jc: &Javacheck, command: &str, input: &JsonValue, time: &mut Duration) -> JsonValue {
    let start = Instant::now();
    let r = jc
        .run_with_timeout(command, input, JAVACHECK_TIMEOUT)
        .unwrap_or_else(|e| panic!("javacheck {command}: {e}"));
    *time += start.elapsed();
    r
}

fn path_strs(paths: &[PathBuf]) -> JsonValue {
    JsonValue::Array(
        paths
            .iter()
            .map(|p| JsonValue::str(&p.display().to_string()))
            .collect(),
    )
}

/// The units of an export that the protocol has not removed, with their source files.
fn live_units(
    report: &ExportReport,
    removed: &BTreeMap<UnitId, String>,
    src: &Path,
) -> Vec<(UnitId, PathBuf)> {
    report
        .units
        .iter()
        .filter(|u| !removed.contains_key(&u.unit))
        .map(|u| (u.unit, src.join(&u.path)))
        .collect()
}

/// The method a call at provenance `prov` names, for listing an `unreported exception`
/// against the callee's `throws`: the invoke the lifted method holds at that code unit.
fn callee_at(program: &Program<'_>, prov: dexrs_ast::Provenance) -> Option<MethodId> {
    let ir =
        dexrs_lift::lift_method(program, prov.method, &mut dexrs_ir::Fuel::new(1 << 24)).ok()?;
    ir.insts.iter().find_map(|i| match &i.op {
        dexrs_ir::Op::Invoke {
            target: dexrs_ir::InvokeTarget::Method(m),
            ..
        } if i.at == prov.at => Some(*m),
        _ => None,
    })
}

/// Runs the protocol for one set and variant, exporting with `base`'s plugin options and
/// `rename_short` and with `hooks` (the plan must have been made with them). `originals` holds the set's original
/// classes; `scratch` is a fresh directory for this set and variant, which keeps the final
/// round's classes under `final`.
#[allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    reason = "the protocol's steps read best in order, over the inputs a round needs"
)]
pub fn recompile_with(
    jc: &Javacheck,
    program: &Program<'_>,
    plan: &Plan,
    set: &str,
    variant: &Variant,
    android_jar: &Path,
    originals: &Path,
    scratch: &Path,
    base: &DecompileOptions,
    hooks: &Hooks<'_>,
) -> SetOutcome {
    let s = program.symbols();
    let flags = dexrs_testkit::fixture_set_flags("java", set, "javac.flags");
    let mut force: BTreeSet<MethodId> = BTreeSet::new();
    let mut erase: BTreeSet<ClassId> = BTreeSet::new();
    let mut qualify: BTreeSet<ClassId> = BTreeSet::new();
    let mut removed: BTreeMap<UnitId, String> = BTreeMap::new();
    let mut codes: BTreeMap<String, usize> = BTreeMap::new();
    let mut unreported = Vec::new();
    let (mut export_time, mut javac_time) = (Duration::ZERO, Duration::ZERO);
    let mut rounds = 0;
    let mut report;
    let mut src;
    // Step 3: rounds 1 to ROUNDS, then one more after forcing every method still in error.
    loop {
        rounds += 1;
        let opts = DecompileOptions {
            force_fallback: force.clone(),
            erase_class: erase.clone(),
            print: dexrs_ast::PrintOptions {
                qualify_all: qualify.clone(),
                ..dexrs_ast::PrintOptions::default()
            },
            plugins: base.plugins.clone(),
            rename_short: base.rename_short,
            ..DecompileOptions::default()
        };
        src = scratch.join(format!("round{rounds}"));
        let _ = std::fs::remove_dir_all(&src);
        std::fs::create_dir_all(&src).unwrap();
        let t = Instant::now();
        report = dexrs_decompile::export(program, plan, &src, &opts, hooks);
        export_time += t.elapsed();
        assert!(
            report.errors.is_empty(),
            "{set} {}: {:?}",
            variant.name,
            report.errors
        );
        // Step 2, on every export: a syntax error removes its unit as a printer bug.
        let parsed_live = live_units(&report, &removed, &src);
        if parsed_live.is_empty() {
            break;
        }
        let by_path: BTreeMap<String, UnitId> = parsed_live
            .iter()
            .map(|(u, p)| (p.display().to_string(), *u))
            .collect();
        let sources: Vec<PathBuf> = parsed_live.iter().map(|(_, p)| p.clone()).collect();
        let parsed = javacheck(
            jc,
            "parse",
            &JsonValue::object([
                ("sources", path_strs(&sources)),
                ("flags", JsonValue::strs(&flags)),
                ("classpath", JsonValue::Array(Vec::new())),
            ]),
            &mut javac_time,
        );
        for u in parsed
            .get("units")
            .map(JsonValue::items)
            .unwrap_or_default()
        {
            if u.get("ok").and_then(JsonValue::as_bool) != Some(false) {
                continue;
            }
            let path = u
                .get("source")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            if let Some(&id) = by_path.get(&path) {
                let first = u
                    .get("errors")
                    .map(JsonValue::items)
                    .and_then(|e| e.first())
                    .and_then(|d| d.get("message"))
                    .and_then(JsonValue::as_string)
                    .unwrap_or_default();
                removed.insert(id, format!("syntax error (printer bug): {first}"));
            }
        }
        let live = live_units(&report, &removed, &src);
        if live.is_empty() {
            break;
        }
        let by_path: BTreeMap<String, UnitId> = live
            .iter()
            .map(|(u, p)| (p.display().to_string(), *u))
            .collect();
        let sources: Vec<PathBuf> = live.iter().map(|(_, p)| p.clone()).collect();
        let out = scratch.join(format!("classes{rounds}"));
        let _ = std::fs::remove_dir_all(&out);
        let compiled = javacheck(
            jc,
            "compile",
            &JsonValue::object([
                ("sources", path_strs(&sources)),
                ("flags", JsonValue::strs(&flags)),
                ("classpath", path_strs(&[android_jar.to_path_buf()])),
                ("output", JsonValue::str(&out.display().to_string())),
            ]),
            &mut javac_time,
        );
        let _ = std::fs::remove_dir_all(&out);
        let errors = diags(&compiled, "diagnostics");
        if errors.is_empty() {
            break;
        }
        // Attribute every error.
        let mut per_unit: BTreeMap<UnitId, BTreeSet<Place>> = BTreeMap::new();
        let mut texts: BTreeMap<UnitId, (SourceMap, Vec<u16>)> = BTreeMap::new();
        let mut unowned = false;
        for d in &errors {
            *codes.entry(d.code.clone()).or_default() += 1;
            let Some(&unit) = d.source.as_ref().and_then(|p| by_path.get(p)) else {
                unowned = true;
                continue;
            };
            let (map, text) = texts.entry(unit).or_insert_with(|| {
                let path = live.iter().find(|(u, _)| *u == unit).unwrap().1.clone();
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                (
                    read_map(&PathBuf::from(format!("{}.map", path.display()))),
                    utf16(&text),
                )
            });
            let p = place(map, text, d.pos);
            if d.code.contains("unreported.exception") {
                let caller = match p {
                    Place::Method(m) => s.method_descriptor(m),
                    _ => "class level".to_owned(),
                };
                // The callee: the call whose provenance the diagnostic falls in.
                let prov = d.pos.and_then(|pos| {
                    let pos = u32::try_from(pos).ok()?;
                    match map.innermost(pos, |id| matches!(id, SpanId::Expr(_)))?.id {
                        SpanId::Expr(prov) => Some(prov),
                        _ => None,
                    }
                });
                let callee = prov.and_then(|p| callee_at(program, p)).map(|c| {
                    let throws: Vec<String> = plan
                        .throws(c)
                        .map(|t| {
                            t.printed
                                .iter()
                                .map(|&x| s.type_desc(x).to_owned())
                                .collect()
                        })
                        .unwrap_or_default();
                    format!("{} throws [{}]", s.method_descriptor(c), throws.join(", "))
                });
                unreported.push((
                    caller,
                    d.message.lines().next().unwrap_or("").to_owned(),
                    callee.unwrap_or_else(|| "no call (a throw statement)".to_owned()),
                ));
            }
            per_unit.entry(unit).or_default().insert(p);
        }
        if rounds > ROUNDS {
            // The round after forcing every method still in error: what still fails is
            // removed.
            for unit in per_unit.keys() {
                removed.insert(*unit, format!("errors remain after round {rounds}"));
            }
            break;
        }
        let mut changed = false;
        for (unit, places) in &per_unit {
            let top = plan.unit(*unit).map(dexrs_idioms::UnitPlan::top);
            // Class-level errors: imports re-export the unit with --qualify-all, a header,
            // annotation or declaration error re-exports its class with --erase-class. One
            // that persists after its remedy stays class-level, and the unit is removed
            // when the rounds end.
            let mut remedied = false;
            for p in places {
                match p {
                    Place::Imports => {
                        if let Some(t) = top {
                            remedied |= qualify.insert(t);
                        }
                    }
                    Place::Declaration(c) => remedied |= erase.insert(*c),
                    Place::Method(_) => {}
                }
            }
            if remedied {
                // No method of a unit re-exported this way is forced in this round.
                changed = true;
                continue;
            }
            for p in places {
                if let Place::Method(m) = p {
                    changed |= force.insert(*m);
                }
            }
        }
        if !changed && !unowned {
            // Nothing left to try: the next round would be this one again.
            for unit in per_unit.keys() {
                removed.insert(*unit, format!("errors remain after round {rounds}"));
            }
            break;
        }
        if !changed {
            // Errors no unit owns (javac reports them without a source): nothing compiles.
            for (unit, _) in live_units(&report, &removed, &src) {
                removed.insert(unit, "errors without a source".to_owned());
            }
            break;
        }
    }
    // Step 4: the final round, against the original classes, until no error.
    let final_classes = scratch.join("final");
    let mut compiled_ids: BTreeSet<UnitId> = BTreeSet::new();
    loop {
        rounds += 1;
        let _ = std::fs::remove_dir_all(&final_classes);
        let live = live_units(&report, &removed, &src);
        if live.is_empty() {
            break;
        }
        let by_path: BTreeMap<String, UnitId> = live
            .iter()
            .map(|(u, p)| (p.display().to_string(), *u))
            .collect();
        let sources: Vec<PathBuf> = live.iter().map(|(_, p)| p.clone()).collect();
        let compiled = javacheck(
            jc,
            "compile",
            &JsonValue::object([
                ("sources", path_strs(&sources)),
                ("flags", JsonValue::strs(&flags)),
                (
                    "classpath",
                    path_strs(&[originals.to_path_buf(), android_jar.to_path_buf()]),
                ),
                (
                    "output",
                    JsonValue::str(&final_classes.display().to_string()),
                ),
            ]),
            &mut javac_time,
        );
        let errors = diags(&compiled, "diagnostics");
        if errors.is_empty() {
            compiled_ids = live.iter().map(|(u, _)| *u).collect();
            break;
        }
        let mut any = false;
        for d in &errors {
            *codes.entry(d.code.clone()).or_default() += 1;
            if let Some(&u) = d.source.as_ref().and_then(|p| by_path.get(p)) {
                removed
                    .entry(u)
                    .or_insert_with(|| format!("final round: {}", d.code));
                any = true;
            }
        }
        if !any {
            // Errors no unit owns: nothing compiles.
            for (u, _) in &live {
                removed.insert(*u, "final round: errors without a source".to_owned());
            }
        }
    }
    // Step 5: the outcomes.
    let dotted = |c: ClassId| {
        program
            .get_class_by_id(c)
            .map(|d| crate::dcommon::binary(program, d.ty).replace('/', "."))
            .unwrap_or_default()
    };
    let mut methods = Vec::new();
    let mut classes = Vec::new();
    let mut synthesised_ctors = BTreeSet::new();
    for u in &report.units {
        let ok = compiled_ids.contains(&u.unit);
        for c in &u.classes {
            classes.push((c.name.clone(), ok));
            if c.synthesised_constructor {
                synthesised_ctors.insert(c.name.clone());
            }
        }
        for m in &u.methods {
            methods.push(MethodOutcome {
                name: m.name.clone(),
                class: dotted(m.class),
                tier: m.tier,
                forced: force.contains(&m.method),
                in_denominator: m.in_denominator() && m.hidden.is_none(),
                unit_compiled: ok,
            });
        }
    }
    for r in 1..rounds {
        let _ = std::fs::remove_dir_all(scratch.join(format!("round{r}")));
    }
    SetOutcome {
        set: set.to_owned(),
        variant: variant.name,
        methods,
        classes,
        synthesised_ctors,
        tiers: report.tiers,
        removed: removed
            .iter()
            .map(|(u, why)| {
                (
                    plan.unit(*u).map(|x| dotted(x.top())).unwrap_or_default(),
                    why.clone(),
                )
            })
            .collect(),
        codes,
        unreported,
        final_classes,
        compiled_units: compiled_ids
            .iter()
            .filter_map(|u| plan.unit(*u).map(|x| dotted(x.top())))
            .collect(),
        forced: force.iter().map(|m| s.method_descriptor(*m)).collect(),
        rounds,
        export_time,
        javac_time,
        cached: false,
    }
}
