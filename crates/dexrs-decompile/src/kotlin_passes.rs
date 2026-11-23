//! The Kotlin pass list of `docs/KOTLIN.md` §3.2, which [`PassSets::new`] builds for a
//! Kotlin unit: `COMMON`'s rows as §3.2's table changes them (the rows it replaces left out),
//! the two `KOTLIN` rows placed before `COMMON`'s anonymous classes, the plugin passes whose
//! targets list Kotlin, `dexrs_kotlin`'s rows in §4's order, then the tidy passes; the
//! incremental round's body passes and class-pass names likewise; Kotlin legalise.

use std::collections::BTreeSet;

use dexrs_idioms::{COMMON_ORDER, IdiomTarget, Pass, common_passes};
use dexrs_kotlin::{KotlinRow, RowScope};
use dexrs_plugin::{Hooks, PassScope};

use crate::finish::{PassSets, plugin_passes};

/// The `COMMON` rows a Kotlin unit does not run (`docs/KOTLIN.md` §3.2's table): Kotlin's
/// boxing row of §3.3 replaces "boxing"; §4.9 and §4.10 replace "field initialisers",
/// "constructors" and "constructor prologue".
pub(crate) const REPLACED: &[&str] = &[
    "boxing",
    "field initialisers",
    "constructors",
    "constructor prologue",
];

/// The `COMMON` row before which the early `KOTLIN` rows run.
const EARLY_BEFORE: &str = "anonymous classes";

/// The pass sets of a Kotlin unit.
pub(crate) fn sets(hooks: &Hooks<'_>, tidy: bool) -> PassSets {
    let expr: BTreeSet<&'static str> = dexrs_idioms::expr::passes()
        .iter()
        .map(|p| p.name())
        .collect();
    let mut class: BTreeSet<&'static str> = dexrs_idioms::class::passes()
        .iter()
        .map(|p| p.name())
        .filter(|n| !expr.contains(n) && !REPLACED.contains(n))
        .collect();
    let common: Vec<&'static dyn Pass> = common_passes()
        .into_iter()
        .filter(|p| !REPLACED.contains(&p.name()))
        .collect();
    let rows = dexrs_kotlin::passes();
    let (mut early, late): (Vec<&KotlinRow>, Vec<&KotlinRow>) =
        rows.iter().partition(|r| r.is_early());
    // §3.2 runs the class-lambda row (§4.3) before the suspend-lambda row (§4.2), against
    // the sections' order.
    early.sort_by_key(|r| u8::from(r.section != "4.3"));
    let mut whole: Vec<&'static dyn Pass> = Vec::new();
    let mut bodies: Vec<&'static dyn Pass> = Vec::new();
    let (known, mut unknown): (Vec<&'static dyn Pass>, Vec<&'static dyn Pass>) = common
        .into_iter()
        .partition(|p| COMMON_ORDER.contains(&p.name()));
    for p in known {
        if p.name() == EARLY_BEFORE {
            whole.extend(early.iter().map(|r| r.pass()));
        }
        whole.push(p);
    }
    let plugin = plugin_passes(hooks, IdiomTarget::Kotlin);
    unknown.extend(plugin.iter().map(|&(p, _)| p));
    unknown.sort_by(|a, b| a.name().cmp(b.name()));
    whole.extend(unknown);
    whole.extend(late.iter().map(|r| r.pass()));
    bodies.extend(
        common_passes()
            .into_iter()
            .filter(|p| expr.contains(p.name()) && !REPLACED.contains(&p.name())),
    );
    for &(p, scope) in &plugin {
        match scope {
            PassScope::Body => bodies.push(p),
            PassScope::Class => {
                class.insert(p.name());
            }
        }
    }
    for r in rows {
        match r.scope() {
            RowScope::Body => bodies.push(r.pass()),
            RowScope::Class => {
                class.insert(r.pass().name());
            }
        }
    }
    let tidy = dexrs_idioms::tidy::passes_for(&dexrs_idioms::tidy::IdiomOptions::with_tidy(tidy));
    whole.extend(tidy.iter().copied());
    bodies.extend(tidy);
    PassSets {
        whole,
        bodies,
        class,
        legalise: Some(dexrs_kotlin::legalise()),
    }
}
