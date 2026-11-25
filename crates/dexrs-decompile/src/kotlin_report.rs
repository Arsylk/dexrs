//! The `kotlin` section of `report.json` (`docs/KOTLIN.md` §6.2, §6.3), written under
//! `--target kotlin` only, after `stage` and before `verify` and `timings`, so a Java run's
//! `report.json` stays byte-identical.

use std::collections::BTreeMap;

use dexrs_ast::{KLog, MemberAst, Tier, UnitAst};
use dexrs_idioms::UnitId;
use dexrs_json::JsonValue;
use dexrs_kotlin::{CandidateCounts, Construct, JudgedCensus, KotlinPlanned, OwnerSet, judge_unit};
use dexrs_model::{MethodId, Program};

/// Per-unit Kotlin accounting carried on [`UnitOutput`](crate::UnitOutput) and
/// [`UnitSummary`](crate::UnitSummary) under `--target kotlin` (`None` under `--target java`).
#[derive(Clone, Debug, Default)]
pub struct KotlinUnitSummary {
    /// Whether this unit printed as Kotlin (`false` for a Java unit or Java-fallback unit).
    pub is_kotlin: bool,
    /// Pass log entries collected from `ClassAst::kotlin_log` and `MethodAst::kotlin_log` in
    /// unit order (`docs/KOTLIN.md` §6.2, §8).
    pub kotlin_log: Vec<(&'static str, KLog)>,
    /// Census judgement of this unit (includes `concat` program count for every unit under
    /// `--target kotlin`, and candidate construct judgements for candidate units;
    /// `docs/KOTLIN.md` §6.3).
    pub judged_census: JudgedCensus,
    /// Methods whose state machine `kir_of` inverted (`docs/KOTLIN.md` §3.1).
    pub coroutines_inverted: u64,
    /// Methods whose `kir_of` output failed `ir::verify_with` (a bug, `kotlin-ir: verify`).
    pub coroutines_verify_failed: u64,
    /// Parameters accepted as `param-check-added` (§4.8, §11 D6).
    pub param_check_added: u64,
}

impl KotlinUnitSummary {
    /// Collects the Kotlin accounting of `unit` from its final AST `ast` at the end of finish.
    #[must_use]
    #[allow(
        clippy::too_many_arguments,
        reason = "the per-unit Kotlin accounting inputs from driver::unit_output"
    )]
    pub(crate) fn collect(
        program: &Program<'_>,
        planned: &KotlinPlanned,
        unit: UnitId,
        ast: &UnitAst,
        is_kotlin: bool,
        tiers: &BTreeMap<MethodId, Tier>,
        coroutines_inverted: u64,
        coroutines_verify_failed: u64,
    ) -> Self {
        let mut kotlin_log = Vec::new();
        for c in &ast.classes {
            kotlin_log.extend(c.kotlin_log.iter().cloned());
            for m in &c.members {
                if let MemberAst::Method(m) = m {
                    kotlin_log.extend(m.kotlin_log.iter().cloned());
                }
            }
        }
        let is_candidate = planned.units.is_candidate(unit);
        let entries = planned.units.unit_census(unit);
        let owners = planned.units.owners(unit);
        let string_ty = program.symbols().lookup_type("Ljava/lang/String;");
        let judged_census = judge_unit(
            entries,
            ast,
            planned.program.runtime(),
            string_ty,
            is_candidate,
            is_kotlin,
            owners,
            &|m| tiers.get(&m).is_some_and(|&t| t >= Tier::Listing),
        );
        let param_check_added = kotlin_log
            .iter()
            .filter(|(pass, entry)| *pass == "missing check" && matches!(entry, KLog::Rewrite))
            .count() as u64;
        Self {
            is_kotlin,
            kotlin_log,
            judged_census,
            coroutines_inverted,
            coroutines_verify_failed,
            param_check_added,
        }
    }
}

/// Per-pass rewrite and refusal counts aggregated from `kotlin_log`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PassLogSummary {
    /// Times the pass rewrote a construct.
    pub rewrites: u64,
    /// Refusals by reason.
    pub refusals: BTreeMap<String, u64>,
}

/// One construct's census row as `report.json` writes it (`docs/KOTLIN.md` §6.3).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CensusRowReport {
    /// Instances in the whole program.
    pub program: u64,
    /// Instances in candidate units (`rewritten + kotlin_not_rewritten + sum(java)`).
    pub candidate: u64,
    /// Rewritten in Kotlin units.
    pub rewritten: u64,
    /// Not rewritten in Kotlin units.
    pub kotlin_not_rewritten: u64,
    /// In Java-fallback candidate units, grouped by owner set.
    pub java: BTreeMap<OwnerSet, u64>,
}

/// The `kotlin` section of `report.json` (`docs/KOTLIN.md` §6.2, §6.3).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KotlinReport {
    /// `--kotlin-lib` jars in CLI order, each as `(path, hex sha256)`.
    pub libraries: Vec<(String, String)>,
    /// Units printed as Kotlin across the whole program.
    pub kotlin_units: u64,
    /// Units printed as Java across the whole program.
    pub java_units: u64,
    /// Java-fallback candidate units by their first reason.
    pub fallbacks: Vec<(String, u64)>,
    /// Runtime map report rows, in `RuntimeRole::ALL` order: `(role, member, call_sites)`.
    pub runtime_map: Vec<(&'static str, String, u64)>,
    /// Per-pass rewrites and refusals from `kotlin_log`.
    pub passes: BTreeMap<String, PassLogSummary>,
    /// Candidate unit counts (`units`, `kotlin`, `java`).
    pub candidates: CandidateCounts,
    /// Census rows in construct order (including `concat`).
    pub census: Vec<(&'static str, CensusRowReport)>,
    /// Coroutine state machines inverted by `kir_of`.
    pub coroutines_inverted: u64,
    /// Coroutine inversions discarded for failing `ir::verify_with`.
    pub coroutines_verify_failed: u64,
    /// Coroutine refusals in candidate units by reason.
    pub coroutines_refused: BTreeMap<String, u64>,
    /// `param-check-added` count (`docs/KOTLIN.md` §4.8, §11 D6).
    pub param_check_added: u64,
}

impl KotlinReport {
    /// Builds the `kotlin` section from `program`, `planned` and the per-unit summaries in
    /// `UnitId` order.
    #[must_use]
    pub(crate) fn build(
        program: &Program<'_>,
        planned: &KotlinPlanned,
        units: &[(UnitId, Option<&KotlinUnitSummary>)],
    ) -> Self {
        let kp = &planned.program;
        let ku = &planned.units;
        let libraries = kp
            .library()
            .jars()
            .iter()
            .map(|(p, hash)| (p.display().to_string(), hex_sha256(hash)))
            .collect();
        let mut kotlin_units = 0u64;
        let mut java_units = 0u64;
        let mut passes: BTreeMap<String, PassLogSummary> = BTreeMap::new();
        let mut coroutines_inverted = 0u64;
        let mut coroutines_verify_failed = 0u64;
        let mut param_check_added = 0u64;
        let mut judged = JudgedCensus::default();

        for &(_, summary) in units {
            let Some(s) = summary else {
                java_units += 1;
                continue;
            };
            if s.is_kotlin {
                kotlin_units += 1;
            } else {
                java_units += 1;
            }
            coroutines_inverted = coroutines_inverted.saturating_add(s.coroutines_inverted);
            coroutines_verify_failed =
                coroutines_verify_failed.saturating_add(s.coroutines_verify_failed);
            param_check_added = param_check_added.saturating_add(s.param_check_added);
            for (pass, entry) in &s.kotlin_log {
                let slot = passes.entry((*pass).to_owned()).or_default();
                match entry {
                    KLog::Rewrite => slot.rewrites += 1,
                    KLog::Refused(why) => {
                        *slot.refusals.entry(why.to_string()).or_default() += 1;
                    }
                }
            }
            judged.add(&s.judged_census);
        }

        let mut coroutines_refused: BTreeMap<String, u64> = BTreeMap::new();
        for &(uid, _) in units {
            if let Some(lang) = ku.language(uid) {
                for r in &lang.reasons {
                    if let Some(rest) = r.as_str().strip_prefix("coroutine:") {
                        let key = rest.trim().to_owned();
                        *coroutines_refused.entry(key).or_default() += 1;
                    }
                }
            }
        }

        let runtime_map = kp
            .runtime()
            .report(program)
            .into_iter()
            .map(|r| (r.role, r.member, r.call_sites))
            .collect();
        let mut census: Vec<(&'static str, CensusRowReport)> =
            Vec::with_capacity(Construct::ALL.len());
        for &c in Construct::ALL {
            let jc = judged.get(c);
            let (prog, cand) = if c == Construct::Concat {
                (judged.concat_program(), judged.concat_candidate())
            } else {
                (ku.census().program(c), ku.census().candidate(c))
            };
            census.push((
                c.key(),
                CensusRowReport {
                    program: prog,
                    candidate: cand,
                    rewritten: jc.rewritten,
                    kotlin_not_rewritten: jc.kotlin_not_rewritten,
                    java: jc.java.clone(),
                },
            ));
        }

        Self {
            libraries,
            kotlin_units,
            java_units,
            fallbacks: ku.fallback_counts(),
            runtime_map,
            passes,
            candidates: ku.counts(),
            census,
            coroutines_inverted,
            coroutines_verify_failed,
            coroutines_refused,
            param_check_added,
        }
    }

    /// Serialises the section as deterministic JSON (`docs/KOTLIN.md` §6.2, §6.3).
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let libraries = JsonValue::Array(
            self.libraries
                .iter()
                .map(|(p, h)| {
                    JsonValue::object([("path", JsonValue::str(p)), ("sha256", JsonValue::str(h))])
                })
                .collect(),
        );
        let units = JsonValue::object([
            ("kotlin", num(self.kotlin_units)),
            ("java", num(self.java_units)),
        ]);
        let fallbacks = JsonValue::Object(
            self.fallbacks
                .iter()
                .map(|(k, v)| (k.clone(), num(*v)))
                .collect(),
        );
        let runtime_map = JsonValue::Object(
            self.runtime_map
                .iter()
                .map(|(role, member, sites)| {
                    (
                        (*role).to_owned(),
                        JsonValue::object([
                            ("member", JsonValue::str(member)),
                            ("call_sites", num(*sites)),
                        ]),
                    )
                })
                .collect(),
        );
        let passes = JsonValue::Object(
            self.passes
                .iter()
                .map(|(name, p)| {
                    let refusals = JsonValue::Object(
                        p.refusals
                            .iter()
                            .map(|(r, n)| (r.clone(), num(*n)))
                            .collect(),
                    );
                    (
                        name.clone(),
                        JsonValue::object([("rewrites", num(p.rewrites)), ("refusals", refusals)]),
                    )
                })
                .collect(),
        );
        let candidates = JsonValue::object([
            ("units", num(self.candidates.units)),
            ("kotlin", num(self.candidates.kotlin)),
            ("java", num(self.candidates.java)),
        ]);
        let census = JsonValue::Object(
            self.census
                .iter()
                .map(|(k, row)| {
                    let java = JsonValue::Object(
                        row.java
                            .iter()
                            .map(|(owners, n)| (owners.to_string(), num(*n)))
                            .collect(),
                    );
                    (
                        (*k).to_owned(),
                        JsonValue::object([
                            ("program", num(row.program)),
                            ("candidate", num(row.candidate)),
                            ("rewritten", num(row.rewritten)),
                            ("kotlin_not_rewritten", num(row.kotlin_not_rewritten)),
                            ("java", java),
                        ]),
                    )
                })
                .collect(),
        );
        let coroutines = JsonValue::object([
            ("inverted", num(self.coroutines_inverted)),
            ("verify_failed", num(self.coroutines_verify_failed)),
            (
                "refused",
                JsonValue::Object(
                    self.coroutines_refused
                        .iter()
                        .map(|(r, n)| (r.clone(), num(*n)))
                        .collect(),
                ),
            ),
        ]);
        JsonValue::object([
            ("target", JsonValue::str("kotlin")),
            ("libraries", libraries),
            ("units", units),
            ("fallbacks", fallbacks),
            ("runtime_map", runtime_map),
            ("passes", passes),
            ("candidates", candidates),
            ("census", census),
            ("coroutines", coroutines),
            ("param_check_added", num(self.param_check_added)),
        ])
    }
}

fn num(n: u64) -> JsonValue {
    JsonValue::Number(n.to_string())
}

fn hex_sha256(bytes: &[u8; 32]) -> String {
    use std::fmt::Write as _;
    let mut s = String::with_capacity(64);
    for &b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}
