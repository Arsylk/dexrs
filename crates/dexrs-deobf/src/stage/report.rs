//! The stage's section of `report.json` (`docs/DEOBF.md` §12.3), in a fixed key order:
//!
//! - `assumptions`: the four assumptions of §4.1 no scan can check, with the number of
//!   removals and of init-purity decisions that rest on the framework-initialisation one;
//! - `folds`: the fold records by category (constant, helper call, JDK call, ...);
//! - `refusals`: the refusals by reason, every method's together;
//! - `outcomes`: how many methods the stage cleaned, left unchanged or refused, by reason;
//! - `facts`: what the facts report about themselves: whether they ran out of fuel, the
//!   unscanned methods and the fields and classes they disabled, the unresolved writes and
//!   the fields each poisoned, the classes whose `during(D)` unresolved reflection or a
//!   framework callback enlarged (with the instruction and the methods it added), the facts'
//!   own `clinit-order` refusals, and the methods that construct class loaders or call
//!   `loadDex`;
//! - `would_fold`: the sites the assumption modes would fold, by mode, and §11.2's discards;
//! - `methods`: per method the stage cleaned or refused (or that has sites an assumption mode
//!   would fold), its outcome and its record's counts.
//!
//! The helper's identity and the plugin's options are not here: `export` writes them at the
//! top level. Everything is deterministic: methods in `MethodId` order, reasons and modes in
//! name order.

use std::collections::BTreeMap;

use dexrs_model::{MethodId, Program};
use dexrs_plugin::json::JsonValue;
use dexrs_plugin::{FoldKind, MethodOutcome, StageMethod, StageReport};

use super::FRAMEWORK_INIT_KEY;
use crate::facts::EvalFacts;
use crate::options::DeobfOptions;

/// The assumptions of §4.1, as the report states them.
const ASSUMPTIONS: [&str; 4] = [
    "native code and JNI write no field the facts treat as immutable and create no instance of a program class without running one of its constructors",
    "code loaded at run time (DexClassLoader, PathClassLoader, InMemoryDexClassLoader, DexFile.loadDex) writes no such field and calls nothing the facts do not see",
    "the program does not observe the identity of a string the stage folded outside the method that folds it",
    "the program observes no effect of a framework class's initialisation other than its linkage errors",
];

/// The stage's section of `report.json` from every method's outcome and record, in
/// `MethodId` order, and the facts.
#[must_use]
pub fn stage_report(
    program: &Program<'_>,
    facts: &EvalFacts,
    methods: &[(MethodId, StageMethod<'_>)],
    opts: &DeobfOptions,
) -> StageReport {
    let s = program.symbols();
    let n = |x: u64| JsonValue::int(i64::try_from(x).unwrap_or(i64::MAX));
    let mut folds: BTreeMap<FoldKind, u64> = BTreeMap::new();
    let mut refusals: BTreeMap<&str, u64> = BTreeMap::new();
    let mut outcomes: BTreeMap<&str, u64> = BTreeMap::new();
    let mut would_fold: BTreeMap<&str, u64> = BTreeMap::new();
    let mut framework_removals: u64 = 0;
    let mut listed = Vec::new();
    for (m, sm) in methods {
        let r = sm.record;
        *outcomes.entry(sm.outcome.name()).or_default() += 1;
        for f in &r.folds {
            *folds.entry(f.kind).or_default() += 1;
        }
        let mut refused: u64 = 0;
        for (&reason, &k) in &r.refusals {
            if reason == FRAMEWORK_INIT_KEY {
                framework_removals += u64::from(k);
                continue;
            }
            *refusals.entry(reason).or_default() += u64::from(k);
            refused += u64::from(k);
        }
        for w in &r.would_fold {
            *would_fold.entry(w.mode).or_default() += 1;
        }
        if sm.outcome == MethodOutcome::Unchanged && r.would_fold.is_empty() {
            continue;
        }
        let kinds = |pred: &dyn Fn(FoldKind) -> bool| {
            r.folds.iter().filter(|f| pred(f.kind)).count() as u64
        };
        listed.push(JsonValue::object([
            ("method", JsonValue::str(&s.method_descriptor(*m))),
            ("outcome", JsonValue::str(sm.outcome.name())),
            (
                "folds",
                n(kinds(&|k| k != FoldKind::Removal && k != FoldKind::Branch)),
            ),
            ("branches", n(kinds(&|k| k == FoldKind::Branch))),
            ("removals", n(kinds(&|k| k == FoldKind::Removal))),
            ("refusals", n(refused)),
            ("would_fold", n(r.would_fold.len() as u64)),
        ]));
    }
    let mut report = StageReport::new();
    report.set(
        "assumptions",
        JsonValue::object([
            ("stated", JsonValue::strs(ASSUMPTIONS)),
            ("framework_init_removals", n(framework_removals)),
            ("framework_init_purity", n(facts.framework_init_decisions())),
        ]),
    );
    report.set(
        "folds",
        JsonValue::object(
            FoldKind::ALL
                .into_iter()
                .map(|k| (k.name(), n(folds.get(&k).copied().unwrap_or(0)))),
        ),
    );
    report.set(
        "refusals",
        JsonValue::object(refusals.iter().map(|(k, v)| (*k, n(*v)))),
    );
    report.set(
        "outcomes",
        JsonValue::object(outcomes.iter().map(|(k, v)| (*k, n(*v)))),
    );
    let method = |m: MethodId| JsonValue::str(&s.method_descriptor(m));
    let class = |t: dexrs_model::TypeId| JsonValue::str(s.type_desc(t));
    report.set(
        "facts",
        JsonValue::object([
            ("exhausted", JsonValue::Bool(facts.exhausted())),
            (
                "unscanned",
                JsonValue::Array(
                    facts
                        .unscanned()
                        .map(|(m, why)| {
                            JsonValue::object([
                                ("method", method(m)),
                                ("reason", JsonValue::str(why.name())),
                            ])
                        })
                        .collect(),
                ),
            ),
            ("disabled_fields", n(facts.disabled_fields())),
            ("disabled_classes", n(facts.disabled_classes())),
            (
                "unresolved_writes",
                JsonValue::Array(
                    facts
                        .unresolved_writes()
                        .iter()
                        .map(|w| {
                            JsonValue::object([
                                ("method", method(w.method)),
                                ("at", n(u64::from(w.at.0))),
                                ("fields", n(w.fields)),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "during_enlargements",
                JsonValue::Array(
                    facts
                        .enlargements()
                        .iter()
                        .map(|e| {
                            JsonValue::object([
                                ("class", class(e.class)),
                                ("method", method(e.method)),
                                ("at", n(u64::from(e.at.0))),
                                ("cause", JsonValue::str(e.cause.name())),
                                ("added", n(e.added)),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "clinit_order",
                JsonValue::Array(
                    facts
                        .clinit_order_refusals()
                        .iter()
                        .map(|c| {
                            JsonValue::object([
                                ("class", class(c.class)),
                                (
                                    "field",
                                    c.field.map_or(JsonValue::Null, |f| {
                                        JsonValue::str(&s.field_descriptor(f))
                                    }),
                                ),
                                (
                                    "site",
                                    c.site.map_or(JsonValue::Null, |(m, at)| {
                                        JsonValue::object([
                                            ("method", method(m)),
                                            ("at", n(u64::from(at.0))),
                                        ])
                                    }),
                                ),
                                ("detail", JsonValue::str(c.detail)),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "class_loaders",
                JsonValue::Array(facts.loader_methods().map(method).collect()),
            ),
        ]),
    );
    report.set(
        "would_fold",
        JsonValue::object([
            (
                "sites",
                JsonValue::object(would_fold.iter().map(|(k, v)| (*k, n(*v)))),
            ),
            ("appended_key_discards", n(0)),
        ]),
    );
    report.set("methods", JsonValue::Array(listed));
    let _ = opts;
    report
}
