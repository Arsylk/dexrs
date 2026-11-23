//! The `verify` section of `report.json` (`docs/VERIFY.md` §8): the units' verdicts summed in
//! unit order.

use std::collections::BTreeMap;

use dexrs_json::JsonValue;
use dexrs_model::MethodId;

use crate::{Checked, UnitVerdicts, Unverified, Verdict, VerifyMode};

/// The counts of one target and tier, or of the hidden members.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Counts {
    checked: u64,
    accepted: u64,
    accepted_canonical: u64,
    rejected: u64,
    budget: u64,
    no_lowering: u64,
}

impl Counts {
    fn add(&mut self, v: &Verdict) {
        self.checked += 1;
        match v {
            Verdict::Accepted => self.accepted += 1,
            Verdict::AcceptedCanonical => self.accepted_canonical += 1,
            Verdict::Rejected(_) => self.rejected += 1,
            Verdict::Unverified(Unverified::Budget) => self.budget += 1,
            Verdict::Unverified(Unverified::NoLowering(_)) => self.no_lowering += 1,
        }
    }

    fn to_json(self) -> JsonValue {
        JsonValue::object([
            ("checked", num(self.checked)),
            ("accepted", num(self.accepted)),
            ("accepted_canonical", num(self.accepted_canonical)),
            ("rejected", num(self.rejected)),
            (
                "unverified",
                JsonValue::object([
                    ("budget", num(self.budget)),
                    ("no_lowering", num(self.no_lowering)),
                ]),
            ),
            ("rejection_rate", rate(self.rejected, self.checked)),
        ])
    }
}

/// One rejected method, as the report lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RejectedEntry {
    method: MethodId,
    name: String,
    kind: Box<str>,
    original: Box<str>,
    printed: Box<str>,
    passes: Vec<&'static str>,
}

/// The `verify` section of `report.json`, summed over the units in unit order
/// ([`add`](Self::add)) and written by [`to_json`](Self::to_json).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VerifyReport {
    mode: VerifyMode,
    /// Per target (`java`, `kotlin`) and tier (1, 2).
    tiers: BTreeMap<(&'static str, u8), Counts>,
    rejections: BTreeMap<Box<str>, u64>,
    coroutine_checks: BTreeMap<u8, u64>,
    /// Per pass: methods changed, rejected, unverified.
    passes: BTreeMap<&'static str, (u64, u64, u64)>,
    absorbed: Counts,
    regenerated: Counts,
    param_check_added: u64,
    rejected: Vec<RejectedEntry>,
}

impl VerifyReport {
    /// An empty report of a run in `mode`.
    #[must_use]
    pub fn new(mode: VerifyMode) -> Self {
        Self {
            mode,
            ..Self::default()
        }
    }

    /// Adds one unit's verdicts; `name` gives a method's report name (its descriptor).
    pub fn add(&mut self, unit: &UnitVerdicts, name: &dyn Fn(MethodId) -> String) {
        let target = if unit.kotlin { "kotlin" } else { "java" };
        self.param_check_added = self
            .param_check_added
            .saturating_add(unit.param_check_added);
        for v in &unit.methods {
            match v.checked {
                Checked::Printed(t) => self
                    .tiers
                    .entry((target, t.number()))
                    .or_default()
                    .add(&v.verdict),
                Checked::Absorbed => self.absorbed.add(&v.verdict),
                Checked::Regenerated => self.regenerated.add(&v.verdict),
            }
            for &p in &v.passes {
                let e = self.passes.entry(p).or_default();
                e.0 += 1;
                match &v.verdict {
                    Verdict::Rejected(_) => e.1 += 1,
                    Verdict::Unverified(_) => e.2 += 1,
                    Verdict::Accepted | Verdict::AcceptedCanonical => {}
                }
            }
            if let Verdict::Rejected(r) = &v.verdict {
                *self.rejections.entry(r.kind.clone()).or_default() += 1;
                if let Some(c) = r.coroutine_check {
                    *self.coroutine_checks.entry(c).or_default() += 1;
                }
                self.rejected.push(RejectedEntry {
                    method: v.method,
                    name: name(v.method),
                    kind: r.kind.clone(),
                    original: r.original.clone(),
                    printed: r.printed.clone(),
                    passes: v.passes.clone(),
                });
            }
        }
    }

    /// The section as JSON, deterministic: targets, tiers, kinds and passes in name order,
    /// rejected methods in `MethodId` order.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let mut targets: Vec<(String, JsonValue)> = Vec::new();
        for target in ["java", "kotlin"] {
            let tiers: Vec<(String, JsonValue)> = [1u8, 2]
                .iter()
                .map(|&t| {
                    let c = self.tiers.get(&(target, t)).copied().unwrap_or_default();
                    (t.to_string(), c.to_json())
                })
                .collect();
            targets.push((target.to_owned(), JsonValue::Object(tiers)));
        }
        let mut rejected = self.rejected.clone();
        rejected.sort_by_key(|r| r.method);
        JsonValue::object([
            ("mode", JsonValue::str(self.mode.name())),
            ("targets", JsonValue::Object(targets)),
            (
                "rejections",
                JsonValue::object(
                    self.rejections
                        .iter()
                        .map(|(k, v)| (k.to_string(), num(*v))),
                ),
            ),
            (
                "coroutine_checks",
                JsonValue::object((1u8..=3).map(|c| {
                    (
                        c.to_string(),
                        num(self.coroutine_checks.get(&c).copied().unwrap_or(0)),
                    )
                })),
            ),
            (
                "passes",
                JsonValue::object(self.passes.iter().map(|(p, (changed, rej, unv))| {
                    (
                        (*p).to_owned(),
                        JsonValue::object([
                            ("changed", num(*changed)),
                            ("rejected", num(*rej)),
                            ("unverified", num(*unv)),
                        ]),
                    )
                })),
            ),
            (
                "hidden",
                JsonValue::object([
                    ("absorbed", self.absorbed.to_json()),
                    ("regenerated", self.regenerated.to_json()),
                ]),
            ),
            ("param_check_added", num(self.param_check_added)),
            (
                "rejected",
                JsonValue::Array(
                    rejected
                        .iter()
                        .map(|r| {
                            JsonValue::object([
                                ("method", JsonValue::str(&r.name)),
                                ("kind", JsonValue::str(&r.kind)),
                                ("original", JsonValue::str(&r.original)),
                                ("printed", JsonValue::str(&r.printed)),
                                ("passes", JsonValue::strs(r.passes.iter())),
                            ])
                        })
                        .collect(),
                ),
            ),
        ])
    }
}

fn num(n: u64) -> JsonValue {
    JsonValue::Number(n.to_string())
}

/// `part / whole` with four decimals, `0.0000` for an empty whole.
fn rate(part: u64, whole: u64) -> JsonValue {
    if whole == 0 {
        return JsonValue::Number("0.0000".to_owned());
    }
    let scaled = u128::from(part) * 10_000 / u128::from(whole);
    JsonValue::Number(format!("{}.{:04}", scaled / 10_000, scaled % 10_000))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MethodVerdict, Rejection};
    use dexrs_ast::Tier;

    #[test]
    fn rates_have_four_decimals() {
        assert_eq!(rate(0, 0).to_json(), "0.0000");
        assert_eq!(rate(1, 3).to_json(), "0.3333");
        assert_eq!(rate(3, 3).to_json(), "1.0000");
    }

    #[test]
    fn verdicts_sum_per_target_tier_kind_and_pass() {
        let mut r = VerifyReport::new(VerifyMode::Report);
        let unit = UnitVerdicts {
            kotlin: true,
            methods: vec![
                MethodVerdict {
                    method: MethodId(2),
                    checked: Checked::Printed(Tier::Expression),
                    verdict: Verdict::Rejected(Rejection {
                        kind: "value".into(),
                        original: "b0".into(),
                        printed: "s1".into(),
                        coroutine_check: Some(2),
                    }),
                    passes: vec!["lambdas"],
                },
                MethodVerdict {
                    method: MethodId(1),
                    checked: Checked::Printed(Tier::Statement),
                    verdict: Verdict::Accepted,
                    passes: vec!["lambdas"],
                },
                MethodVerdict {
                    method: MethodId(3),
                    checked: Checked::Absorbed,
                    verdict: Verdict::Unverified(Unverified::Budget),
                    passes: Vec::new(),
                },
            ],
            param_check_added: 2,
        };
        r.add(&unit, &|m| format!("m{}", m.0));
        let j = r.to_json();
        let k1 = j
            .get("targets")
            .and_then(|t| t.get("kotlin"))
            .and_then(|t| t.get("1"));
        assert_eq!(
            k1.and_then(|c| c.get("rejected"))
                .and_then(JsonValue::as_u64),
            Some(1)
        );
        assert_eq!(
            k1.and_then(|c| c.get("rejection_rate"))
                .map(JsonValue::to_json),
            Some("1.0000".to_owned())
        );
        let lambdas = j.get("passes").and_then(|p| p.get("lambdas"));
        assert_eq!(
            lambdas
                .and_then(|p| p.get("changed"))
                .and_then(JsonValue::as_u64),
            Some(2)
        );
        assert_eq!(
            j.get("param_check_added").and_then(JsonValue::as_u64),
            Some(2)
        );
        assert_eq!(
            j.get("coroutine_checks")
                .and_then(|c| c.get("2"))
                .and_then(JsonValue::as_u64),
            Some(1)
        );
        assert_eq!(j.get("rejected").map(|r| r.items().len()), Some(1));
        assert_eq!(
            j.get("mode").and_then(JsonValue::as_string).as_deref(),
            Some("report")
        );
    }
}
