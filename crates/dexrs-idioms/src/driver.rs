//! The pass framework: the [`Pass`] trait, the pass lists, and the fixpoint driver of
//! `docs/DECOMPILE.md` §8.
//!
//! The pass list is `COMMON` (every row of the §8 pass table except records and legalise),
//! followed by the target's own list (`JAVA`: records). The two pass modules,
//! [`class`](crate::class) and [`expr`](crate::expr), register their passes; the driver
//! orders them by the table, whatever module they come from: a pass's
//! [`name`](Pass::name) must be its row's name exactly as [`COMMON_ORDER`] and
//! [`JAVA_ORDER`] spell it. A registered pass with any other name runs after the known
//! ones of its list, in name order.
//!
//! [`run_fixpoint`] runs a list in order, repeating it until no pass changes anything, at
//! most [`MAX_ROUNDS`] rounds. Legalise is not in the list: [`run_legalise`] runs it after
//! each fixpoint ([`run_idioms`] does both), and finish runs it again on every body it
//! rebuilds (`docs/DECOMPILE.md` §10).
//!
//! # Fuel
//!
//! The driver charges, before each pass run, one work unit per statement and expression of
//! the unit plus one, so that the idioms' work is bounded by the budget even when every pass
//! is linear and charges nothing itself; a pass whose work grows faster than the unit
//! charges the rest. When a charge fails, the driver's or a pass's, the driver stops and
//! reports it ([`FixpointReport::budget_exhausted`]); the pipeline turns that into the
//! fallback reason `budget` (`docs/DECOMPILE.md` §11). A budget that runs down to exactly
//! zero is not exhausted: a pass that finished every charge finished its work.
//!
//! [`Fuel`] keeps no record of a failed charge, so the driver hands each pass the budget
//! left plus one unit held back: a pass whose charges all succeed leaves at least that unit,
//! and a pass that finds the fuel empty spent the held unit too, which the real budget did
//! not have. A pass therefore sees one unit more in [`Fuel::remaining`] than the budget
//! holds.

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};

use dexrs_ast::{MemberAst, MemberKey, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::MethodId;

use crate::facts::UnitFacts;
use crate::tidy::IdiomOptions;
use crate::walk;

/// One idiom pass: a rewrite of a unit's AST with a pattern and a safety condition
/// (`docs/DECOMPILE.md` §8). A pass that cannot prove its condition leaves the code alone.
///
/// Passes are stateless and shared by every unit, possibly from several threads at once.
pub trait Pass: Send + Sync {
    /// The pass's name: its row of the §8 pass table, as [`COMMON_ORDER`] or [`JAVA_ORDER`]
    /// spells it (or [`LEGALISE`]).
    fn name(&self) -> &'static str;

    /// Runs the pass over `unit` and returns whether it changed something. The pass
    /// charges `fuel` for work beyond one visit of the unit (the driver charges that) and
    /// stops, leaving the unit consistent, when a charge fails.
    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool;

    /// Optional fast path for passes that know the exact [`MethodId`]s whose declaration,
    /// body, or caused synthesised methods they modified. Returning `Some((changed, methods))`
    /// lets the fixpoint driver record changes directly without re-hashing every unchanged
    /// method in `unit`. Returns `None` by default to fall back to [`run`](Self::run) with
    /// full-unit fingerprinting.
    fn run_tracking(
        &self,
        _unit: &mut UnitAst,
        _facts: &UnitFacts<'_>,
        _fuel: &mut Fuel,
    ) -> Option<(bool, Vec<MethodId>)> {
        None
    }

    /// The targets in whose units a plugin pass runs (`docs/KOTLIN.md` §7): only Java's by
    /// default. `dexrs-decompile`'s pass sets filter the plugin passes by it; the built-in
    /// passes are placed by `docs/KOTLIN.md` §3.2, not by this method.
    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Java]
    }
}

/// The most rounds the fixpoint runs.
pub const MAX_ROUNDS: u32 = 8;

/// The rows of `COMMON`, in the order of the pass table of `docs/DECOMPILE.md` §8: the
/// names the passes of both modules report.
pub const COMMON_ORDER: &[&str] = &[
    "inner and local classes",
    "access constructors",
    "accessors",
    "enums",
    "anonymous classes",
    "lambdas",
    "string concat",
    "string switch",
    "enum switch",
    "boxing",
    "compound assignment",
    "array initialisers",
    "class literals",
    "assert",
    "try-with-resources",
    "for loops",
    "for-each",
    "outer access",
    "field initialisers",
    "constructors",
    "constructor prologue",
    "generic casts",
];

/// The rows of the `JAVA` target's own list.
pub const JAVA_ORDER: &[&str] = &["records"];

/// The name of the legalise pass.
pub const LEGALISE: &str = "legalise";

/// The output target, which selects the target's own pass list after `COMMON`.
/// `dexrs-decompile` maps its `OutputTarget` to it (`docs/KOTLIN.md` §3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum IdiomTarget {
    /// Java source (`JAVA`: records).
    Java,
    /// Kotlin source (`docs/KOTLIN.md` §3.2). Its own rows are `dexrs-kotlin`'s `KOTLIN`
    /// passes, which this crate cannot name: `dexrs-decompile`'s pass sets place them, so
    /// [`order`](Self::order) lists none, and the `JAVA` rows (records) do not run.
    Kotlin,
}

impl IdiomTarget {
    /// The row names of the target's own list that this crate registers: `JAVA`'s for
    /// Java, none for Kotlin.
    #[must_use]
    pub const fn order(self) -> &'static [&'static str] {
        match self {
            Self::Java => JAVA_ORDER,
            Self::Kotlin => &[],
        }
    }

    /// The target's name as `--target` spells it: `java` or `kotlin`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Java => "java",
            Self::Kotlin => "kotlin",
        }
    }
}

/// Every registered pass of both modules, legalise excluded.
fn registered() -> Vec<&'static dyn Pass> {
    let mut all = crate::class::passes();
    all.extend(crate::expr::passes());
    all.retain(|p| p.name() != LEGALISE);
    all
}

/// The passes of `all` whose names `order` lists, in its order, then those whose names no
/// list knows (`unknown`), in name order.
fn ordered(all: &[&'static dyn Pass], order: &[&str], unknown: bool) -> Vec<&'static dyn Pass> {
    let known = |n: &str| COMMON_ORDER.contains(&n) || JAVA_ORDER.contains(&n) || n == LEGALISE;
    let mut out: Vec<(usize, &'static str, &'static dyn Pass)> = all
        .iter()
        .filter_map(|p| {
            let n = p.name();
            if let Some(i) = order.iter().position(|o| *o == n) {
                Some((i, n, *p))
            } else if unknown && !known(n) {
                Some((order.len(), n, *p))
            } else {
                None
            }
        })
        .collect();
    // Stable: passes registered under one name keep their registration order.
    out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    out.into_iter().map(|(_, _, p)| p).collect()
}

/// The registered passes of `COMMON`, in table order (passes with names no list knows
/// included, last).
#[must_use]
pub fn common_passes() -> Vec<&'static dyn Pass> {
    ordered(&registered(), COMMON_ORDER, true)
}

/// The registered passes of `target`'s own list, in table order.
#[must_use]
pub fn target_passes(target: IdiomTarget) -> Vec<&'static dyn Pass> {
    ordered(&registered(), target.order(), false)
}

/// The full list for `target`: `COMMON`, then the target's own list.
#[must_use]
pub fn pass_list(target: IdiomTarget) -> Vec<&'static dyn Pass> {
    let mut v = common_passes();
    v.extend(target_passes(target));
    v
}

/// The full list for `target` under `options`: [`pass_list`], then the tidy passes of
/// `docs/DECOMPILE.md` §8.1 ([`tidy::passes_for`](crate::tidy::passes_for)) when
/// [`IdiomOptions::tidy`] is set. Each round runs the §8 passes first and the tidy passes
/// after them; legalise is not in the list.
#[must_use]
pub fn pass_list_with(target: IdiomTarget, options: &IdiomOptions) -> Vec<&'static dyn Pass> {
    let mut v = pass_list(target);
    v.extend(crate::tidy::passes_for(options));
    v
}

/// The legalise pass, once the expression module registers it.
#[must_use]
pub fn legalise_pass() -> Option<&'static dyn Pass> {
    crate::expr::legalise()
}

/// One run of one pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassRun {
    /// The round, from 1 (0 for a legalise run).
    pub round: u32,
    /// The pass.
    pub pass: &'static str,
    /// Whether it reported a change.
    pub changed: bool,
}

/// What a fixpoint (or a legalise run) did to a unit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FixpointReport {
    /// The rounds run.
    pub rounds: u32,
    /// Whether the last round changed nothing (the fixpoint was reached within
    /// [`MAX_ROUNDS`]); `false` when the cap or the budget stopped it.
    pub converged: bool,
    /// Whether the fuel ran out; the pipeline reports the reason `budget`.
    pub budget_exhausted: bool,
    /// Every pass run, in order.
    pub runs: Vec<PassRun>,
    /// For each method whose declaration or body a pass changed (a synthesised method
    /// counts for the member that caused it), the passes that changed it, each once, in the
    /// order of their first change (`docs/DECOMPILE.md` §10, step 4).
    pub changed: BTreeMap<MethodId, Vec<&'static str>>,
}

impl FixpointReport {
    /// Whether some pass changed something.
    #[must_use]
    pub fn any_change(&self) -> bool {
        self.runs.iter().any(|r| r.changed)
    }

    /// Appends `other`'s runs and changes (a legalise run after the fixpoint).
    pub fn absorb(&mut self, other: Self) {
        self.budget_exhausted |= other.budget_exhausted;
        self.runs.extend(other.runs);
        for (m, passes) in other.changed {
            let list = self.changed.entry(m).or_default();
            for p in passes {
                if !list.contains(&p) {
                    list.push(p);
                }
            }
        }
    }
}

/// Fast, deterministic 128-bit non-cryptographic hasher for in-run AST fingerprinting.
///
/// Two independent 64-bit multiplicative accumulators with distinct odd multipliers and bit
/// rotations, cross-mixed and finalized with `SplitMix64` avalanching.
struct FastHash128 {
    h1: u64,
    h2: u64,
}

impl FastHash128 {
    const K1: u64 = 0x517c_c1b7_2722_0a95;
    const K2: u64 = 0x9e37_79b9_7f4a_7c15;
    const M1: u64 = 0xbf58_476d_1ce4_e5b9;
    const M2: u64 = 0x94d0_49bb_1331_11eb;

    #[inline]
    const fn new() -> Self {
        Self {
            h1: 0x243f_6a88_85a3_08d3,
            h2: 0x1319_8a2e_0370_7344,
        }
    }

    #[inline]
    fn mix_word(&mut self, w: u64) {
        self.h1 = (self.h1.rotate_left(5) ^ w).wrapping_mul(Self::K1);
        self.h2 = (self.h2.rotate_left(13) ^ w.wrapping_add(Self::K2)).wrapping_mul(Self::M2);
    }

    #[inline]
    const fn mix64(mut x: u64) -> u64 {
        x = (x ^ (x >> 30)).wrapping_mul(Self::M1);
        x = (x ^ (x >> 27)).wrapping_mul(Self::M2);
        x ^ (x >> 31)
    }

    #[inline]
    const fn finish128(&self) -> u128 {
        let lo = Self::mix64(self.h1 ^ self.h2.rotate_left(29));
        let hi = Self::mix64(self.h2 ^ self.h1.rotate_left(37) ^ Self::K1);
        ((hi as u128) << 64) | (lo as u128)
    }
}

impl Hasher for FastHash128 {
    #[inline]
    fn finish(&self) -> u64 {
        self.finish128() as u64
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for chunk in &mut chunks {
            if let Ok(arr) = <[u8; 8]>::try_from(chunk) {
                self.mix_word(u64::from_le_bytes(arr));
            }
        }
        let rem = chunks.remainder();
        if !rem.is_empty() {
            let mut w = 0u64;
            for (i, &b) in rem.iter().enumerate() {
                w |= u64::from(b) << (i * 8);
            }
            self.mix_word(w);
        }
        self.mix_word(bytes.len() as u64);
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.mix_word(u64::from(i));
    }

    #[inline]
    fn write_u16(&mut self, i: u16) {
        self.mix_word(u64::from(i));
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.mix_word(u64::from(i));
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.mix_word(i);
    }

    #[inline]
    fn write_u128(&mut self, i: u128) {
        self.mix_word(i as u64);
        self.mix_word((i >> 64) as u64);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.mix_word(i as u64);
    }
}

/// Fills `out` with the sorted `(MethodId, u128)` fingerprints of every method of `unit`:
/// a hash of its declaration and body, with the synthesised methods a method caused folded
/// into it in unit order.
fn fill_fingerprints(
    unit: &UnitAst,
    raw: &mut Vec<(MethodId, u32, bool, u128)>,
    out: &mut Vec<(MethodId, u128)>,
) {
    raw.clear();
    out.clear();
    let mut seq: u32 = 0;
    for c in &unit.classes {
        for m in &c.members {
            match m {
                MemberAst::Method(x) => {
                    raw.push((x.id, seq, false, hash_of(x)));
                    seq = seq.wrapping_add(1);
                }
                MemberAst::Synth(s) => {
                    if let MemberKey::Method(cause) = s.cause {
                        raw.push((cause, seq, true, hash_of(s)));
                        seq = seq.wrapping_add(1);
                    }
                }
                MemberAst::Field(_) | MemberAst::Class(_) => {}
            }
        }
    }
    raw.sort_unstable_by_key(|&(id, s, _, _)| (id, s));
    for &(id, _, is_synth, h) in raw.iter() {
        match out.last_mut() {
            Some((prev_id, acc)) if *prev_id == id => {
                *acc = if is_synth {
                    acc.rotate_left(7).wrapping_add(h)
                } else {
                    acc.wrapping_add(h)
                };
            }
            _ => out.push((id, h)),
        }
    }
}

pub(crate) fn hash_of<T: Hash>(x: &T) -> u128 {
    // Only compared within one run; deterministic and collision-resistant over 128 bits.
    let mut h = FastHash128::new();
    x.hash(&mut h);
    h.finish128()
}

/// The statements and expressions of every body and initialiser of `unit`.
fn unit_size(unit: &UnitAst) -> u64 {
    let mut n: u64 = 0;
    let mut add = |k: usize| n = n.saturating_add(k as u64);
    for c in &unit.classes {
        add(c.members.len());
        for m in &c.members {
            match m {
                MemberAst::Method(x) => add(walk::node_count(&x.body.stmts)),
                MemberAst::Synth(s) => add(walk::node_count(&s.body.stmts)),
                MemberAst::Field(f) => {
                    if let Some(e) = &f.init {
                        add(walk::for_each_expr_in(e, &mut |_| {}).nodes);
                    }
                }
                MemberAst::Class(_) => {}
            }
        }
        for k in c.enum_constants_in_order() {
            for a in k.args() {
                add(walk::for_each_expr_in(a, &mut |_| {}).nodes);
            }
        }
    }
    n
}

/// The state of one driver call: the method fingerprints and the report.
struct Runner {
    prints: Vec<(MethodId, u128)>,
    prints_valid: bool,
    scratch: Vec<(MethodId, u128)>,
    raw: Vec<(MethodId, u32, bool, u128)>,
    report: FixpointReport,
}

impl Runner {
    fn new(_unit: &UnitAst, converged: bool) -> Self {
        Self {
            prints: Vec::new(),
            prints_valid: false,
            scratch: Vec::new(),
            raw: Vec::new(),
            report: FixpointReport {
                converged,
                ..FixpointReport::default()
            },
        }
    }

    fn ensure_prints(&mut self, unit: &UnitAst) {
        if self.prints_valid {
            return;
        }
        fill_fingerprints(unit, &mut self.raw, &mut self.prints);
        self.prints_valid = true;
    }

    /// Runs `pass` once, charging the unit's size first, and records the run.
    fn run(
        &mut self,
        pass: &dyn Pass,
        round: u32,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        size: u64,
    ) -> bool {
        if fuel.consume(size.saturating_add(1)).is_err() {
            self.report.budget_exhausted = true;
            return false;
        }
        let left = fuel.remaining();
        let (changed, tracked_methods, ran_out) = if let Some(held) = left.checked_add(1) {
            let mut lent = Fuel::new(held);
            let (changed, tracked_methods) =
                if let Some((ch, methods)) = pass.run_tracking(unit, facts, &mut lent) {
                    (ch, Some(methods))
                } else {
                    self.ensure_prints(unit);
                    (pass.run(unit, facts, &mut lent), None)
                };
            // An empty loan means a charge failed (or took the held unit, which the budget
            // did not have).
            let ran_out = lent.is_exhausted();
            *fuel = Fuel::new(lent.remaining().saturating_sub(1));
            (changed, tracked_methods, ran_out)
        } else {
            // A budget of u64::MAX units is never spent in practice.
            let (changed, tracked_methods) =
                if let Some((ch, methods)) = pass.run_tracking(unit, facts, fuel) {
                    (ch, Some(methods))
                } else {
                    self.ensure_prints(unit);
                    (pass.run(unit, facts, fuel), None)
                };
            (changed, tracked_methods, fuel.is_exhausted())
        };
        self.report.runs.push(PassRun {
            round,
            pass: pass.name(),
            changed,
        });
        if changed {
            if let Some(methods) = tracked_methods {
                for m in methods {
                    let list = self.report.changed.entry(m).or_default();
                    if !list.contains(&pass.name()) {
                        list.push(pass.name());
                    }
                }
                self.prints_valid = false;
            } else {
                fill_fingerprints(unit, &mut self.raw, &mut self.scratch);
                let mut old_idx = 0usize;
                for &(m, h) in &self.scratch {
                    while self.prints.get(old_idx).is_some_and(|&(om, _)| om < m) {
                        old_idx += 1;
                    }
                    let same = self
                        .prints
                        .get(old_idx)
                        .is_some_and(|&(om, oh)| om == m && oh == h);
                    if !same {
                        let list = self.report.changed.entry(m).or_default();
                        if !list.contains(&pass.name()) {
                            list.push(pass.name());
                        }
                    }
                }
                std::mem::swap(&mut self.prints, &mut self.scratch);
            }
        }
        if ran_out {
            self.report.budget_exhausted = true;
        }
        changed
    }
}

/// Runs the fixpoint loop on `unit` and returns the runner (keeping its fingerprints up to
/// date) together with the unit's size if the last round converged without changing it.
fn run_fixpoint_runner(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    passes: &[&dyn Pass],
    fuel: &mut Fuel,
) -> (Runner, Option<u64>) {
    let mut r = Runner::new(unit, false);
    for round in 1..=MAX_ROUNDS {
        r.report.rounds = round;
        let size = unit_size(unit);
        let mut any = false;
        for pass in passes {
            any |= r.run(*pass, round, unit, facts, fuel, size);
            if r.report.budget_exhausted {
                return (r, None);
            }
        }
        if !any {
            r.report.converged = true;
            return (r, Some(size));
        }
    }
    (r, None)
}

/// Runs `passes` over `unit` in order, repeating the list until a round changes nothing,
/// at most [`MAX_ROUNDS`] rounds, and stops early when `fuel` runs out. Deterministic: the
/// order is the list's and nothing depends on hashing order.
pub fn run_fixpoint(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    passes: &[&dyn Pass],
    fuel: &mut Fuel,
) -> FixpointReport {
    if passes.is_empty() {
        return FixpointReport {
            converged: true,
            ..FixpointReport::default()
        };
    }
    run_fixpoint_runner(unit, facts, passes, fuel).0.report
}

/// Runs the fixpoint of `passes` over `unit` followed by `legalise` (using [`legalise_pass`]
/// when `None`), reusing the fixpoint runner's scratch buffers and unit size (while refreshing
/// fingerprints before `legalise` so any `kotlin_log` mutation from a pass returning `false`
/// cannot leak into `legalise_report.changed`). Returns `(fixpoint_report, legalise_report)`
/// with the exact same reports and budget accounting as calling [`run_fixpoint`] and
/// [`run_legalise`]/[`run_legalise_with`] separately.
pub fn run_fixpoint_and_legalise(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    passes: &[&dyn Pass],
    legalise: Option<&dyn Pass>,
    fixpoint_fuel: &mut Fuel,
    legalise_fuel: &mut Fuel,
    run_legalise_on_exhausted: bool,
) -> (FixpointReport, FixpointReport) {
    let legal: Option<&dyn Pass> = match legalise {
        Some(p) => Some(p),
        None => legalise_pass().map(|p| p as &dyn Pass),
    };
    if passes.is_empty() {
        let fp = FixpointReport {
            converged: true,
            ..FixpointReport::default()
        };
        let leg = match legal {
            Some(p) => run_legalise_with(unit, facts, p, legalise_fuel),
            None => FixpointReport {
                converged: true,
                ..FixpointReport::default()
            },
        };
        return (fp, leg);
    }
    let (mut r, last_size) = run_fixpoint_runner(unit, facts, passes, fixpoint_fuel);
    let fp_report = std::mem::take(&mut r.report);
    if fp_report.budget_exhausted && !run_legalise_on_exhausted {
        return (
            fp_report,
            FixpointReport {
                converged: true,
                ..FixpointReport::default()
            },
        );
    }
    let Some(pass) = legal else {
        return (
            fp_report,
            FixpointReport {
                converged: true,
                ..FixpointReport::default()
            },
        );
    };
    r.report = FixpointReport {
        converged: true,
        ..FixpointReport::default()
    };
    r.prints_valid = false;
    let size = last_size.unwrap_or_else(|| unit_size(unit));
    r.run(pass, 0, unit, facts, legalise_fuel, size);
    (fp_report, r.report)
}

/// Runs Java's legalise once over `unit` (no-op when the expression module registers none).
pub fn run_legalise(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> FixpointReport {
    let Some(pass) = legalise_pass() else {
        return FixpointReport {
            converged: true,
            ..FixpointReport::default()
        };
    };
    run_legalise_with(unit, facts, pass, fuel)
}

/// Runs the legalise pass `pass` once over `unit`, as [`run_legalise`] runs Java's: the
/// driver charges the unit's size first and records the run in round 0
/// (`docs/KOTLIN.md` §3.2). Finish calls it with `dexrs-kotlin`'s Kotlin legalise for a
/// Kotlin unit wherever it calls [`run_legalise`] for a Java one.
pub fn run_legalise_with(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    pass: &dyn Pass,
    fuel: &mut Fuel,
) -> FixpointReport {
    let mut r = Runner::new(unit, true);
    let size = unit_size(unit);
    r.run(pass, 0, unit, facts, fuel, size);
    r.report
}

/// The idioms of `docs/DECOMPILE.md` §1 for one unit: the fixpoint of `target`'s §8 list
/// ([`pass_list`], without the tidy passes), then legalise (skipped when the fixpoint ran out
/// of fuel). [`run_idioms_with`] runs the tidy passes too.
pub fn run_idioms(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    target: IdiomTarget,
    fuel: &mut Fuel,
) -> FixpointReport {
    let passes = pass_list(target);
    run_list(unit, facts, &passes, fuel)
}

/// The idioms for one unit under `options`: the fixpoint of [`pass_list_with`] (the §8
/// passes, then the tidy passes when [`IdiomOptions::tidy`] is set), then legalise (skipped
/// when the fixpoint ran out of fuel).
pub fn run_idioms_with(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    target: IdiomTarget,
    options: &IdiomOptions,
    fuel: &mut Fuel,
) -> FixpointReport {
    let passes = pass_list_with(target, options);
    run_list(unit, facts, &passes, fuel)
}

/// The fixpoint of `passes`, then legalise unless the fuel ran out.
fn run_list(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    passes: &[&dyn Pass],
    fuel: &mut Fuel,
) -> FixpointReport {
    if passes.is_empty() {
        let mut report = FixpointReport {
            converged: true,
            ..FixpointReport::default()
        };
        let legal = run_legalise(unit, facts, fuel);
        report.absorb(legal);
        return report;
    }
    let (mut r, last_size) = run_fixpoint_runner(unit, facts, passes, fuel);
    if !r.report.budget_exhausted {
        if let Some(pass) = legalise_pass() {
            let size = last_size.unwrap_or_else(|| unit_size(unit));
            r.run(pass, 0, unit, facts, fuel, size);
        }
    }
    r.report
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Named(&'static str);

    impl Pass for Named {
        fn name(&self) -> &'static str {
            self.0
        }

        fn run(&self, _: &mut UnitAst, _: &UnitFacts<'_>, _: &mut Fuel) -> bool {
            false
        }
    }

    static FOR_LOOPS: Named = Named("for loops");
    static LAMBDAS: Named = Named("lambdas");
    static RECORDS: Named = Named("records");
    static ACCESSORS: Named = Named("accessors");
    static UNKNOWN_B: Named = Named("zz other");
    static UNKNOWN_A: Named = Named("aa other");
    static LEGAL: Named = Named(LEGALISE);

    #[test]
    fn passes_run_in_table_order_whatever_module_registers_them() {
        let all: Vec<&'static dyn Pass> = vec![
            &FOR_LOOPS, &UNKNOWN_B, &RECORDS, &LAMBDAS, &UNKNOWN_A, &ACCESSORS, &LEGAL,
        ];
        let names = |v: Vec<&'static dyn Pass>| v.iter().map(|p| p.name()).collect::<Vec<_>>();
        assert_eq!(
            names(ordered(&all, COMMON_ORDER, true)),
            ["accessors", "lambdas", "for loops", "aa other", "zz other"]
        );
        assert_eq!(
            names(ordered(&all, IdiomTarget::Java.order(), false)),
            ["records"]
        );
    }

    #[test]
    fn a_pass_runs_in_java_units_unless_it_says_otherwise() {
        assert_eq!(FOR_LOOPS.targets(), &[IdiomTarget::Java]);
        assert!(IdiomTarget::Kotlin.order().is_empty());
        assert_eq!(IdiomTarget::Java.order(), JAVA_ORDER);
        assert_eq!(IdiomTarget::Kotlin.name(), "kotlin");
        // The Kotlin list of this crate is COMMON's: records do not run.
        assert!(
            pass_list(IdiomTarget::Kotlin)
                .iter()
                .all(|p| !JAVA_ORDER.contains(&p.name()))
        );
    }

    #[test]
    fn the_table_lists_every_row_once() {
        assert_eq!(COMMON_ORDER.len(), 22);
        let mut all: Vec<&str> = COMMON_ORDER.iter().chain(JAVA_ORDER).copied().collect();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 23);
        assert!(!all.contains(&LEGALISE));
        // The registries are empty until the pass modules fill them.
        assert!(
            pass_list(IdiomTarget::Java)
                .iter()
                .all(|p| COMMON_ORDER.contains(&p.name()) || JAVA_ORDER.contains(&p.name()))
        );
    }

    #[test]
    fn fast_hash_128_is_deterministic_and_avalanched() {
        assert_eq!(hash_of(&"hello world"), hash_of(&"hello world"));
        assert_eq!(hash_of(&42u64), hash_of(&42u64));

        // Distinct values, prefixes, lengths, and trailing zero bytes produce distinct hashes.
        let samples: &[&[u8]] = &[
            b"",
            b"\0",
            b"\0\0",
            b"a",
            b"b",
            b"ab",
            b"ba",
            b"abcdefg",
            b"abcdefgh",
            b"abcdefgh\0",
            b"abcdefghi",
            b"0123456789abcdef",
            b"0123456789abcdeg",
        ];
        let mut seen = std::collections::BTreeSet::new();
        for s in samples {
            let h = hash_of(s);
            assert_ne!(h >> 64, 0, "upper 64 bits should be populated");
            assert_ne!(h as u64, 0, "lower 64 bits should be populated");
            assert!(seen.insert(h), "collision on sample {s:?}");
        }

        // Tuples with different partitions do not collide.
        assert_ne!(hash_of(&("ab", "c")), hash_of(&("a", "bc")));
        assert_ne!(hash_of(&(1u32, 2u32)), hash_of(&(2u32, 1u32)));
        assert_ne!(hash_of(&0u128), hash_of(&1u128));
        assert_ne!(hash_of(&0u128), hash_of(&(1u128 << 64)));
    }

    #[test]
    fn fill_fingerprints_folds_methods_and_synths_in_unit_order() {
        use dexrs_ast::{ClassAst, JType, MethodAst, MethodKind, SynthMethodAst};
        use dexrs_model::{AccessFlags, ClassId, TypeId};

        let mut c = ClassAst::new(ClassId(0), TypeId(0), AccessFlags::PUBLIC);
        let m1 = MethodAst::new(
            MethodId(5),
            MethodKind::Static,
            AccessFlags::STATIC,
            JType::VOID,
        );
        let m2 = MethodAst::new(
            MethodId(2),
            MethodKind::Static,
            AccessFlags::STATIC,
            JType::INT,
        );
        let mut s = SynthMethodAst::new(
            "helper".into(),
            MemberKey::Method(MethodId(5)),
            AccessFlags::STATIC,
            JType::VOID,
        );
        s.body.stmts.push(dexrs_ast::Stmt::Return(None));
        let h_m1 = hash_of(&m1);
        let h_m2 = hash_of(&m2);
        let h_s = hash_of(&s);
        // Put synth after m1 and m2 out of MethodId order to test sorting + folding.
        c.members = vec![
            MemberAst::Method(m1),
            MemberAst::Method(m2),
            MemberAst::Synth(s),
        ];
        let unit = UnitAst::new(ClassId(0), vec![c]);
        let mut raw = Vec::new();
        let mut out = Vec::new();
        fill_fingerprints(&unit, &mut raw, &mut out);
        assert_eq!(
            out,
            vec![
                (MethodId(2), h_m2),
                (MethodId(5), h_m1.rotate_left(7).wrapping_add(h_s)),
            ]
        );
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn run_fixpoint_and_legalise_does_not_leak_false_returning_log_mutations() {
        use dexrs_ast::{ClassAst, JType, KLog, MethodAst, MethodKind, Stmt};
        use dexrs_model::{AccessFlags, ClassId, Program, TypeId};

        use dexrs_types::UnitSignatures;

        use crate::plan::{Plan, PlanParts, UnitId};

        struct LogOnly;
        impl Pass for LogOnly {
            fn name(&self) -> &'static str {
                "log only"
            }

            fn run(&self, unit: &mut UnitAst, _: &UnitFacts<'_>, _: &mut Fuel) -> bool {
                if let Some(MemberAst::Method(m)) = unit.classes[0].members.first_mut() {
                    m.kotlin_log
                        .push(("log only", KLog::Refused("note".into())));
                }
                false
            }
        }

        struct TouchSecond;
        impl Pass for TouchSecond {
            fn name(&self) -> &'static str {
                "touch second"
            }

            fn run(&self, unit: &mut UnitAst, _: &UnitFacts<'_>, _: &mut Fuel) -> bool {
                if let Some(MemberAst::Method(m)) = unit.classes[0].members.get_mut(1) {
                    m.body.stmts.push(Stmt::Return(None));
                    return true;
                }
                false
            }
        }

        let make_unit = || {
            let mut c = ClassAst::new(ClassId(0), TypeId(0), AccessFlags::PUBLIC);
            c.members = vec![
                MemberAst::Method(MethodAst::new(
                    MethodId(1),
                    MethodKind::Static,
                    AccessFlags::STATIC,
                    JType::VOID,
                )),
                MemberAst::Method(MethodAst::new(
                    MethodId(2),
                    MethodKind::Static,
                    AccessFlags::STATIC,
                    JType::VOID,
                )),
            ];
            UnitAst::new(ClassId(0), vec![c])
        };

        let mut program = Program::new();
        program.finish().unwrap();
        let plan = Plan::new(&program, PlanParts::default()).unwrap();
        let sigs = UnitSignatures::default();
        let lift_other = |_: MethodId| None;
        let facts = UnitFacts {
            program: &program,
            plan: &plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift_other,
            unit: UnitId(0),
        };

        let passes: &[&dyn Pass] = &[&LogOnly];
        let mut u_combined = make_unit();
        let mut fp_fuel_a = Fuel::new(100_000);
        let mut leg_fuel_a = Fuel::new(100_000);
        let (fp_a, leg_a) = run_fixpoint_and_legalise(
            &mut u_combined,
            &facts,
            passes,
            Some(&TouchSecond),
            &mut fp_fuel_a,
            &mut leg_fuel_a,
            false,
        );

        let mut u_sep = make_unit();
        let mut fp_fuel_b = Fuel::new(100_000);
        let mut leg_fuel_b = Fuel::new(100_000);
        let fp_b = run_fixpoint(&mut u_sep, &facts, passes, &mut fp_fuel_b);
        let leg_b = run_legalise_with(&mut u_sep, &facts, &TouchSecond, &mut leg_fuel_b);

        assert_eq!(fp_a, fp_b);
        assert_eq!(leg_a, leg_b);
        assert!(
            !leg_a.changed.contains_key(&MethodId(1)),
            "kotlin_log mutation from false-returning pass leaked into legalise_report.changed"
        );
        assert_eq!(leg_a.changed.get(&MethodId(2)), Some(&vec!["touch second"]));
    }
}
