//! The second call of the Kotlin plan (`docs/KOTLIN.md` §1.2, §1.3, §2.1, §6.2, §6.3):
//! unit languages with the fallback repetition to a fixpoint, file groups, candidate units
//! with every failing reason and their owner sets, per-unit modes, and the census.

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use dexrs_ast::{ConcatMode, GroupId, JvmDefaultMode};
use dexrs_idioms::{DeclRefs, KotlinPlan, RefKey, UnitId, UnitPlan};
use dexrs_ir::{BlockId, Fuel, InvokeKind, InvokeTarget, Op, Terminator, ValueId};
use dexrs_model::{ClassDef, ClassId, Enclosing, MethodId, Program, Subtype, TypeId};
use rayon::prelude::*;

/// Dense O(1) mapping from `ClassId` to its owning `UnitId`.
#[derive(Clone, Debug, Default)]
pub(crate) struct ClassUnitMap(Vec<Option<UnitId>>);

impl ClassUnitMap {
    pub(crate) fn from_units(units: &[UnitPlan]) -> Self {
        let mut max_idx = 0usize;
        for u in units {
            for &cid in u.classes() {
                max_idx = max_idx.max(cid.index().saturating_add(1));
            }
        }
        let mut table = vec![None; max_idx];
        for (i, u) in units.iter().enumerate() {
            let uid = UnitId(u32::try_from(i).unwrap_or(u32::MAX));
            for &cid in u.classes() {
                if let Some(slot) = table.get_mut(cid.index()) {
                    *slot = Some(uid);
                }
            }
        }
        Self(table)
    }

    #[inline]
    pub(crate) fn get(&self, cid: ClassId) -> Option<UnitId> {
        self.0.get(cid.index()).copied().flatten()
    }

    #[cfg(test)]
    pub(crate) fn insert(&mut self, cid: ClassId, uid: UnitId) {
        let idx = cid.index();
        if idx >= self.0.len() {
            self.0.resize(idx.saturating_add(1), None);
        }
        if let Some(slot) = self.0.get_mut(idx) {
            *slot = Some(uid);
        }
    }
}

#[inline]
fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|c| c.load(Ordering::Relaxed))
}

use super::census::{self, Census, CensusEntry};
use super::facts::RESUME_BEFORE_INVOKE;
use super::index::MemberDeclKind;
use super::runtime::{ResolvedBy, RoleResolution, RuntimeRole};
use super::{KotlinProgram, LiftOther, StrippedKotlinMode, shape};
use crate::cx::{KotlinRefusal, OwnerSet, PlanCx};
use crate::km::{KmModality, KmVisibility};
use crate::metadata::KotlinMetadata;

/// The decided language of one candidate unit (`docs/KOTLIN.md` §6.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitLanguage {
    /// `true` when the unit prints as Kotlin, `false` when it falls back to Java.
    pub kotlin: bool,
    /// Every failing condition of `docs/KOTLIN.md` §6.2, in §6.2's order; empty when
    /// [`kotlin`](Self::kotlin) is `true`.
    pub reasons: Vec<KotlinRefusal>,
}

/// Summary counts of candidate units (`report.json`'s `kotlin.candidates`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CandidateCounts {
    /// Total candidate units (top-level class passes §1.2's metadata test).
    pub units: u64,
    /// Candidate units printing as Kotlin.
    pub kotlin: u64,
    /// Candidate units falling back to Java.
    pub java: u64,
}

/// The second call's result (`docs/KOTLIN.md` §2.1): final unit languages, owner sets, file
/// groups, per-unit Kotlin modes and the census.
#[derive(Clone, Debug)]
pub struct KotlinUnits {
    unit_count: usize,
    is_kotlin: Vec<bool>,
    languages: Vec<Option<UnitLanguage>>,
    owners: Vec<OwnerSet>,
    groups: Vec<u32>,
    group_members: BTreeMap<u32, Vec<UnitId>>,
    jvm_default: Vec<JvmDefaultMode>,
    concat: Vec<ConcatMode>,
    modules: Vec<Box<str>>,
    census: Census,
    unit_census: Vec<Vec<CensusEntry>>,
}

impl KotlinUnits {
    /// Number of units in the plan.
    #[must_use]
    pub const fn unit_count(&self) -> usize {
        self.unit_count
    }

    /// Whether unit `u` prints as Kotlin (its final language after §1.2's repetition).
    #[must_use]
    pub fn is_kotlin_unit(&self, u: UnitId) -> bool {
        self.is_kotlin.get(u.index()).copied().unwrap_or(false)
    }

    /// Whether unit `u` is a candidate unit (top-level class passes §1.2's metadata test).
    #[must_use]
    pub fn is_candidate(&self, u: UnitId) -> bool {
        self.languages.get(u.index()).is_some_and(Option::is_some)
    }

    /// The language decision and reasons of `u`; `Some` for candidate units, `None` for
    /// non-candidates.
    #[must_use]
    pub fn language(&self, u: UnitId) -> Option<&UnitLanguage> {
        self.languages.get(u.index())?.as_ref()
    }

    /// The owner set of a Java candidate unit (`OwnerSet::EMPTY` for Kotlin units and
    /// non-candidates).
    #[must_use]
    pub fn owners(&self, u: UnitId) -> OwnerSet {
        self.owners
            .get(u.index())
            .copied()
            .unwrap_or(OwnerSet::EMPTY)
    }

    /// The file group id of `u` (the group's least `UnitId::0`, `docs/KOTLIN.md` §1.3).
    #[must_use]
    pub fn group_of(&self, u: UnitId) -> u32 {
        self.groups.get(u.index()).copied().unwrap_or(u.0)
    }

    /// The units belonging to file group `g`, in ascending `UnitId` order.
    #[must_use]
    pub fn group_members(&self, g: u32) -> &[UnitId] {
        self.group_members.get(&g).map_or(&[], Vec::as_slice)
    }

    /// All file groups, keyed by group id (each group's least `UnitId::0`).
    #[must_use]
    pub fn groups(&self) -> &BTreeMap<u32, Vec<UnitId>> {
        &self.group_members
    }

    /// The plan-time census totals (program and candidate counts per construct).
    #[must_use]
    pub fn census(&self) -> &Census {
        &self.census
    }

    /// The census entries of unit `u` to be judged at the end of `finish`.
    #[must_use]
    pub fn unit_census(&self, u: UnitId) -> &[CensusEntry] {
        self.unit_census.get(u.index()).map_or(&[], Vec::as_slice)
    }

    /// The JVM-default mode recorded for unit `u` (`docs/KOTLIN.md` §4.1).
    #[must_use]
    pub fn jvm_default_mode(&self, u: UnitId) -> JvmDefaultMode {
        self.jvm_default
            .get(u.index())
            .copied()
            .unwrap_or(JvmDefaultMode::Enable)
    }

    /// The string-concatenation mode recorded for unit `u` (`docs/KOTLIN.md` §4.7).
    #[must_use]
    pub fn concat_mode(&self, u: UnitId) -> ConcatMode {
        self.concat
            .get(u.index())
            .copied()
            .unwrap_or(ConcatMode::Indy)
    }

    /// The Kotlin module name recorded for unit `u` (`docs/KOTLIN.md` §5.1).
    #[must_use]
    pub fn module_name(&self, u: UnitId) -> &str {
        self.modules
            .get(u.index())
            .map_or(crate::DEFAULT_MODULE_NAME, |s| s.as_ref())
    }

    /// Candidate unit summary counts (`units`, `kotlin`, `java`).
    #[must_use]
    pub fn counts(&self) -> CandidateCounts {
        let mut c = CandidateCounts::default();
        for lang in self.languages.iter().flatten() {
            c.units += 1;
            if lang.kotlin {
                c.kotlin += 1;
            } else {
                c.java += 1;
            }
        }
        c
    }

    /// Java candidate units counted by their first reason (in `docs/KOTLIN.md` §6.2's order),
    /// formatted as `kotlin: java fallback: <reason>`, sorted by reason.
    #[must_use]
    pub fn fallback_counts(&self) -> Vec<(String, u64)> {
        let mut map: BTreeMap<String, u64> = BTreeMap::new();
        for lang in self.languages.iter().flatten() {
            if !lang.kotlin {
                let key = lang.reasons.first().map_or_else(
                    || "kotlin: java fallback: unknown".to_owned(),
                    KotlinRefusal::reason,
                );
                *map.entry(key).or_insert(0) += 1;
            }
        }
        map.into_iter().collect()
    }

    /// Java candidate units counted by their [`OwnerSet`], in stage order.
    #[must_use]
    pub fn owner_counts(&self) -> Vec<(OwnerSet, u64)> {
        let mut map: BTreeMap<OwnerSet, u64> = BTreeMap::new();
        for (i, lang) in self.languages.iter().enumerate() {
            if lang.as_ref().is_some_and(|l| !l.kotlin) {
                let set = self.owners.get(i).copied().unwrap_or(OwnerSet::EMPTY);
                *map.entry(set).or_insert(0) += 1;
            }
        }
        map.into_iter().collect()
    }
}

/// The complete Kotlin plan (`KotlinProgram` + `KotlinUnits`), which implements
/// [`dexrs_idioms::KotlinPlan`] and is what `Plan::kotlin` holds.
#[derive(Clone, Debug)]
pub struct KotlinPlanned {
    /// First call's result: metadata index, library metadata, runtime map, pass facts.
    pub program: KotlinProgram,
    /// Second call's result: unit languages, owner sets, file groups, census.
    pub units: KotlinUnits,
}

impl KotlinPlan for KotlinPlanned {
    fn is_kotlin_unit(&self, unit: UnitId) -> bool {
        self.units.is_kotlin_unit(unit)
    }

    fn file_group(&self, unit: UnitId) -> GroupId {
        GroupId(self.units.group_of(unit))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The second call of the Kotlin plan (`docs/KOTLIN.md` §1.2, §1.3, §2.1, §6.2, §6.3):
/// evaluates every §6.2 condition on every candidate unit in `UnitId` order, repeats
/// cross-unit fallbacks to a fixpoint, computes owner sets as a least fixpoint, forms file
/// groups and computes the census.
///
/// `units[i]` is `UnitId(i)`. `added_refs` is `StagePlan::added_refs` when an IR stage ran.
pub fn languages(
    kp: &KotlinProgram,
    program: &Program<'_>,
    units: &[UnitPlan],
    added_refs: Option<&DeclRefs>,
    lift_other: LiftOther<'_>,
    fuel: &mut Fuel,
) -> KotlinUnits {
    languages_cancellable(kp, program, units, added_refs, lift_other, fuel, None).unwrap_or_else(
        || KotlinUnits {
            unit_count: units.len(),
            is_kotlin: vec![false; units.len()],
            languages: vec![None; units.len()],
            owners: vec![OwnerSet::EMPTY; units.len()],
            groups: (0..units.len())
                .map(|i| u32::try_from(i).unwrap_or(u32::MAX))
                .collect(),
            group_members: BTreeMap::new(),
            jvm_default: vec![JvmDefaultMode::Enable; units.len()],
            concat: vec![ConcatMode::Indy; units.len()],
            modules: vec![crate::DEFAULT_MODULE_NAME.into(); units.len()],
            census: Census::default(),
            unit_census: vec![Vec::new(); units.len()],
        },
    )
}

/// Cancellable variant of [`languages`]. Returns `None` if `cancel` becomes `true` before
/// planning finishes; when `cancel` is `None` or never triggered, produces bit-for-bit identical
/// output to [`languages`] regardless of thread count.
pub fn languages_cancellable(
    kp: &KotlinProgram,
    program: &Program<'_>,
    units: &[UnitPlan],
    added_refs: Option<&DeclRefs>,
    lift_other: LiftOther<'_>,
    fuel: &mut Fuel,
    cancel: Option<&AtomicBool>,
) -> Option<KotlinUnits> {
    if is_cancelled(cancel) {
        return None;
    }
    let n = units.len();
    let class_to_unit = ClassUnitMap::from_units(units);

    // 1. Identify candidate units and module names.
    let is_candidate: Vec<bool> = match kp.options().stripped {
        StrippedKotlinMode::Off => units.iter().map(|u| kp.is_kotlin_class(u.top())).collect(),
        StrippedKotlinMode::Auto | StrippedKotlinMode::All => {
            let strong_class = collect_structural_kotlin_classes(kp, program);
            units
                .iter()
                .map(|u| {
                    kp.is_kotlin_class(u.top())
                        || (kp.metadata_error(u.top()).is_none()
                            && is_structural_kotlin_unit(u, &strong_class))
                })
                .collect()
        }
    };
    let modules: Vec<Box<str>> = units.iter().map(|u| unit_module_name(kp, u)).collect();
    let mut is_kotlin: Vec<bool> = is_candidate.clone();
    let mut reasons: Vec<Vec<KotlinRefusal>> = vec![Vec::new(); n];
    let mut owner_deps: Vec<BTreeSet<UnitId>> = vec![BTreeSet::new(); n];

    // 2. Multi-file facade validation (§1.3).
    let (mf_refusals, mf_budget_exhausted) =
        check_multifile_facades(kp, program, &class_to_unit, lift_other, fuel);
    if is_cancelled(cancel) {
        return None;
    }

    // 3. Precompute cross-unit composable and singleton-holder dependencies in parallel.
    //    (Cross-unit suspend dependencies are recorded directly in Round 0 from the units
    //    actually read by `coroutines::plan_check` and `coroutines::suspend_fns_plan_check`,
    //    `docs/KOTLIN.md` §1.2, §6.2.)
    let mut suspend_deps: Vec<Vec<UnitId>> = vec![Vec::new(); n];
    let per_unit_deps: Vec<(Vec<ClassId>, Vec<UnitId>)> = units
        .par_iter()
        .enumerate()
        .map(|(i, u)| {
            if is_cancelled(cancel) {
                return (Vec::new(), Vec::new());
            }
            let uid = UnitId(u32::try_from(i).unwrap_or(u32::MAX));
            let cand = is_candidate.get(i).copied().unwrap_or(false);
            let mut c_deps = Vec::new();
            let mut called_holders = Vec::new();
            for &cid in u.classes() {
                let Some(def) = program.get_class_by_id(cid) else {
                    continue;
                };
                for m in &def.methods {
                    if m.code.is_none() {
                        continue;
                    }
                    for (_, callee, _) in program.callees(m.id) {
                        // Singleton holder getter calls (recorded for ALL units, Java included, §4.4).
                        if let Some(holder) = kp.facts().holder_of_getter(callee) {
                            called_holders.push(holder);
                        }
                        if !cand {
                            continue;
                        }
                        // Composable calls.
                        if kp.facts().is_composable(callee) {
                            if let Some((c_def, _)) = shape::method_def(program, callee) {
                                if let Some(target_u) = class_to_unit.get(c_def.id) {
                                    if target_u != uid {
                                        c_deps.push(target_u);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            called_holders.sort_unstable();
            called_holders.dedup();
            if cand {
                c_deps.sort_unstable();
                c_deps.dedup();
            }
            (called_holders, c_deps)
        })
        .collect();
    if is_cancelled(cancel) {
        return None;
    }

    // For every singleton holder class, which units (candidate OR plain Java) call its getters.
    let mut holder_users: BTreeMap<ClassId, BTreeSet<UnitId>> = BTreeMap::new();
    // Per-unit index of singleton holders whose getters the unit calls (removes O(n * H) scans).
    let mut unit_called_holders: Vec<Vec<ClassId>> = Vec::with_capacity(n);
    let mut composable_deps: Vec<Vec<UnitId>> = Vec::with_capacity(n);
    for (i, (called_holders, c_deps)) in per_unit_deps.into_iter().enumerate() {
        let uid = UnitId(u32::try_from(i).unwrap_or(u32::MAX));
        for &holder in &called_holders {
            holder_users.entry(holder).or_default().insert(uid);
        }
        unit_called_holders.push(called_holders);
        composable_deps.push(c_deps);
    }

    // Also include singleton-holder references from `added_refs` (when an IR stage ran).
    if let Some(refs) = added_refs {
        for (&holder_cid, holder) in kp.facts().singleton_holders() {
            for g in &holder.getters {
                for &from_cid in refs.of(RefKey::Method(g.getter)) {
                    if let Some(uid) = class_to_unit.get(from_cid) {
                        holder_users.entry(holder_cid).or_default().insert(uid);
                        if let Some(slot) = unit_called_holders.get_mut(uid.index()) {
                            if !slot.contains(&holder_cid) {
                                slot.push(holder_cid);
                                slot.sort_unstable();
                            }
                        }
                    }
                }
            }
        }
    }

    // 4. Round 0: run all §6.2 checks on every candidate unit in parallel, then fold fuel
    //    deterministically in UnitId order. `is_kotlin` is read-only throughout Round 0, so any
    //    unit whose sequential remaining fuel stays `>= spent_total + method_cap` produces output
    //    mathematically identical to the sequential loop; if fuel ever runs tight, the remaining
    //    tail is re-evaluated sequentially with the exact remaining budget.
    let mut remaining = *fuel;
    let initial_avail = remaining.remaining();
    let method_cap = kp.options().budgets.method;

    let parallel_round0: Vec<Option<Round0UnitOut>> = units
        .par_iter()
        .enumerate()
        .map(|(i, u)| {
            if !is_candidate.get(i).copied().unwrap_or(false) || is_cancelled(cancel) {
                return None;
            }
            let uid = UnitId(u32::try_from(i).unwrap_or(u32::MAX));
            let unit_mod = modules
                .get(i)
                .map_or(crate::DEFAULT_MODULE_NAME, Box::as_ref);
            let called = unit_called_holders.get(i).map_or(&[][..], Vec::as_slice);
            let mfr = mf_refusals.get(&uid).map(Vec::as_slice);
            Some(eval_round0_unit(
                kp,
                program,
                u,
                uid,
                unit_mod,
                &class_to_unit,
                &is_kotlin,
                added_refs,
                lift_other,
                called,
                mfr,
                mf_budget_exhausted,
                initial_avail,
                method_cap,
            ))
        })
        .collect();
    if is_cancelled(cancel) {
        return None;
    }

    let mut fallback_from: Option<usize> = None;
    for (i, out_opt) in parallel_round0.into_iter().enumerate() {
        let Some(out) = out_opt else {
            continue;
        };
        if remaining.is_exhausted()
            || remaining.remaining() < out.spent_total.saturating_add(method_cap)
        {
            fallback_from = Some(i);
            break;
        }
        let _ = remaining.consume(out.spent_total);
        commit_round0_unit(i, out, &mut suspend_deps, &mut owner_deps, &mut reasons);
    }

    if let Some(start_i) = fallback_from {
        for (i, u) in units.iter().enumerate().skip(start_i) {
            if !is_candidate.get(i).copied().unwrap_or(false) {
                continue;
            }
            if is_cancelled(cancel) {
                return None;
            }
            let uid = UnitId(u32::try_from(i).unwrap_or(u32::MAX));
            let unit_mod = modules
                .get(i)
                .map_or(crate::DEFAULT_MODULE_NAME, Box::as_ref);
            let called = unit_called_holders.get(i).map_or(&[][..], Vec::as_slice);
            let mfr = mf_refusals.get(&uid).map(Vec::as_slice);
            let out = eval_round0_unit(
                kp,
                program,
                u,
                uid,
                unit_mod,
                &class_to_unit,
                &is_kotlin,
                added_refs,
                lift_other,
                called,
                mfr,
                mf_budget_exhausted,
                remaining.remaining(),
                method_cap,
            );
            let _ = remaining.consume(out.spent_total);
            commit_round0_unit(i, out, &mut suspend_deps, &mut owner_deps, &mut reasons);
        }
    }

    for ((&cand, kt), rs) in is_candidate.iter().zip(&mut is_kotlin).zip(&reasons) {
        if cand {
            *kt = rs.is_empty();
        }
    }

    // 5. Repeat cross-unit fallbacks until fixpoint (§1.2) via a reverse-dependency worklist
    // in O(V + E) time, deterministic in UnitId order and charged to `remaining`.
    propagate_fallbacks(
        kp,
        n,
        &class_to_unit,
        &is_candidate,
        &suspend_deps,
        &composable_deps,
        &holder_users,
        &mut is_kotlin,
        &mut reasons,
        &mut owner_deps,
        &mut remaining,
    );
    *fuel = remaining;
    if is_cancelled(cancel) {
        return None;
    }

    // 6. Owner sets: exact least fixpoint over all Java candidate units (§6.3) in O(V + E).
    let owners = compute_owner_sets(n, &is_candidate, &is_kotlin, &reasons, &owner_deps);

    // 7. File groups (§1.3).
    let (groups, group_members) = build_file_groups(kp, program, units, &is_kotlin);

    // 8. Per-unit Kotlin modes (propagated across file groups for JVM-default and concat modes).
    let jvm_default = compute_jvm_default_modes(kp, program, units, &group_members, cancel)?;
    let concat = compute_concat_modes(
        program,
        units,
        &is_kotlin,
        &group_members,
        lift_other,
        fuel,
        cancel,
    )?;
    if is_cancelled(cancel) {
        return None;
    }

    // 9. Census (§6.3).
    let (census, unit_census) = census::compute(
        program,
        kp.index(),
        kp.runtime(),
        kp.facts(),
        units,
        &class_to_unit,
        &is_candidate,
    );

    let languages = is_candidate
        .iter()
        .zip(&is_kotlin)
        .zip(reasons)
        .map(|((&cand, &kt), rs)| {
            cand.then_some(UnitLanguage {
                kotlin: kt,
                reasons: rs,
            })
        })
        .collect();

    Some(KotlinUnits {
        unit_count: n,
        is_kotlin,
        languages,
        owners,
        groups,
        group_members,
        jvm_default,
        concat,
        modules,
        census,
        unit_census,
    })
}

struct Round0UnitOut {
    read_units: Vec<UnitId>,
    unit_named_java: Vec<UnitId>,
    unit_reasons: Vec<KotlinRefusal>,
    spent_total: u64,
}

fn commit_round0_unit(
    i: usize,
    out: Round0UnitOut,
    suspend_deps: &mut [Vec<UnitId>],
    owner_deps: &mut [BTreeSet<UnitId>],
    reasons: &mut [Vec<KotlinRefusal>],
) {
    if !out.read_units.is_empty() {
        if let Some(slot) = suspend_deps.get_mut(i) {
            slot.extend(out.read_units);
            slot.sort_unstable();
            slot.dedup();
        }
    }
    if let Some(deps) = owner_deps.get_mut(i) {
        for dep in out.unit_named_java {
            deps.insert(dep);
        }
    }
    if let Some(slot) = reasons.get_mut(i) {
        let mut combined = out.unit_reasons;
        for r in std::mem::take(slot) {
            push_reason(&mut combined, r);
        }
        *slot = combined;
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_round0_unit(
    kp: &KotlinProgram,
    program: &Program<'_>,
    u: &UnitPlan,
    uid: UnitId,
    unit_mod: &str,
    class_to_unit: &ClassUnitMap,
    is_kotlin: &[bool],
    added_refs: Option<&DeclRefs>,
    lift_other: LiftOther<'_>,
    called_holders: &[ClassId],
    mf_refusals: Option<&[KotlinRefusal]>,
    mf_budget_exhausted: bool,
    fuel_avail: u64,
    method_cap: u64,
) -> Round0UnitOut {
    let unit_of = |c: ClassId| class_to_unit.get(c);
    let mut local_rem = Fuel::new(fuel_avail);
    let queried: Mutex<Vec<UnitId>> = Mutex::new(Vec::new());
    let lang_fn = |other: UnitId| {
        if let Ok(mut q) = queried.lock() {
            q.push(other);
        }
        is_kotlin.get(other.index()).copied().unwrap_or(false)
    };

    let mut any_exhausted = local_rem.is_exhausted();
    let mut unit_named_java: Vec<UnitId> = Vec::new();
    let mut unit_reasons: Vec<KotlinRefusal> = Vec::new();

    // (1) No Kotlin form (§1.2, §5.1, §5.2).
    for &cid in u.classes() {
        if let Some(r) = check_kotlin_form(
            kp,
            program,
            cid,
            u.top(),
            uid,
            class_to_unit,
            unit_mod,
            lift_other,
            &mut local_rem,
        ) {
            push_reason(&mut unit_reasons, r);
        }
        if local_rem.is_exhausted() {
            any_exhausted = true;
        }
        if let Some(r) = check_value_class_form(kp, program, cid, u.classes()) {
            push_reason(&mut unit_reasons, r);
        }
    }

    let mut run_capped =
        |f: &mut dyn FnMut(&PlanCx<'_>) -> Option<KotlinRefusal>| -> Option<KotlinRefusal> {
            let cap = local_rem.remaining().min(method_cap);
            let sub_cx = PlanCx::new(
                program,
                kp,
                &lang_fn,
                &unit_of,
                added_refs,
                lift_other,
                Fuel::new(cap),
            );
            let res = f(&sub_cx);
            let spent = cap.saturating_sub(sub_cx.fuel_left());
            let _ = local_rem.consume(spent);
            if sub_cx.exhausted() {
                any_exhausted = true;
            }
            unit_named_java.extend(sub_cx.take_named_java());
            res
        };

    // (2) Coroutines: state-machine classes, suspend functions without a machine + E6 checks.
    if let Ok(mut q) = queried.lock() {
        q.clear();
    }
    for &cid in u.classes() {
        if kp.facts().machine(cid).is_some() {
            if let Some(r) = run_capped(&mut |cx| crate::coroutines::plan_check(cx, cid)) {
                push_reason(&mut unit_reasons, r);
            }
        }
        if let Some(r) = run_capped(&mut |cx| crate::coroutines::suspend_fns_plan_check(cx, cid)) {
            push_reason(&mut unit_reasons, r);
        }
    }
    let mut read_units = queried
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default();
    read_units.retain(|&o| o != uid);

    // (3) `<clinit>` check (§6.2).
    for &cid in u.classes() {
        if !kp.facts().is_fold_hidden_class(cid) {
            if let Some(r) = run_capped(&mut |cx| crate::pass::objects::clinit_plan_check(cx, cid))
            {
                push_reason(&mut unit_reasons, r);
            }
        }
    }

    // (4) Compose checks (§6.2): composables, composable callers, singleton holders.
    for &cid in u.classes() {
        if kp.facts().is_singleton_holder(cid) {
            if let Some(r) = run_capped(&mut |cx| crate::pass::compose::holder_plan_check(cx, cid))
            {
                push_reason(&mut unit_reasons, r);
            }
        }
        if let Some(def) = program.get_class_by_id(cid) {
            for m in &def.methods {
                if kp.facts().is_composable(m.id) || kp.facts().composable_callers().contains(&m.id)
                {
                    let mid = m.id;
                    if let Some(r) = run_capped(&mut |cx| crate::pass::compose::plan_check(cx, mid))
                    {
                        push_reason(&mut unit_reasons, r);
                    }
                }
            }
        }
    }
    for &holder in called_holders {
        if let Some(r) = run_capped(&mut |cx| {
            let res = crate::pass::compose::holder_plan_check(cx, holder);
            if let Some(h_unit) = class_to_unit.get(holder) {
                if h_unit != uid {
                    let _ = cx.is_kotlin(h_unit);
                }
            }
            res
        }) {
            push_reason(&mut unit_reasons, r);
        }
    }

    // (5) Multi-file facade refusals (§1.3).
    if let Some(mfr) = mf_refusals {
        for r in mfr {
            push_reason(&mut unit_reasons, r.clone());
        }
    }

    // (6) Plan budget exhaustion (§2.1).
    if kp.plan_budget_exhausted() || mf_budget_exhausted || any_exhausted {
        push_reason(&mut unit_reasons, KotlinRefusal::new("budget"));
    }

    let spent_total = fuel_avail.saturating_sub(local_rem.remaining());
    Round0UnitOut {
        read_units,
        unit_named_java,
        unit_reasons,
        spent_total,
    }
}

/// Propagates cross-unit Java fallbacks (suspend calls, composable calls, Compose singleton
/// holders) to a fixpoint in O(V + E) time using reverse adjacency lists and a deterministic
/// wave worklist.
#[allow(clippy::too_many_arguments)]
fn propagate_fallbacks(
    kp: &KotlinProgram,
    n: usize,
    class_to_unit: &ClassUnitMap,
    is_candidate: &[bool],
    suspend_deps: &[Vec<UnitId>],
    composable_deps: &[Vec<UnitId>],
    holder_users: &BTreeMap<ClassId, BTreeSet<UnitId>>,
    is_kotlin: &mut [bool],
    reasons: &mut [Vec<KotlinRefusal>],
    owner_deps: &mut [BTreeSet<UnitId>],
    fuel: &mut Fuel,
) {
    let compose_reason = if kp.options().compose_plain {
        "compose"
    } else {
        "compose: callee in Java unit"
    };
    let holder_reason = if kp.options().compose_plain {
        "compose"
    } else {
        "compose: singletons"
    };

    // Build reverse dependency lists.
    let mut rev_suspend: Vec<Vec<UnitId>> = vec![Vec::new(); n];
    let mut rev_compose: Vec<Vec<UnitId>> = vec![Vec::new(); n];
    for i in 0..n {
        let uid = UnitId(u32::try_from(i).unwrap_or(u32::MAX));
        for &target in suspend_deps.get(i).map_or(&[][..], Vec::as_slice) {
            if let Some(slot) = rev_suspend.get_mut(target.index()) {
                slot.push(uid);
            }
        }
        for &target in composable_deps.get(i).map_or(&[][..], Vec::as_slice) {
            if let Some(slot) = rev_compose.get_mut(target.index()) {
                slot.push(uid);
            }
        }
    }

    // Build per-holder peer lists and per-unit holder participation lists (including both the
    // holder's own unit and every unit calling its getters, candidate or plain Java).
    let mut holder_peers: BTreeMap<ClassId, Vec<UnitId>> = BTreeMap::new();
    let mut unit_holders: Vec<Vec<ClassId>> = vec![Vec::new(); n];
    for (&holder, users) in holder_users {
        let mut peers: Vec<UnitId> = Vec::with_capacity(users.len() + 1);
        if let Some(h_unit) = class_to_unit.get(holder) {
            peers.push(h_unit);
        }
        peers.extend(users.iter().copied());
        peers.sort_unstable();
        peers.dedup();
        for &u in &peers {
            if let Some(slot) = unit_holders.get_mut(u.index()) {
                slot.push(holder);
            }
        }
        holder_peers.insert(holder, peers);
    }
    for slot in &mut unit_holders {
        slot.sort_unstable();
        slot.dedup();
    }

    // Seed wave with every currently-Java unit (non-candidates and Round-0-refused candidates).
    let mut java_wave: Vec<UnitId> = (0..n)
        .filter(|&i| !is_kotlin.get(i).copied().unwrap_or(false))
        .map(|i| UnitId(u32::try_from(i).unwrap_or(u32::MAX)))
        .collect();
    // Remember the triggering Java peer for each holder (processed at most once).
    let mut holder_java_peer: BTreeMap<ClassId, UnitId> = BTreeMap::new();
    let mut budget_hit = false;

    while !java_wave.is_empty() {
        let mut affected: BTreeSet<UnitId> = BTreeSet::new();
        for &ju in &java_wave {
            if fuel.consume(1).is_err() {
                budget_hit = true;
                break;
            }
            for &caller in rev_suspend.get(ju.index()).map_or(&[][..], Vec::as_slice) {
                if is_kotlin.get(caller.index()).copied().unwrap_or(false) {
                    affected.insert(caller);
                }
            }
            for &caller in rev_compose.get(ju.index()).map_or(&[][..], Vec::as_slice) {
                if is_kotlin.get(caller.index()).copied().unwrap_or(false) {
                    affected.insert(caller);
                }
            }
            for &holder in unit_holders.get(ju.index()).map_or(&[][..], Vec::as_slice) {
                if let std::collections::btree_map::Entry::Vacant(e) =
                    holder_java_peer.entry(holder)
                {
                    e.insert(ju);
                    if let Some(peers) = holder_peers.get(&holder) {
                        for &peer in peers {
                            if is_kotlin.get(peer.index()).copied().unwrap_or(false) {
                                affected.insert(peer);
                            }
                        }
                    }
                }
            }
        }
        if budget_hit {
            break;
        }
        java_wave.clear();

        // Process affected Kotlin units in deterministic UnitId order, recording reasons in
        // §6.2 order (suspend -> compose -> singletons).
        for uid in affected {
            let i = uid.index();
            if !is_kotlin.get(i).copied().unwrap_or(false) {
                continue;
            }
            if fuel.consume(1).is_err() {
                budget_hit = true;
                break;
            }
            for &target_u in suspend_deps.get(i).map_or(&[][..], Vec::as_slice) {
                if !is_kotlin.get(target_u.index()).copied().unwrap_or(false) {
                    if let Some(rs) = reasons.get_mut(i) {
                        push_reason(rs, KotlinRefusal::new("coroutine: callee in Java unit"));
                    }
                    if let Some(deps) = owner_deps.get_mut(i) {
                        deps.insert(target_u);
                    }
                }
            }
            for &target_u in composable_deps.get(i).map_or(&[][..], Vec::as_slice) {
                if !is_kotlin.get(target_u.index()).copied().unwrap_or(false) {
                    if let Some(rs) = reasons.get_mut(i) {
                        push_reason(rs, KotlinRefusal::new(compose_reason));
                    }
                    if let Some(deps) = owner_deps.get_mut(i) {
                        deps.insert(target_u);
                    }
                }
            }
            for &holder in unit_holders.get(i).map_or(&[][..], Vec::as_slice) {
                if let Some(&peer) = holder_java_peer.get(&holder) {
                    if let Some(rs) = reasons.get_mut(i) {
                        push_reason(rs, KotlinRefusal::new(holder_reason));
                    }
                    if peer != uid {
                        if let Some(deps) = owner_deps.get_mut(i) {
                            deps.insert(peer);
                        }
                    }
                }
            }
            if let Some(slot) = is_kotlin.get_mut(i) {
                *slot = false;
            }
            java_wave.push(uid);
        }
        if budget_hit {
            break;
        }
    }

    if budget_hit {
        for i in 0..n {
            if is_candidate.get(i).copied().unwrap_or(false)
                && is_kotlin.get(i).copied().unwrap_or(false)
            {
                if let Some(rs) = reasons.get_mut(i) {
                    push_reason(rs, KotlinRefusal::new("budget"));
                }
                if let Some(slot) = is_kotlin.get_mut(i) {
                    *slot = false;
                }
            }
        }
    }
}

/// Computes the exact least fixpoint of [`OwnerSet`] over all Java candidate units
/// (`docs/KOTLIN.md` §6.3) using a reverse-edge worklist. Because `OwnerSet` has 5 bits, each
/// unit is updated at most 5 times, giving O(V + E) time with no hop limit.
fn compute_owner_sets(
    n: usize,
    is_candidate: &[bool],
    is_kotlin: &[bool],
    reasons: &[Vec<KotlinRefusal>],
    owner_deps: &[BTreeSet<UnitId>],
) -> Vec<OwnerSet> {
    let mut owners: Vec<OwnerSet> = vec![OwnerSet::EMPTY; n];
    let mut rev_deps: Vec<Vec<UnitId>> = vec![Vec::new(); n];
    let mut queue: VecDeque<UnitId> = VecDeque::new();
    let mut in_queue: Vec<bool> = vec![false; n];

    for i in 0..n {
        let cand = is_candidate.get(i).copied().unwrap_or(false);
        let kt = is_kotlin.get(i).copied().unwrap_or(false);
        if !cand || kt {
            continue;
        }
        let mut set = OwnerSet::EMPTY;
        if let Some(rs) = reasons.get(i) {
            for r in rs {
                set.insert(r.owner());
            }
        }
        if let Some(slot) = owners.get_mut(i) {
            *slot = set;
        }
        let uid = UnitId(u32::try_from(i).unwrap_or(u32::MAX));
        if !set.is_empty() {
            queue.push_back(uid);
            if let Some(slot) = in_queue.get_mut(i) {
                *slot = true;
            }
        }
        if let Some(deps) = owner_deps.get(i) {
            for &dep in deps {
                if let Some(slot) = rev_deps.get_mut(dep.index()) {
                    slot.push(uid);
                }
            }
        }
    }

    while let Some(dep) = queue.pop_front() {
        if let Some(slot) = in_queue.get_mut(dep.index()) {
            *slot = false;
        }
        let dep_owners = owners.get(dep.index()).copied().unwrap_or(OwnerSet::EMPTY);
        if dep_owners.is_empty() {
            continue;
        }
        for &caller in rev_deps.get(dep.index()).map_or(&[][..], Vec::as_slice) {
            let ci = caller.index();
            let cur = owners.get(ci).copied().unwrap_or(OwnerSet::EMPTY);
            let merged = cur.union(dep_owners);
            if merged != cur {
                if let Some(slot) = owners.get_mut(ci) {
                    *slot = merged;
                }
                if !in_queue.get(ci).copied().unwrap_or(false) {
                    if let Some(slot) = in_queue.get_mut(ci) {
                        *slot = true;
                    }
                    queue.push_back(caller);
                }
            }
        }
    }

    owners
}

fn push_reason(list: &mut Vec<KotlinRefusal>, r: KotlinRefusal) {
    if !list.contains(&r) {
        list.push(r);
    }
}

/// Checks whether `def` is a single-site anonymous class inside unit `uid` (matching `COMMON`'s
/// `anonymous classes` fold condition): nested inside the unit (`cid != unit_top`), not an enum,
/// interface, or annotation, no static fields or methods, anonymous declaration (`InnerClass`
/// without a simple name, or `EnclosingMethod` without `InnerClass`), exactly one `<init>` called
/// at a single site inside unit `uid` (not inside `def` itself), and all type/field/method
/// xrefs staying within unit `uid` (charged against `fuel`).
fn is_single_site_anonymous_in_unit(
    program: &Program<'_>,
    def: &ClassDef,
    unit_top: ClassId,
    uid: UnitId,
    class_to_unit: &ClassUnitMap,
    fuel: &mut Fuel,
) -> bool {
    if def.id == unit_top
        || def.access.is_enum()
        || def.access.is_interface()
        || def.access.is_annotation()
    {
        return false;
    }
    if def
        .superclass
        .is_some_and(|s| program.symbols().type_desc(s) == "Ljava/lang/Enum;")
    {
        return false;
    }
    if def.fields.iter().any(|f| f.is_static) || def.methods.iter().any(|m| m.access.is_static()) {
        return false;
    }
    let is_anon_decl = program.class_decl(def.ty).is_some_and(|d| {
        if d.nested {
            d.simple_name.is_none()
        } else {
            matches!(d.enclosing, Enclosing::Method(_))
        }
    });
    if !is_anon_decl {
        return false;
    }
    let mut only_ctor: Option<MethodId> = None;
    for m in &def.methods {
        if shape::name(program, m.id) == "<init>" {
            if only_ctor.is_some() {
                return false;
            }
            only_ctor = Some(m.id);
        }
    }
    let Some(ctor_id) = only_ctor else {
        return false;
    };
    let ctor_sites = program.xrefs_to_method(ctor_id);
    if ctor_sites.len() != 1 {
        return false;
    }
    let Some(site) = ctor_sites.first() else {
        return false;
    };
    let caller_cid = program.method_def(site.method).map(|(cd, _)| cd.id);
    if !caller_cid.is_some_and(|c| c != def.id && class_to_unit.get(c) == Some(uid)) {
        return false;
    }
    let site_in_unit = |m: MethodId| -> bool {
        program
            .method_def(m)
            .is_some_and(|(cd, _)| class_to_unit.get(cd.id) == Some(uid))
    };
    let type_xrefs = program.xrefs_to_type(def.ty);
    if fuel.consume((type_xrefs.len() as u64).max(1)).is_err() {
        return false;
    }
    if type_xrefs.iter().any(|s| !site_in_unit(s.method)) {
        return false;
    }
    for f in &def.fields {
        let fx = program.xrefs_to_field(f.id);
        if fuel.consume((fx.len() as u64).max(1)).is_err() {
            return false;
        }
        if fx.iter().any(|s| !site_in_unit(s.method)) {
            return false;
        }
    }
    for m in &def.methods {
        let mx = program.xrefs_to_method(m.id);
        if fuel.consume((mx.len() as u64).max(1)).is_err() {
            return false;
        }
        if mx.iter().any(|s| !site_in_unit(s.method)) {
            return false;
        }
    }
    true
}

/// Checks whether class `cid` inside a candidate unit has a JVM-faithful Kotlin form
/// (`docs/KOTLIN.md` §1.2, §5.1, §5.2, §6.2).
#[allow(clippy::too_many_arguments)]
fn check_kotlin_form(
    kp: &KotlinProgram,
    program: &Program<'_>,
    cid: ClassId,
    unit_top: ClassId,
    uid: UnitId,
    class_to_unit: &ClassUnitMap,
    unit_module: &str,
    lift_other: LiftOther<'_>,
    fuel: &mut Fuel,
) -> Option<KotlinRefusal> {
    let facts = kp.facts();
    let def = program.get_class_by_id(cid)?;
    // State machines, singleton holders, mapping classes, foldable lambda classes and DefaultImpls
    // are judged by their own checks or folded by passes. Note that:
    // - `ClassLambdaPass` never folds `unit.top()`, so a top-level `object_class_lambda` (e.g. an
    //   R8-lifted singleton) still goes through the Kotlin form checks below.
    // - `FunctionReferencePass` sets `ref_ty = class_ty` when a reference subclass declares no
    //   direct interfaces (e.g. legacy `PropertyReference*Impl` subclasses with `static INSTANCE`),
    //   so `printed_refs` keeps the class unhidden and its `static` field has no Kotlin form.
    let unhidable_static_prop_ref = facts.function_references().contains(&cid)
        && def.interfaces.is_empty()
        && def.fields.iter().any(|f| f.is_static);
    let is_foldable_lambda = facts.is_lambda_class(cid)
        && !(cid == unit_top && facts.object_class_lambdas().contains(&cid))
        && !unhidable_static_prop_ref;
    if facts.machine(cid).is_some()
        || facts.is_singleton_holder(cid)
        || facts.is_mapping_class(cid)
        || is_foldable_lambda
    {
        return None;
    }
    if is_default_impls_class(kp, program, def, |c| class_to_unit.get(c) == Some(uid)) {
        return None;
    }
    let has_meta = kp.is_kotlin_class(cid);
    let is_k3 = matches!(
        kp.metadata(cid).map(|m| &m.metadata),
        Some(KotlinMetadata::SyntheticClass(_))
    );
    if has_meta && !is_k3 {
        // `dexrs-ast` cannot print `: Super(args)` on an `object` without `()`, so an object
        // whose private `()` constructor passes non-empty arguments to `super(...)` has no
        // printable Kotlin form and falls back to Java cleanly instead of poisoning its file group.
        if kp.facts().objects().contains(&cid)
            && crate::pass::objects::object_has_non_empty_super_ctor(program, kp, def)
        {
            let desc = program.symbols().type_desc(def.ty);
            return Some(KotlinRefusal::new(format!(
                "no Kotlin form: {desc}: object superclass delegation"
            )));
        }
        // §6.2 second bullet: check that every metadata-declared member's JVM name can be
        // produced by kotlinc (§5.1), then that the statics no row folds have a companion.
        return check_member_jvm_names(kp, program, def, unit_module).or_else(|| {
            check_leftover_statics(
                kp,
                program,
                def,
                |c| class_to_unit.get(c) == Some(uid),
                fuel,
            )
        });
    }

    let desc = program.symbols().type_desc(def.ty);

    // Check supertypes (§5.2): no synthetic, package-private, or inaccessible `internal`
    // supertype (from a library jar or a different program module).
    for super_ty in def
        .superclass
        .into_iter()
        .chain(def.interfaces.iter().copied())
    {
        if let Some(lib_meta) = kp.library().metadata(super_ty) {
            if let KotlinMetadata::Class(k) = &lib_meta.metadata {
                if k.flags.visibility() == Some(KmVisibility::Internal) {
                    return Some(KotlinRefusal::new(format!(
                        "no Kotlin form: {desc}: internal supertype"
                    )));
                }
            }
        }
        if let Some(super_def) = program.class(super_ty) {
            if super_def.access.is_synthetic() {
                return Some(KotlinRefusal::new(format!(
                    "no Kotlin form: {desc}: synthetic supertype"
                )));
            }
            if !super_def.access.is_public()
                && !super_def.access.is_protected()
                && !super_def.access.is_private()
            {
                return Some(KotlinRefusal::new(format!(
                    "no Kotlin form: {desc}: package-private supertype"
                )));
            }
            if let Some(super_meta) = kp.metadata(super_def.id) {
                if let KotlinMetadata::Class(k) = &super_meta.metadata {
                    if k.flags.visibility() == Some(KmVisibility::Internal) {
                        let super_mod = if k.module_name.is_empty() {
                            crate::DEFAULT_MODULE_NAME
                        } else {
                            k.module_name.as_str()
                        };
                        if super_mod != unit_module {
                            return Some(KotlinRefusal::new(format!(
                                "no Kotlin form: {desc}: internal supertype"
                            )));
                        }
                    }
                }
            }
        }
    }

    let stripped_mode = kp.options().stripped != StrippedKotlinMode::Off;
    if stripped_mode
        && facts.objects().contains(&cid)
        && crate::pass::objects::object_has_non_empty_super_ctor(program, kp, def)
    {
        return Some(KotlinRefusal::new(format!(
            "no Kotlin form: {desc}: object superclass delegation"
        )));
    }

    let is_structural_comp = stripped_mode && facts.structural_companions().contains_key(&cid);
    let is_structural_fac = stripped_mode && cid == unit_top && facts.is_structural_facade(cid);
    let is_stripped_ctorless_obj =
        stripped_mode && crate::pass::objects::is_stripped_ctorless_object(program, kp, def);
    let is_object_or_facade = facts.objects().contains(&cid)
        || facts.companions().contains_key(&cid)
        || is_structural_comp
        || is_structural_fac
        || is_stripped_ctorless_obj
        || matches!(
            kp.metadata(cid).map(|m| &m.metadata),
            Some(KotlinMetadata::FileFacade(_) | KotlinMetadata::MultiFileClassPart { .. })
        );
    // When a metadata-less outer class owns a structural companion in the same unit,
    // `CompanionPass` hides its companion singleton field.
    let outer_comp_field = if stripped_mode && !is_object_or_facade {
        let s = program.symbols();
        def.fields.iter().find_map(|f| {
            if !f.is_static || !f.access.is_final() {
                return None;
            }
            let comp_ty = s.field(f.id).ty;
            let comp_cid = program.class_id(comp_ty)?;
            if (facts.companions().get(&comp_cid) == Some(&cid)
                || facts.structural_companions().get(&comp_cid) == Some(&cid))
                && class_to_unit.get(comp_cid) == Some(uid)
            {
                crate::pass::objects::find_singleton_field(program, def, comp_ty)
            } else {
                None
            }
        })
    } else {
        None
    };
    let is_stripped_enum = stripped_mode
        && def.access.is_enum()
        && def.superclass == program.symbols().lookup_type("Ljava/lang/Enum;");
    let is_single_site_anon =
        is_single_site_anonymous_in_unit(program, def, unit_top, uid, class_to_unit, fuel);

    for f in &def.fields {
        if f.access.is_synthetic() {
            continue;
        }
        let fname = program
            .symbols()
            .get_string(program.symbols().field(f.id).name)
            .unwrap_or("?");
        if !f.access.is_public() && !f.access.is_protected() && !f.access.is_private() {
            // Single-site anonymous classes' final capture fields are folded by `anonymous classes`
            // into `object : Super(args) { ... }`.
            if is_single_site_anon && !f.is_static && f.access.is_final() {
                continue;
            }
            return Some(KotlinRefusal::new(format!(
                "no Kotlin form: {desc}: package-private field {fname}"
            )));
        }
        if f.is_static && !is_object_or_facade {
            if Some(f.id) == outer_comp_field
                || (is_stripped_enum && f.access.is_enum())
                || (stripped_mode
                    && (crate::pass::objects::is_stripped_compose_stable_field_plan(
                        program, kp, def, f, lift_other, fuel,
                    ) || crate::pass::objects::is_parcelable_creator_field_plan(
                        program, kp, def, f,
                    )))
            {
                continue;
            }
            return Some(KotlinRefusal::new(format!(
                "no Kotlin form: {desc}: static field {fname}"
            )));
        }
    }

    for m in &def.methods {
        if m.access.is_synthetic() || m.access.is_bridge() {
            continue;
        }
        let mname = shape::name(program, m.id);
        if mname == "<clinit>" {
            continue;
        }
        if !m.access.is_public() && !m.access.is_protected() && !m.access.is_private() {
            // Single-site anonymous class `<init>` is folded by `anonymous classes`, and an R8
            // access-widened `object` / structural companion constructor is hidden by `ObjectPass` /
            // `CompanionPass`.
            if mname == "<init>"
                && (is_single_site_anon
                    || (facts.objects().contains(&cid)
                        && shape::proto_desc(program, m.id) == "()V")
                    || is_structural_comp)
            {
                continue;
            }
            return Some(KotlinRefusal::new(format!(
                "no Kotlin form: {desc}: package-private method {mname}"
            )));
        }
        if mname != "<init>" && m.access.is_static() && !is_object_or_facade {
            if is_stripped_enum && matches!(mname, "values" | "valueOf") {
                continue;
            }
            return Some(KotlinRefusal::new(format!(
                "no Kotlin form: {desc}: static method {mname}"
            )));
        }
    }

    None
}

/// Checks that the static methods certain to stay on metadata class `def` have a Kotlin form
/// (`docs/KOTLIN.md` §5.2): the printer puts them in the companion object, which an `inner`,
/// local or anonymous class cannot have, and where a method of the companion's own with the
/// same name would clash when one call could take either.
///
/// A static stays for certain when the metadata does not declare it and it is native, or is
/// called from another unit: no row folds a body another unit calls (R8 merges lambda classes
/// of several units and leaves their bodies behind as such methods). `$default` stubs and the
/// `@JvmStatic` twins of companion functions are folded across units, and a static only its
/// own unit calls is most often a lambda body, so neither refuses here; one that does stay
/// prints with the printer's marker.
fn check_leftover_statics(
    kp: &KotlinProgram,
    program: &Program<'_>,
    def: &ClassDef,
    in_unit: impl Fn(ClassId) -> bool,
    fuel: &mut Fuel,
) -> Option<KotlinRefusal> {
    let Some(KotlinMetadata::Class(kc)) = kp.metadata(def.id).map(|m| &m.metadata) else {
        return None;
    };
    let facts = kp.facts();
    if facts.objects().contains(&def.id)
        || facts.companions().contains_key(&def.id)
        || matches!(
            kc.flags.kind(),
            Some(crate::km::KmClassKind::Object | crate::km::KmClassKind::CompanionObject)
        )
    {
        return None;
    }
    let s = program.symbols();
    // A local class's name starts with a dot (`.pkg/Outer$f$1`).
    let homeless = if kc.flags.is_inner() {
        Some("an inner class")
    } else if kc.name.starts_with('.') {
        Some("a local class")
    } else {
        None
    };
    let companion = def.fields.iter().find_map(|f| {
        let c = program.class_id(s.field(f.id).ty).filter(|_| f.is_static)?;
        (facts.companions().get(&c) == Some(&def.id) && in_unit(c)).then_some(c)
    });
    let companion = companion.and_then(|c| program.get_class_by_id(c));
    if homeless.is_none() && companion.is_none() {
        return None;
    }
    let params = |m: MethodId| {
        s.get_method(m)
            .and_then(|x| s.get_proto(x.proto))
            .map_or(&[][..], |p| &p.params[..])
    };
    // Whether some call could take either method: no parameter has two types no argument fits.
    let overlap = |a: MethodId, b: MethodId| {
        let (a, b) = (params(a), params(b));
        a.len() == b.len()
            && a.iter().zip(b).all(|(&x, &y)| {
                x == y
                    || (s.is_primitive(x) != s.is_primitive(y))
                    || (!s.is_primitive(x)
                        && (program.is_subtype(x, y) != Subtype::No
                            || program.is_subtype(y, x) != Subtype::No))
            })
    };
    for m in &def.methods {
        let name = shape::name(program, m.id);
        if !m.access.is_static()
            || name == "<clinit>"
            || kp.decl_of_method(m.id).is_some()
            || facts.default_stubs().contains_key(&m.id)
        {
            continue;
        }
        let sites = program.xrefs_to_method(m.id);
        if fuel.consume((sites.len() as u64).max(1)).is_err() {
            return None;
        }
        let stays = m.access.is_native()
            || sites.iter().any(|site| {
                !program
                    .method_def(site.method)
                    .is_some_and(|(cd, _)| in_unit(cd.id))
            });
        if !stays {
            continue;
        }
        let desc = s.type_desc(def.ty);
        if let Some(place) = homeless {
            return Some(KotlinRefusal::new(format!(
                "no Kotlin form: {desc}: static method {name} in {place}"
            )));
        }
        let clash = companion.is_some_and(|k| {
            let same_name = |own: MethodId| {
                shape::name(program, own) == name
                    || kp
                        .decl_of_method(own)
                        .and_then(|d| kp.index().function(d))
                        .is_some_and(|f| f.name == name)
            };
            let own: Vec<MethodId> = k
                .methods
                .iter()
                .filter(|own| !own.access.is_static() && same_name(own.id))
                .map(|own| own.id)
                .collect();
            // The static twin of a `@JvmStatic` function only calls it.
            let twin = own.iter().any(|&o| {
                params(o) == params(m.id)
                    && program
                        .xrefs_to_method(o)
                        .iter()
                        .any(|site| site.method == m.id)
            });
            !twin && own.iter().any(|&o| overlap(o, m.id))
        });
        if clash {
            return Some(KotlinRefusal::new(format!(
                "no Kotlin form: {desc}: static method {name} clashing with a companion member"
            )));
        }
    }
    None
}

/// A value class (`docs/KOTLIN.md` §4.11) whose value-class row is certain to refuse has no
/// Kotlin form: the row leaves its statics, which print only in a class, where Kotlin has no
/// static (§5.2). The row refuses when a static method (other than `<clinit>`) is neither one
/// of its named helpers nor a metadata function without value parameters taking only the
/// receiver, and when a static method is called from outside the unit (other units keep their
/// `-impl` calls).
fn check_value_class_form(
    kp: &KotlinProgram,
    program: &Program<'_>,
    cid: ClassId,
    unit_classes: &[ClassId],
) -> Option<KotlinRefusal> {
    let def = program.get_class_by_id(cid)?;
    let s = program.symbols();
    let desc = s.type_desc(def.ty);
    let is_value_class = matches!(
        kp.metadata(cid).map(|m| &m.metadata),
        Some(KotlinMetadata::Class(kc))
            if kc.flags.is_value() && kc.flags.kind() == Some(crate::km::KmClassKind::Class)
    );
    if !is_value_class {
        // A facade or class whose non-synthetic methods are predominantly value-class-mangled
        // (`name-<hash>`, e.g. `UArraysKt___UArraysKt`, `UComparisonsKt`, `UNumbersKt`,
        // `DurationKt`) manipulates unboxed value-class values via static `-impl` / mangled
        // calls that have no Kotlin form; send the unit to Java where its bytecode prints
        // cleanly at tier 1.
        let mut total = 0usize;
        let mut mangled = 0usize;
        for m in &def.methods {
            if m.access.is_synthetic() || m.access.is_bridge() {
                continue;
            }
            let name = shape::name(program, m.id);
            if name == "<init>" || name == "<clinit>" {
                continue;
            }
            total += 1;
            if name.contains('-') && !name.contains('$') {
                mangled += 1;
            }
        }
        if mangled > 0 && mangled * 2 >= total {
            return Some(KotlinRefusal::new(format!(
                "no Kotlin form: {desc}: value-class-mangled facade ({mangled}/{total})"
            )));
        }
        return None;
    }
    for m in &def.methods {
        if !m.access.is_static() {
            continue;
        }
        let name = shape::name(program, m.id);
        // `<clinit>`, and the stubs other passes hide before the row runs.
        if name == "<clinit>" || name.ends_with("$default") || name.ends_with("$annotations") {
            continue;
        }
        let named = matches!(
            name,
            "constructor-impl"
                | "box-impl"
                | "equals-impl"
                | "equals-impl0"
                | "hashCode-impl"
                | "toString-impl"
        );
        let receiver_only = || {
            kp.decl_of_method(m.id)
                .and_then(|d| kp.index().function(d))
                .is_some_and(|kf| kf.value_parameters.is_empty())
                && s.get_method(m.id)
                    .and_then(|ms| s.get_proto(ms.proto))
                    .is_some_and(|p| p.params.len() == 1)
        };
        if !named && !receiver_only() {
            return Some(KotlinRefusal::new(format!(
                "no Kotlin form: {desc}: value class member {name}"
            )));
        }
        let outside = program.xrefs_to_method(m.id).iter().any(|site| {
            !program
                .method_def(site.method)
                .is_some_and(|(cd, _)| unit_classes.contains(&cd.id))
        });
        if outside {
            return Some(KotlinRefusal::new(format!(
                "no Kotlin form: {desc}: value class member {name} called from another unit"
            )));
        }
    }
    None
}

/// Whether `name` can be printed as a Kotlin identifier (bare or backticked) without containing
/// any character kotlinc forbids even inside backticks (`docs/KOTLIN.md` §5.1).
pub(crate) fn is_kotlin_printable_jvm_name(name: &str) -> bool {
    !name.is_empty()
        && !name.chars().all(|c| c == '_')
        && !name.chars().any(|c| {
            matches!(
                c,
                '.' | ';' | '[' | ']' | '/' | '<' | '>' | ':' | '\\' | '`' | '\r' | '\n'
            )
        })
}

/// Checks whether a `KmProperty` getter or setter `m` on `def` has an R8-renamed JVM name that
/// cannot be produced via `@get:JvmName`/`@set:JvmName` (because it is `open`, `abstract`,
/// non-private interface, or `override`) and must therefore stay as a plain `fun <jvm_name>(...)`
/// rather than folding into a Kotlin property.
#[allow(
    clippy::too_many_arguments,
    reason = "shared accessor JVM-name check mirroring check_member_jvm_names"
)]
pub(crate) fn accessor_jvm_name_requires_plain_fn(
    program: &Program<'_>,
    def: &ClassDef,
    m: MethodId,
    prop_name: &str,
    is_setter: bool,
    vis: Option<KmVisibility>,
    modality: KmModality,
    unit_module: &str,
) -> bool {
    let jvm_name = shape::name(program, m);
    let expected = if is_setter {
        default_setter_name(prop_name)
    } else {
        default_getter_name(prop_name)
    };
    let is_internal = vis == Some(KmVisibility::Internal);
    if jvm_name_produced_naturally(jvm_name, &expected, is_internal, unit_module) {
        return false;
    }
    let is_static = program
        .method_def(m)
        .and_then(|(c, i)| c.methods.get(i))
        .is_some_and(|md| md.access.is_static());
    matches!(modality, KmModality::Open | KmModality::Abstract)
        || (def.access.is_interface() && vis != Some(KmVisibility::Private))
        || (!is_static && overrides_super_method(program, def, m))
}

/// Checks `docs/KOTLIN.md` §5.1 / §6.2: every metadata-declared method of `def` must have a JVM
/// name that kotlinc can produce (either naturally from its Kotlin name / accessor convention /
/// `internal` module suffix / value-class mangling, or via `@JvmName` where kotlinc permits it).
fn check_member_jvm_names(
    kp: &KotlinProgram,
    program: &Program<'_>,
    def: &ClassDef,
    unit_module: &str,
) -> Option<KotlinRefusal> {
    let desc = program.symbols().type_desc(def.ty);
    for m in &def.methods {
        if m.access.is_synthetic() || m.access.is_bridge() {
            continue;
        }
        let jvm_name = shape::name(program, m.id);
        if jvm_name == "<init>" || jvm_name == "<clinit>" {
            continue;
        }
        let Some(decl) = kp.decl_of_method(m.id) else {
            continue;
        };
        let (expected_name, vis, modality) = match decl.kind {
            MemberDeclKind::Function(_) => {
                let Some(f) = kp.index().function(decl) else {
                    continue;
                };
                (f.name.clone(), f.flags.visibility(), f.flags.modality())
            }
            MemberDeclKind::Getter(_) => {
                let Some(p) = kp.index().property(decl) else {
                    continue;
                };
                let v = p.getter.flags.visibility().or_else(|| p.flags.visibility());
                let mo = p.getter.flags.modality();
                (default_getter_name(&p.name), v, mo)
            }
            MemberDeclKind::Setter(_) => {
                let Some(p) = kp.index().property(decl) else {
                    continue;
                };
                let v = p
                    .setter
                    .as_ref()
                    .and_then(|s| s.flags.visibility())
                    .or_else(|| p.flags.visibility());
                let mo = p
                    .setter
                    .as_ref()
                    .map_or_else(|| p.flags.modality(), |s| s.flags.modality());
                (default_setter_name(&p.name), v, mo)
            }
            MemberDeclKind::Constructor(_)
            | MemberDeclKind::Field(_)
            | MemberDeclKind::Annotations(_)
            | MemberDeclKind::Delegate(_) => continue,
        };

        let is_internal = vis == Some(KmVisibility::Internal);
        if jvm_name_produced_naturally(jvm_name, &expected_name, is_internal, unit_module) {
            continue;
        }

        // JVM name differs from what kotlinc produces naturally, so `@JvmName` is required.
        // kotlinc forbids `@JvmName` on `open`, `abstract`, non-private interface methods, and
        // `override` methods. For R8-renamed property getters/setters whose JVM name is a legal
        // Kotlin identifier, Kotlin can still produce the exact JVM member by printing the
        // accessor as a plain function `fun <jvm_name>(...)` without folding it into `val`/`var`.
        let jvm_name_forbidden = matches!(modality, KmModality::Open | KmModality::Abstract)
            || (def.access.is_interface() && vis != Some(KmVisibility::Private))
            || (!m.access.is_static() && overrides_super_method(program, def, m.id));
        if jvm_name_forbidden {
            let can_print_as_plain_fn = matches!(
                decl.kind,
                MemberDeclKind::Getter(_) | MemberDeclKind::Setter(_)
            ) && is_kotlin_printable_jvm_name(jvm_name);
            if !can_print_as_plain_fn {
                return Some(KotlinRefusal::new(format!(
                    "no Kotlin form: {desc}: unproducible JVM name {jvm_name}"
                )));
            }
        }
    }
    None
}

fn default_getter_name(prop: &str) -> String {
    if is_is_prefixed(prop) {
        prop.to_owned()
    } else {
        format!("get{}", capitalize_first(prop))
    }
}

fn default_setter_name(prop: &str) -> String {
    if is_is_prefixed(prop) {
        format!("set{}", &prop[2..])
    } else {
        format!("set{}", capitalize_first(prop))
    }
}

fn is_is_prefixed(name: &str) -> bool {
    name.starts_with("is") && !name.as_bytes().get(2).is_some_and(u8::is_ascii_lowercase)
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
    }
}

/// Whether kotlinc naturally produces `jvm_name` for a declaration with default JVM name
/// `expected`, accounting for `internal` `$module` suffixes and value-class `-<hash>` mangling.
fn jvm_name_produced_naturally(
    jvm_name: &str,
    expected: &str,
    is_internal: bool,
    module_name: &str,
) -> bool {
    if jvm_name == expected {
        return true;
    }
    // Strip optional `$<module>` suffix for `internal` declarations.
    let base = if is_internal {
        let stripped = jvm_name
            .strip_suffix(module_name)
            .and_then(|s| s.strip_suffix('$'))
            .or_else(|| {
                // Module names with non-identifier chars may be sanitised by kotlinc.
                let sanitised: String = module_name
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || c == '_' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                jvm_name
                    .strip_suffix(sanitised.as_str())
                    .and_then(|s| s.strip_suffix('$'))
            });
        if stripped == Some(expected) {
            return true;
        }
        stripped.unwrap_or(jvm_name)
    } else {
        jvm_name
    };
    // Value-class mangling: `<expected>-<7 base64url chars>` (e.g. `foo-abc1234` or `-impl`).
    if let Some(rest) = base
        .strip_prefix(expected)
        .and_then(|s| s.strip_prefix('-'))
    {
        if rest == "impl"
            || (rest.len() == 7
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
        {
            return true;
        }
    }
    false
}

/// Returns whether instance method `m` of `def` overrides a non-private, non-static method of
/// any superclass or superinterface defined in `program`.
fn overrides_super_method(program: &Program<'_>, def: &ClassDef, m: MethodId) -> bool {
    let mname = shape::name(program, m);
    let mproto = program.symbols().method(m).proto;
    let mut visited: BTreeSet<TypeId> = BTreeSet::new();
    visited.insert(def.ty);
    let mut queue: VecDeque<TypeId> = def
        .superclass
        .into_iter()
        .chain(def.interfaces.iter().copied())
        .collect();
    let mut steps = 0usize;
    while let Some(ty) = queue.pop_front() {
        steps += 1;
        if steps > 128 || !visited.insert(ty) {
            continue;
        }
        let Some(sup) = program.class(ty) else {
            continue;
        };
        for am in &sup.methods {
            if !am.access.is_static()
                && !am.access.is_private()
                && shape::name(program, am.id) == mname
                && program.symbols().method(am.id).proto == mproto
            {
                return true;
            }
        }
        if let Some(next_super) = sup.superclass {
            queue.push_back(next_super);
        }
        for &iface in sup.interfaces.iter() {
            queue.push_back(iface);
        }
    }
    false
}

/// If `def` is an R8-renamed `$DefaultImpls` class (e.g. `Job$DefaultImpls` -> `Ll70/d2$a;`,
/// `MonotonicFrameClock$DefaultImpls` -> `Lz3/y1$a;`), returns the enclosing interface's `ClassId`.
///
/// Under `StrippedKotlinMode::Off`, metadata-less nested utility classes are not matched unless
/// `def` carries `k = 3` (`SyntheticClass`) metadata, preserving exact Wave 5 `Off` behavior.
fn r8_default_impls_owner_interface(
    kp: &KotlinProgram,
    program: &Program<'_>,
    def: &ClassDef,
) -> Option<ClassId> {
    let s = program.symbols();
    let desc = s.type_desc(def.ty);
    let meta_ok = match kp.metadata(def.id).map(|m| &m.metadata) {
        None => {
            kp.options().stripped != StrippedKotlinMode::Off && kp.metadata_error(def.id).is_none()
        }
        Some(KotlinMetadata::SyntheticClass(_)) => true,
        _ => false,
    };
    if !meta_ok
        || !def.access.is_public()
        || !def.access.is_final()
        || def.access.is_interface()
        || def.access.is_enum()
        || def.access.is_annotation()
        || def.superclass != Some(program.object_type())
        || !def.fields.is_empty()
        || !def.interfaces.is_empty()
    {
        return None;
    }
    let encl_cid = program
        .class_decl(def.ty)
        .and_then(|d| match d.enclosing {
            Enclosing::Class(ty) => program.class_id(ty),
            _ => None,
        })
        .or_else(|| {
            let stem = desc.strip_suffix(';')?;
            let idx = stem.rfind('$')?;
            let outer = format!("{};", &stem[..idx]);
            let ty = s.lookup_type(&outer)?;
            program.class_id(ty)
        })?;
    if encl_cid == def.id {
        return None;
    }
    let encl_def = program.get_class_by_id(encl_cid)?;
    if !encl_def.access.is_interface() || encl_def.access.is_annotation() {
        return None;
    }
    if kp.options().stripped == StrippedKotlinMode::Off && !kp.is_kotlin_class(encl_cid) {
        return None;
    }
    let mut static_methods = 0usize;
    for m in &def.methods {
        let name = shape::name(program, m.id);
        if name == "<clinit>" {
            continue;
        }
        if name == "<init>" {
            if m.access.is_static()
                || !m.access.is_private()
                || shape::proto_desc(program, m.id) != "()V"
                || !program.xrefs_to_method(m.id).is_empty()
            {
                return None;
            }
            continue;
        }
        if !m.access.is_static() {
            return None;
        }
        if shape::signature(program, m.id)
            .is_none_or(|(params, _)| params.first() != Some(&encl_def.ty))
        {
            return None;
        }
        static_methods += 1;
    }
    (static_methods > 0).then_some(encl_cid)
}

/// Returns whether `cid` is the `$DefaultImpls` class (literal or R8-renamed) of interface
/// `iface_id`. Shared with `pass::metadata` so interface default folding matches the exact same
/// classes admitted during planning.
pub(crate) fn is_default_impls_of_interface(
    program: &Program<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    iface_id: ClassId,
) -> bool {
    if cid == iface_id {
        return false;
    }
    let (Some(def), Some(iface_def)) = (
        program.get_class_by_id(cid),
        program.get_class_by_id(iface_id),
    ) else {
        return false;
    };
    let s = program.symbols();
    let desc = s.type_desc(def.ty);
    if let Some(stem) = desc.strip_suffix("$DefaultImpls;") {
        let iface_desc = s.type_desc(iface_def.ty);
        return def.fields.is_empty() && iface_desc.strip_suffix(';') == Some(stem);
    }
    r8_default_impls_owner_interface(kp, program, def) == Some(iface_id)
}

/// If `di_ty` is a `$DefaultImpls` class (literal or R8-renamed), returns its owning interface
/// `TypeId`.
pub(crate) fn default_impls_interface_type(
    kp: &KotlinProgram,
    program: &Program<'_>,
    di_ty: TypeId,
) -> Option<TypeId> {
    let s = program.symbols();
    let desc = s.type_desc(di_ty);
    if let Some(stem) = desc.strip_suffix("$DefaultImpls;") {
        let iface_desc = format!("{stem};");
        return s.lookup_type(&iface_desc);
    }
    let def = program.class(di_ty)?;
    let encl_cid = r8_default_impls_owner_interface(kp, program, def)?;
    program.get_class_by_id(encl_cid).map(|d| d.ty)
}

/// Whether `di_ty` is a `$DefaultImpls` class (literal or R8-renamed).
pub(crate) fn is_default_impls_type(
    kp: &KotlinProgram,
    program: &Program<'_>,
    di_ty: TypeId,
) -> bool {
    let s = program.symbols();
    if s.type_desc(di_ty).ends_with("$DefaultImpls;") {
        return true;
    }
    program
        .class(di_ty)
        .is_some_and(|def| r8_default_impls_owner_interface(kp, program, def).is_some())
}

fn is_default_impls_class(
    kp: &KotlinProgram,
    program: &Program<'_>,
    def: &ClassDef,
    same_unit: impl Fn(ClassId) -> bool,
) -> bool {
    let s = program.symbols();
    let desc = s.type_desc(def.ty);
    if desc.ends_with("$DefaultImpls;") && def.access.is_final() && def.fields.is_empty() {
        return true;
    }
    r8_default_impls_owner_interface(kp, program, def).is_some_and(same_unit)
}

/// Outcome of checking whether one method of a `k = 4` multi-file facade is a pure forwarder.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ForwarderCheck {
    Yes(MethodId),
    No,
    Budget,
}

/// Validates multi-file facades (k = 4) and parts (k = 5) (`docs/KOTLIN.md` §1.3).
/// Returns `(refusals, budget_exhausted)`.
fn check_multifile_facades(
    kp: &KotlinProgram,
    program: &Program<'_>,
    class_to_unit: &ClassUnitMap,
    lift_other: LiftOther<'_>,
    fuel: &mut Fuel,
) -> (BTreeMap<UnitId, Vec<KotlinRefusal>>, bool) {
    let mut refusals: BTreeMap<UnitId, Vec<KotlinRefusal>> = BTreeMap::new();
    let mut budget_exhausted = fuel.is_exhausted();

    // 1. Collect all k = 4 facades and resolve their listed part classes (`d1` entries),
    //    which R8 updates even when it leaves k = 5 `xs` (`facade_class_name`) un-obfuscated.
    let mut facade_parts: BTreeMap<ClassId, BTreeSet<ClassId>> = BTreeMap::new();
    let mut facade_by_internal: BTreeMap<String, ClassId> = BTreeMap::new();
    let mut part_to_facade: BTreeMap<ClassId, ClassId> = BTreeMap::new();
    let mut orphan_parts: BTreeMap<String, Vec<ClassId>> = BTreeMap::new();

    for (cid, _) in kp.index().classes() {
        let Some(meta) = kp.metadata(cid) else {
            continue;
        };
        if let KotlinMetadata::MultiFileClassFacade(part_names) = &meta.metadata {
            if let Some(def) = program.get_class_by_id(cid) {
                let desc = program.symbols().type_desc(def.ty);
                let internal = desc
                    .strip_prefix('L')
                    .and_then(|s| s.strip_suffix(';'))
                    .unwrap_or(desc);
                facade_by_internal.insert(internal.to_owned(), cid);
                let entry = facade_parts.entry(cid).or_default();
                for p in part_names {
                    let pdesc = format!("L{p};");
                    if let Some(pcid) = program
                        .symbols()
                        .lookup_type(&pdesc)
                        .and_then(|t| program.class_id(t))
                    {
                        if pcid == cid
                            || matches!(
                                kp.metadata(pcid).map(|m| &m.metadata),
                                Some(KotlinMetadata::MultiFileClassFacade(_))
                            )
                        {
                            continue;
                        }
                        entry.insert(pcid);
                        part_to_facade.entry(pcid).or_insert(cid);
                    }
                }
            }
        }
    }

    // 2. Attach every k = 5 part to its k = 4 facade (via `part_names` or `facade_class_name`)
    //    or group orphan k = 5 parts (whose k = 4 facade is absent from `program`) by `facade_class_name`.
    for (cid, _) in kp.index().classes() {
        let Some(meta) = kp.metadata(cid) else {
            continue;
        };
        if let KotlinMetadata::MultiFileClassPart {
            facade_class_name, ..
        } = &meta.metadata
        {
            if let Some(&fcid) = part_to_facade
                .get(&cid)
                .or_else(|| facade_by_internal.get(facade_class_name))
            {
                facade_parts.entry(fcid).or_default().insert(cid);
                part_to_facade.entry(cid).or_insert(fcid);
            } else {
                orphan_parts
                    .entry(facade_class_name.clone())
                    .or_default()
                    .push(cid);
            }
        }
    }

    // 3. Check package consistency for orphan k = 5 groups (all parts, plus the facade if present,
    //    must lie in one DEX package).
    for (facade_name, parts) in &orphan_parts {
        let mut pkgs: BTreeSet<&str> = BTreeSet::new();
        let fdesc = format!("L{facade_name};");
        if program
            .symbols()
            .lookup_type(&fdesc)
            .and_then(|t| program.class_id(t))
            .is_some()
        {
            pkgs.insert(internal_package(facade_name));
        }
        for &cid in parts {
            if let Some(def) = program.get_class_by_id(cid) {
                pkgs.insert(desc_package(program.symbols().type_desc(def.ty)));
            }
        }
        if pkgs.len() > 1 {
            let r = KotlinRefusal::new("multi-file facade: parts in different packages");
            for &cid in parts {
                if let Some(u) = class_to_unit.get(cid) {
                    push_reason(refusals.entry(u).or_default(), r.clone());
                }
            }
        }
    }

    // 4. Check k = 4 facade classes: DEX package consistency with all their parts, and
    //    forwarder-only methods.
    for (cid, parts) in facade_parts {
        if budget_exhausted {
            break;
        }
        let Some(u) = class_to_unit.get(cid) else {
            continue;
        };
        let mut pkgs: BTreeSet<&str> = BTreeSet::new();
        if let Some(def) = program.get_class_by_id(cid) {
            pkgs.insert(desc_package(program.symbols().type_desc(def.ty)));
        }
        for &pcid in &parts {
            if let Some(def) = program.get_class_by_id(pcid) {
                pkgs.insert(desc_package(program.symbols().type_desc(def.ty)));
            }
        }
        if pkgs.len() > 1 {
            let r = KotlinRefusal::new("multi-file facade: parts in different packages");
            push_reason(refusals.entry(u).or_default(), r.clone());
            for &pcid in &parts {
                if let Some(pu) = class_to_unit.get(pcid) {
                    push_reason(refusals.entry(pu).or_default(), r.clone());
                }
            }
            continue;
        }
        // A synthetic part only the facade names joins the facade's unit, whose top class would
        // be hidden with the part inside it: the declarations would print nowhere.
        if parts
            .iter()
            .any(|&p| p != cid && class_to_unit.get(p) == Some(u))
        {
            push_reason(
                refusals.entry(u).or_default(),
                KotlinRefusal::new("multi-file facade: part in the facade's unit"),
            );
        }
        let part_types: BTreeSet<TypeId> = parts
            .iter()
            .copied()
            .filter(|&p| {
                p != cid
                    && !matches!(
                        kp.metadata(p).map(|m| &m.metadata),
                        Some(KotlinMetadata::MultiFileClassFacade(_))
                    )
            })
            .filter_map(|p| program.get_class_by_id(p).map(|d| d.ty))
            .collect();
        if let Some(def) = program.get_class_by_id(cid) {
            let mut non_forwarder = false;
            let mut seen_targets: BTreeSet<MethodId> = BTreeSet::new();
            for m in &def.methods {
                let n = shape::name(program, m.id);
                if n == "<init>" || n == "<clinit>" {
                    continue;
                }
                match is_multifile_forwarder(kp, program, m.id, &part_types, lift_other, fuel) {
                    ForwarderCheck::Yes(target) => {
                        if !seen_targets.insert(target) {
                            non_forwarder = true;
                            break;
                        }
                    }
                    ForwarderCheck::No => {
                        non_forwarder = true;
                        break;
                    }
                    ForwarderCheck::Budget => {
                        budget_exhausted = true;
                        break;
                    }
                }
            }
            if non_forwarder {
                push_reason(
                    refusals.entry(u).or_default(),
                    KotlinRefusal::new("multi-file facade: non-forwarder method"),
                );
            }
        }
    }

    (refusals, budget_exhausted)
}

fn is_r8_short_method_name(name: &str) -> bool {
    let base = name.strip_suffix("$default").unwrap_or(name);
    if base.is_empty() || !base.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return false;
    }
    base.len() <= 2 || (base.len() <= 3 && base.bytes().any(|b| b.is_ascii_digit()))
}

fn is_multifile_forwarder(
    kp: &KotlinProgram,
    program: &Program<'_>,
    m: MethodId,
    part_types: &BTreeSet<TypeId>,
    lift_other: LiftOther<'_>,
    fuel: &mut Fuel,
) -> ForwarderCheck {
    let Some((_, def)) = shape::method_def(program, m) else {
        return ForwarderCheck::No;
    };
    if !def.access.is_static() || def.code.is_none() {
        return ForwarderCheck::No;
    }
    if fuel.is_exhausted() {
        return ForwarderCheck::Budget;
    }
    let Some(ir) = lift_other(m) else {
        if fuel.consume(16).is_err() {
            return ForwarderCheck::Budget;
        }
        return ForwarderCheck::No;
    };
    let cost = (ir.insts.len() as u64)
        .saturating_add(ir.blocks.len() as u64)
        .max(1);
    if fuel.consume(cost).is_err() {
        return ForwarderCheck::Budget;
    }
    let m_name = shape::name(program, m);
    let m_proto = program.symbols().method(m).proto;
    let is_void = program
        .symbols()
        .get_proto(m_proto)
        .is_some_and(|p| program.symbols().type_desc(p.ret) == "V");

    // Trace the single straight-line `Goto` path starting from `ir.entry`, rejecting `Goto`
    // cycles, catches, unreachable blocks, and any op other than one exact same-name,
    // same-descriptor static call to a resolved part method.
    let mut visited: BTreeSet<BlockId> = BTreeSet::new();
    let mut cur = ir.entry;
    let mut main_call: Option<(MethodId, &[ValueId], Option<ValueId>)> = None;
    let ret_value: Option<ValueId>;

    loop {
        if !visited.insert(cur) {
            return ForwarderCheck::No;
        }
        let Some(b) = ir.block(cur) else {
            return ForwarderCheck::No;
        };
        if !b.catches.is_empty() {
            return ForwarderCheck::No;
        }
        for &ii in &b.insts {
            let Some(inst) = ir.inst(ii) else {
                return ForwarderCheck::No;
            };
            match inst.op {
                Op::Invoke {
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(callee),
                    args,
                    dst,
                } => {
                    let c_sym = program.symbols().method(callee);
                    let valid_part_target = part_types.contains(&c_sym.class)
                        && c_sym.proto == m_proto
                        && shape::method_def(program, callee).is_some_and(|(cd, md)| {
                            if cd.ty != c_sym.class || !md.access.is_static() {
                                return false;
                            }
                            let callee_name = shape::name(program, callee);
                            if callee_name == m_name {
                                return true;
                            }
                            // R8 renames `k = 4` facade forwarders and `k = 5` part targets
                            // independently (e.g. `BuildersKt.withContext` -> `Ll70/i;->j`
                            // forwarding 1:1 to `Ll70/k;->e`). Only allow mismatched names when
                            // R8 actually renamed at least one side.
                            let m_short = is_r8_short_method_name(m_name);
                            let c_short = is_r8_short_method_name(callee_name);
                            if m_short && c_short {
                                return true;
                            }
                            let callee_km_name_differs = kp
                                .decl_of_method(callee)
                                .and_then(|d| kp.index().function(d))
                                .and_then(|f| f.signature.as_ref())
                                .is_some_and(|sig| sig.name != callee_name);
                            let part_has_same_name_overload = cd.methods.iter().any(|pm| {
                                pm.id != callee
                                    && pm.access.is_static()
                                    && shape::name(program, pm.id) == m_name
                                    && program.symbols().method(pm.id).proto == m_proto
                            });
                            !part_has_same_name_overload
                                && (m_short || c_short || callee_km_name_differs)
                        });
                    if main_call.is_some() || !valid_part_target {
                        return ForwarderCheck::No;
                    }
                    main_call = Some((callee, ir.operands_of(args), dst));
                }
                _ => return ForwarderCheck::No,
            }
        }
        match b.term {
            Terminator::Goto(next) => {
                cur = next;
            }
            Terminator::Return(rv) => {
                ret_value = rv;
                break;
            }
            _ => return ForwarderCheck::No,
        }
    }

    // Reject any unreachable blocks.
    if visited.len() != ir.blocks.len() {
        return ForwarderCheck::No;
    }

    let Some((callee, args, dst)) = main_call else {
        return ForwarderCheck::No;
    };

    // §1.3: exact 1-to-1 forwarding of all parameters in order, and returning its result.
    if args != ir.params.as_slice() {
        return ForwarderCheck::No;
    }

    let ret_ok = if is_void {
        ret_value.is_none() && dst.is_none()
    } else {
        ret_value.is_some() && ret_value == dst
    };
    if ret_ok {
        ForwarderCheck::Yes(callee)
    } else {
        ForwarderCheck::No
    }
}

/// Forms file groups for Kotlin units (`docs/KOTLIN.md` §1.3).
fn build_file_groups(
    kp: &KotlinProgram,
    program: &Program<'_>,
    units: &[UnitPlan],
    is_kotlin: &[bool],
) -> (Vec<u32>, BTreeMap<u32, Vec<UnitId>>) {
    let n = units.len();
    let mut groups: Vec<u32> = (0..n)
        .map(|i| u32::try_from(i).unwrap_or(u32::MAX))
        .collect();
    let mut buckets: BTreeMap<(String, String), Vec<UnitId>> = BTreeMap::new();

    for (i, u) in units.iter().enumerate() {
        if !is_kotlin.get(i).copied().unwrap_or(false) {
            continue;
        }
        let uid = UnitId(u32::try_from(i).unwrap_or(u32::MAX));
        let Some(top_def) = program.get_class_by_id(u.top()) else {
            continue;
        };
        let pkg = desc_package(program.symbols().type_desc(top_def.ty)).to_owned();
        if let Some(sf) = common_kt_source_file(kp, program, u) {
            buckets.entry((pkg, sf)).or_default().push(uid);
        }
    }

    let mut group_members: BTreeMap<u32, Vec<UnitId>> = BTreeMap::new();
    for (_key, members) in buckets {
        // At most one file facade (k = 2) per group; extra facades become their own group.
        let mut main_group = Vec::new();
        let mut seen_facade = false;
        for uid in members {
            let Some(u) = units.get(uid.index()) else {
                continue;
            };
            let top = u.top();
            let is_facade = matches!(
                kp.metadata(top).map(|m| &m.metadata),
                Some(KotlinMetadata::FileFacade(_) | KotlinMetadata::MultiFileClassPart { .. })
            ) || (kp.options().stripped != StrippedKotlinMode::Off
                && kp.facts().is_structural_facade(top));
            if is_facade {
                if seen_facade {
                    if let Some(slot) = groups.get_mut(uid.index()) {
                        *slot = uid.0;
                    }
                    group_members.insert(uid.0, vec![uid]);
                    continue;
                }
                seen_facade = true;
            }
            main_group.push(uid);
        }
        if let Some(&first) = main_group.first() {
            let gid = first.0;
            for &uid in &main_group {
                if let Some(slot) = groups.get_mut(uid.index()) {
                    *slot = gid;
                }
            }
            group_members.insert(gid, main_group);
        }
    }

    // Ensure every unit (Java or ungrouped Kotlin) has a group_members entry.
    for (i, &gid) in groups.iter().enumerate() {
        let uid = UnitId(u32::try_from(i).unwrap_or(u32::MAX));
        group_members.entry(gid).or_insert_with(|| vec![uid]);
    }

    (groups, group_members)
}

fn is_synthetic_source_file(sf: &str) -> bool {
    sf == "SourceFile" || sf == "D8$$SyntheticClass" || sf == "R8$$SyntheticClass"
}

/// Returns the shared `SourceFile` ending in `.kt` (and not a compiler/d8/R8 placeholder) if
/// `unit.top()` and all non-synthetic / non-fold-hidden classes of `unit` carry that exact
/// `SourceFile`. Fold-hidden or synthetic classes (such as d8 lambdas with
/// `D8$$SyntheticClass`) with absent or placeholder `SourceFile` are skipped.
#[allow(
    clippy::case_sensitive_file_extension_comparisons,
    reason = "DEX SourceFile attributes for Kotlin files end literally in `.kt` (KOTLIN §1.3)"
)]
fn common_kt_source_file(
    kp: &KotlinProgram,
    program: &Program<'_>,
    unit: &UnitPlan,
) -> Option<String> {
    let top_def = program.get_class_by_id(unit.top())?;
    let top_sf = top_def
        .source_file
        .and_then(|s| program.symbols().get_string(s))?;
    if is_synthetic_source_file(top_sf) || !top_sf.ends_with(".kt") {
        return None;
    }
    for &cid in unit.classes() {
        if cid == unit.top() {
            continue;
        }
        let def = program.get_class_by_id(cid)?;
        let sf = def
            .source_file
            .and_then(|s| program.symbols().get_string(s));
        let skippable = kp.facts().is_fold_hidden_class(cid) || def.access.is_synthetic();
        match sf {
            None if skippable => {}
            Some(s) if skippable && is_synthetic_source_file(s) => {}
            Some(s) if s == top_sf => {}
            _ => return None,
        }
    }
    Some(top_sf.to_owned())
}

fn desc_package(desc: &str) -> &str {
    let inner = desc
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .unwrap_or(desc);
    internal_package(inner)
}

fn internal_package(internal: &str) -> &str {
    internal.rfind('/').map_or("", |i| &internal[..i])
}

#[derive(Clone, Copy, Default)]
struct JvmDefaultSignals {
    has_default_impls: bool,
    has_iface_body: bool,
    has_jd_access: bool,
}

impl JvmDefaultSignals {
    const fn merge(self, other: Self) -> Self {
        Self {
            has_default_impls: self.has_default_impls || other.has_default_impls,
            has_iface_body: self.has_iface_body || other.has_iface_body,
            has_jd_access: self.has_jd_access || other.has_jd_access,
        }
    }

    const fn mode(self) -> JvmDefaultMode {
        if self.has_jd_access || (self.has_default_impls && self.has_iface_body) {
            JvmDefaultMode::Enable
        } else if self.has_default_impls {
            JvmDefaultMode::Disable
        } else if self.has_iface_body {
            JvmDefaultMode::NoCompatibility
        } else {
            JvmDefaultMode::Enable
        }
    }
}

fn unit_jvm_default_signals(
    kp: &KotlinProgram,
    program: &Program<'_>,
    unit: &UnitPlan,
) -> JvmDefaultSignals {
    let mut sig = JvmDefaultSignals::default();
    for &cid in unit.classes() {
        let Some(def) = program.get_class_by_id(cid) else {
            continue;
        };
        if is_default_impls_class(kp, program, def, |c| unit.classes().contains(&c)) {
            sig.has_default_impls = true;
        }
        if def.access.is_interface() {
            for m in &def.methods {
                if !m.access.is_static() && !m.access.is_abstract() && m.code.is_some() {
                    sig.has_iface_body = true;
                }
                if m.access.is_static() && m.access.is_synthetic() {
                    let name = shape::name(program, m.id);
                    if name.starts_with("access$") && name.ends_with("$jd") {
                        sig.has_jd_access = true;
                    }
                }
            }
        }
        for m in &def.methods {
            if m.code.is_none() {
                continue;
            }
            for (_, callee, kind) in program.callees(m.id) {
                if kind == InvokeKind::Static {
                    let target_ty = program.symbols().method(callee).class;
                    if is_default_impls_type(kp, program, target_ty) {
                        sig.has_default_impls = true;
                    }
                }
            }
        }
    }
    sig
}

fn compute_jvm_default_modes(
    kp: &KotlinProgram,
    program: &Program<'_>,
    units: &[UnitPlan],
    group_members: &BTreeMap<u32, Vec<UnitId>>,
    cancel: Option<&AtomicBool>,
) -> Option<Vec<JvmDefaultMode>> {
    let per_unit: Vec<JvmDefaultSignals> = units
        .par_iter()
        .map(|u| {
            if is_cancelled(cancel) {
                return JvmDefaultSignals::default();
            }
            unit_jvm_default_signals(kp, program, u)
        })
        .collect();
    if is_cancelled(cancel) {
        return None;
    }
    let mut modes = vec![JvmDefaultMode::Enable; units.len()];
    for members in group_members.values() {
        let mut combined = JvmDefaultSignals::default();
        for &uid in members {
            if let Some(&s) = per_unit.get(uid.index()) {
                combined = combined.merge(s);
            }
        }
        let mode = combined.mode();
        for &uid in members {
            if let Some(slot) = modes.get_mut(uid.index()) {
                *slot = mode;
            }
        }
    }
    Some(modes)
}

/// Per-unit string concatenation mode votes (`docs/KOTLIN.md` §4.7).
#[derive(Clone, Copy, Default)]
struct ConcatVotes {
    indy: u32,
    inline: u32,
}

impl ConcatVotes {
    const fn merge(self, other: Self) -> Self {
        Self {
            indy: self.indy.saturating_add(other.indy),
            inline: self.inline.saturating_add(other.inline),
        }
    }

    const fn mode(self) -> ConcatMode {
        if self.inline > self.indy {
            ConcatMode::Inline
        } else {
            ConcatMode::Indy
        }
    }
}

/// Computes per-unit [`ConcatMode`] (`Indy` vs `Inline`) from deciding `StringBuilder` chains
/// across Kotlin units, propagated over file groups (`docs/KOTLIN.md` §4.7).
fn compute_concat_modes(
    program: &Program<'_>,
    units: &[UnitPlan],
    is_kotlin: &[bool],
    group_members: &BTreeMap<u32, Vec<UnitId>>,
    lift_other: LiftOther<'_>,
    fuel: &mut Fuel,
    cancel: Option<&AtomicBool>,
) -> Option<Vec<ConcatMode>> {
    let mut modes = vec![ConcatMode::Indy; units.len()];
    let sb_ty = program.symbols().lookup_type("Ljava/lang/StringBuilder;");
    let mut per_unit = vec![ConcatVotes::default(); units.len()];

    if !fuel.is_exhausted() {
        let initial_avail = fuel.remaining();
        let parallel: Vec<Option<(ConcatVotes, u64)>> = units
            .par_iter()
            .enumerate()
            .map(|(i, u)| {
                if !is_kotlin.get(i).copied().unwrap_or(false) || is_cancelled(cancel) {
                    return None;
                }
                let mut local_fuel = Fuel::new(initial_avail);
                let votes = unit_concat_votes(program, u, sb_ty, lift_other, &mut local_fuel);
                let spent = initial_avail.saturating_sub(local_fuel.remaining());
                Some((votes, spent))
            })
            .collect();
        if is_cancelled(cancel) {
            return None;
        }

        let mut fallback_from: Option<usize> = None;
        for (i, item) in parallel.into_iter().enumerate() {
            let Some((votes, spent)) = item else {
                continue;
            };
            if fuel.is_exhausted() || fuel.remaining() <= spent {
                fallback_from = Some(i);
                break;
            }
            let _ = fuel.consume(spent);
            if let Some(slot) = per_unit.get_mut(i) {
                *slot = votes;
            }
        }

        if let Some(start_i) = fallback_from {
            for (i, u) in units.iter().enumerate().skip(start_i) {
                if !is_kotlin.get(i).copied().unwrap_or(false) {
                    continue;
                }
                if is_cancelled(cancel) {
                    return None;
                }
                if fuel.is_exhausted() {
                    break;
                }
                let votes = unit_concat_votes(program, u, sb_ty, lift_other, fuel);
                if let Some(slot) = per_unit.get_mut(i) {
                    *slot = votes;
                }
            }
        }
    }

    for members in group_members.values() {
        let mut combined = ConcatVotes::default();
        for &uid in members {
            if let Some(&v) = per_unit.get(uid.index()) {
                combined = combined.merge(v);
            }
        }
        let mode = combined.mode();
        for &uid in members {
            if let Some(slot) = modes.get_mut(uid.index()) {
                *slot = mode;
            }
        }
    }
    Some(modes)
}

/// Cap on deciding chains inspected per unit so plan time stays linear even on huge units.
const MAX_CONCAT_VOTES_PER_UNIT: u32 = 64;

fn unit_concat_votes(
    program: &Program<'_>,
    unit: &UnitPlan,
    sb_ty: Option<TypeId>,
    lift_other: LiftOther<'_>,
    fuel: &mut Fuel,
) -> ConcatVotes {
    let mut votes = ConcatVotes::default();
    let symbols = program.symbols();
    for &cid in unit.classes() {
        let Some(def) = program.get_class_by_id(cid) else {
            continue;
        };
        for m in &def.methods {
            if votes.indy.saturating_add(votes.inline) >= MAX_CONCAT_VOTES_PER_UNIT
                || fuel.is_exhausted()
            {
                return votes;
            }
            if m.code.is_none() {
                continue;
            }
            // Pre-filter without lifting: only lift methods that call StringBuilder.toString +
            // append, or an invoke-custom concat site.
            let mut has_sb_to_string = false;
            let mut has_sb_append = false;
            let mut has_custom = false;
            for (_, callee, kind) in program.callees(m.id) {
                if kind == InvokeKind::Custom {
                    has_custom = true;
                }
                if let Some(sb) = sb_ty {
                    if symbols.method(callee).class == sb {
                        let name = shape::name(program, callee);
                        if name == "toString"
                            && shape::proto_desc(program, callee) == "()Ljava/lang/String;"
                        {
                            has_sb_to_string = true;
                        } else if name == "append" {
                            has_sb_append = true;
                        }
                    }
                }
            }
            if !(has_custom || has_sb_to_string && has_sb_append) {
                continue;
            }
            let Some(ir) = lift_other(m.id) else {
                let _ = fuel.consume(8);
                continue;
            };
            let cost = (ir.insts.len() as u64).max(1);
            if fuel.consume(cost).is_err() {
                return votes;
            }
            let mv = ir_concat_votes(program, &ir, sb_ty, fuel);
            votes = votes.merge(mv);
            if fuel.is_exhausted() {
                return votes;
            }
        }
    }
    votes
}

/// Whether `StringBuilder.append`'s parameter type may have a mutable `toString()` (i.e. anything
/// other than a primitive or `java.lang.String`).
fn append_param_may_be_mutable(program: &Program<'_>, am: MethodId) -> bool {
    let symbols = program.symbols();
    let Some(proto) = symbols.get_proto(symbols.method(am).proto) else {
        return true;
    };
    let Some(&p0) = proto.params.first() else {
        return false;
    };
    !matches!(
        symbols.type_desc(p0),
        "Z" | "B" | "S" | "C" | "I" | "J" | "F" | "D" | "Ljava/lang/String;"
    )
}

/// Classifies each deciding `StringBuilder` chain in `ir` as `Indy` or `Inline`, charging `fuel`
/// proportional to scanned instructions.
///
/// Exposed `pub(crate)` so `pass/templates.rs` can classify individual chains by the same rule.
pub(crate) fn classify_ir_concat_chains(
    program: &Program<'_>,
    ir: &dexrs_ir::MethodIr,
    sb_ty: Option<TypeId>,
    fuel: &mut Fuel,
) -> BTreeMap<dexrs_model::CodeUnit, ConcatMode> {
    use dexrs_ir::{InvokeTarget, Op, ValueId};

    let mut out = BTreeMap::new();
    if fuel.is_exhausted() {
        return out;
    }
    let symbols = program.symbols();

    // Count uses of each ValueId across the whole IR so we know whether a pre-SB value is a
    // single-use anonymous temp (Indy hoisted operand) vs a shared/named local.
    let mut use_count: BTreeMap<ValueId, u32> = BTreeMap::new();
    for inst in &ir.insts {
        if fuel.consume(1).is_err() {
            return out;
        }
        for u in ir.uses_of(inst) {
            *use_count.entry(u).or_insert(0) += 1;
        }
    }
    for b in &ir.blocks {
        if fuel.consume(1).is_err() {
            return out;
        }
        for u in b.term.uses().into_iter().flatten() {
            *use_count.entry(u).or_insert(0) += 1;
        }
    }

    for b in &ir.blocks {
        if fuel.is_exhausted() {
            return out;
        }
        // Single O(|b|) precomputation per block:
        // - `def_pos`: defining position and op for each value defined in this block
        // - `non_trivial_prefix[i]`: count of non-Const/non-Phi instructions in `b.insts[0..i]`
        // - `sb_inits`: positions of `StringBuilder.<init>(sb_val, [opt_arg])` per `sb_val`
        let mut def_pos: BTreeMap<ValueId, (usize, &Op)> = BTreeMap::new();
        let mut non_trivial_prefix: Vec<usize> = Vec::with_capacity(b.insts.len() + 1);
        non_trivial_prefix.push(0);
        let mut sb_inits: BTreeMap<ValueId, Vec<(usize, Option<ValueId>)>> = BTreeMap::new();
        let mut running = 0usize;

        for (pos, &iid) in b.insts.iter().enumerate() {
            if fuel.consume(1).is_err() {
                return out;
            }
            let Some(inst) = ir.inst(iid) else {
                non_trivial_prefix.push(running);
                continue;
            };
            if !matches!(inst.op, Op::Const { .. } | Op::Phi { .. }) {
                running += 1;
            }
            non_trivial_prefix.push(running);
            if let Some(dst) = inst.op.dst() {
                def_pos.insert(dst, (pos, &inst.op));
            }
            match inst.op {
                Op::Invoke {
                    target: InvokeTarget::CallSite(_),
                    ..
                } => {
                    out.insert(inst.at, ConcatMode::Indy);
                }
                Op::Invoke {
                    target: InvokeTarget::Method(cm),
                    args: c_args,
                    ..
                } if sb_ty.is_some_and(|sb| symbols.method(cm).class == sb)
                    && shape::name(program, cm) == "<init>" =>
                {
                    let ops = ir.operands_of(c_args);
                    if let Some(&recv) = ops.first() {
                        sb_inits
                            .entry(recv)
                            .or_default()
                            .push((pos, ops.get(1).copied()));
                    }
                }
                _ => {}
            }
        }
        let Some(sb) = sb_ty else { continue };

        // Walk backward from each `StringBuilder.toString()` call in this block.
        for (ts_pos, &ts_iid) in b.insts.iter().enumerate() {
            if fuel.consume(1).is_err() {
                return out;
            }
            let Some(ts_inst) = ir.inst(ts_iid) else {
                continue;
            };
            let Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                ..
            } = ts_inst.op
            else {
                continue;
            };
            if symbols.method(m).class != sb
                || shape::name(program, m) != "toString"
                || shape::proto_desc(program, m) != "()Ljava/lang/String;"
            {
                continue;
            }
            let Some(&sb_val) = ir.operands_of(args).first() else {
                continue;
            };
            // Trace the append chain back to `new StringBuilder` in the same block.
            let mut cur = sb_val;
            let mut chain_iids: BTreeSet<usize> = BTreeSet::new();
            chain_iids.insert(ts_pos);
            let mut appended_args: Vec<(ValueId, bool)> = Vec::new();
            let mut steps = 0usize;
            let new_pos = loop {
                steps += 1;
                if steps > 512 || fuel.consume(1).is_err() {
                    break None;
                }
                let Some(&(pos, op)) = def_pos.get(&cur) else {
                    break None;
                };
                match op {
                    Op::NewInstance { ty, .. } if *ty == sb => {
                        chain_iids.insert(pos);
                        break Some(pos);
                    }
                    Op::Invoke {
                        target: InvokeTarget::Method(am),
                        args: a_args,
                        ..
                    } if symbols.method(*am).class == sb
                        && shape::name(program, *am) == "append" =>
                    {
                        chain_iids.insert(pos);
                        let ops = ir.operands_of(*a_args);
                        let (Some(&recv), Some(&arg)) = (ops.first(), ops.get(1)) else {
                            break None;
                        };
                        appended_args.push((arg, append_param_may_be_mutable(program, *am)));
                        cur = recv;
                    }
                    _ => break None,
                }
            };
            let Some(new_pos) = new_pos else { continue };
            if new_pos >= ts_pos {
                continue;
            }
            appended_args.reverse();

            // O(1) interleaved-work check via `non_trivial_prefix` and pre-indexed `sb_inits`:
            // count chain instructions strictly inside `(new_pos, ts_pos)` and compare against
            // `non_trivial_prefix[ts_pos] - non_trivial_prefix[new_pos + 1]`.
            let mut chain_mid_count = chain_iids
                .iter()
                .filter(|&&p| p > new_pos && p < ts_pos)
                .count();
            let new_sb_val = b
                .insts
                .get(new_pos)
                .and_then(|&iid| ir.inst(iid))
                .and_then(|i| i.op.dst());
            if let Some(sv) = new_sb_val {
                if let Some(inits) = sb_inits.get(&sv) {
                    for &(init_pos, opt_arg) in inits {
                        if init_pos > new_pos && init_pos < ts_pos {
                            if !chain_iids.contains(&init_pos) {
                                chain_mid_count += 1;
                            }
                            if let Some(init_arg) = opt_arg {
                                appended_args.insert(0, (init_arg, false));
                            }
                        }
                    }
                }
            }
            let total_non_trivial = non_trivial_prefix
                .get(ts_pos)
                .copied()
                .unwrap_or(0)
                .saturating_sub(non_trivial_prefix.get(new_pos + 1).copied().unwrap_or(0));
            if total_non_trivial > chain_mid_count {
                out.insert(ts_inst.at, ConcatMode::Inline);
                continue;
            }

            // No interleaved work: deciding for `Indy` when operands are hoisted before `new_pos`
            // in order, with either >= 2 single-use effectful operands OR >= 1 single-use effectful
            // operand preceded by a potentially mutable operand (e.g. `"$a${b.append(\"y\")}"`).
            let mut prev_pos: Option<usize> = None;
            let mut hoisted_effectful = 0u32;
            let mut saw_mutable_earlier = false;
            let mut saw_mutable_before_hoisted = false;
            let mut ordered = true;
            for &(arg, may_be_mutable) in &appended_args {
                if let Some(&(apos, aop)) = def_pos.get(&arg) {
                    let effectful = apos < new_pos
                        && use_count.get(&arg).copied().unwrap_or(0) == 1
                        && matches!(
                            aop,
                            Op::Invoke { .. }
                                | Op::NewInstance { .. }
                                | Op::NewArray { .. }
                                | Op::FilledNewArray { .. }
                                | Op::InstanceGet { .. }
                                | Op::StaticGet { .. }
                                | Op::ArrayGet { .. }
                        );
                    if effectful {
                        if saw_mutable_earlier {
                            saw_mutable_before_hoisted = true;
                        }
                        if let Some(pp) = prev_pos {
                            if apos < pp {
                                ordered = false;
                            }
                        }
                        prev_pos = Some(apos);
                        hoisted_effectful += 1;
                    }
                }
                if may_be_mutable {
                    saw_mutable_earlier = true;
                }
            }
            if ordered
                && (hoisted_effectful >= 2
                    || (hoisted_effectful >= 1 && saw_mutable_before_hoisted))
            {
                out.insert(ts_inst.at, ConcatMode::Indy);
            }
        }
    }
    out
}

fn ir_concat_votes(
    program: &Program<'_>,
    ir: &dexrs_ir::MethodIr,
    sb_ty: Option<TypeId>,
    fuel: &mut Fuel,
) -> ConcatVotes {
    let mut votes = ConcatVotes::default();
    for mode in classify_ir_concat_chains(program, ir, sb_ty, fuel).into_values() {
        match mode {
            ConcatMode::Indy => votes.indy = votes.indy.saturating_add(1),
            ConcatMode::Inline => votes.inline = votes.inline.saturating_add(1),
        }
    }
    votes
}

fn unit_module_name(kp: &KotlinProgram, unit: &UnitPlan) -> Box<str> {
    if let Some(meta) = kp.metadata(unit.top()) {
        let name = match &meta.metadata {
            KotlinMetadata::Class(c) => Some(c.module_name.as_str()),
            KotlinMetadata::FileFacade(p)
            | KotlinMetadata::MultiFileClassPart { package: p, .. } => Some(p.module_name.as_str()),
            _ => None,
        };
        if let Some(name) = name {
            if !name.is_empty() {
                return name.into();
            }
        }
    }
    crate::DEFAULT_MODULE_NAME.into()
}

/// Computes, in one O(M + C + X) pass, which classes carry a strong structural Kotlin signal
/// under `StrippedKotlinMode::Auto` or `StrippedKotlinMode::All`.
fn collect_structural_kotlin_classes(kp: &KotlinProgram, program: &Program<'_>) -> Vec<bool> {
    let s = program.symbols();
    let rt = kp.runtime();
    let facts = kp.facts();

    let num_classes = program
        .classes()
        .map(|c| c.id.index().saturating_add(1))
        .max()
        .unwrap_or(0);
    let mut strong_class = vec![false; num_classes];
    if num_classes == 0 {
        return strong_class;
    }

    let mark_class = |cid: ClassId, flags: &mut [bool]| {
        if let Some(slot) = flags.get_mut(cid.index()) {
            *slot = true;
        }
    };
    let mark_method_owner = |m: MethodId, flags: &mut [bool]| {
        if let Some((cd, _)) = program.method_def(m) {
            if let Some(slot) = flags.get_mut(cd.id.index()) {
                *slot = true;
            }
        }
    };

    let program_has_strong_runtime = rt.get(RuntimeRole::Unit).is_resolved()
        || rt.get(RuntimeRole::FunctionFamily).is_resolved()
        || rt.get(RuntimeRole::Continuation).is_resolved()
        || rt.get(RuntimeRole::Composer).is_resolved();

    // 1. Collect strong Kotlin runtime types into a dense bitset indexed by `TypeId`.
    let mut is_strong_type = vec![false; s.type_count()];
    let mut mark_ty = |ty: TypeId| {
        if let Some(slot) = is_strong_type.get_mut(ty.index()) {
            *slot = true;
        }
    };

    for role in [
        RuntimeRole::Continuation,
        RuntimeRole::BaseContinuationImpl,
        RuntimeRole::ContinuationImpl,
        RuntimeRole::SuspendLambda,
        RuntimeRole::RestrictedContinuationImpl,
        RuntimeRole::RestrictedSuspendLambda,
        RuntimeRole::CoroutineSingletons,
        RuntimeRole::Composer,
        RuntimeRole::FunctionFamily,
        RuntimeRole::Lambda,
        RuntimeRole::FunctionReferenceImpl,
        RuntimeRole::Unit,
        RuntimeRole::DefaultConstructorMarker,
        RuntimeRole::DebugMetadata,
    ] {
        for ty in rt.types(role) {
            mark_ty(ty);
        }
    }
    // `RefBoxes` shape resolution can match a plain Java 1-field `Serializable` class when no
    // strong Kotlin runtime is present (e.g. `hink`); require either a strong Kotlin runtime or
    // canonical `Name`/`Reference` resolution.
    let ref_boxes_trusted = program_has_strong_runtime
        || matches!(
            rt.get(RuntimeRole::RefBoxes),
            RoleResolution::Resolved {
                by: ResolvedBy::Name | ResolvedBy::Reference,
                ..
            }
        );
    if ref_boxes_trusted {
        for ty in rt.types(RuntimeRole::RefBoxes) {
            mark_ty(ty);
        }
    }
    for desc in [
        "Lkotlin/NoWhenBranchMatchedException;",
        "Lkotlin/KotlinNothingValueException;",
    ] {
        if let Some(ty) = s.lookup_type(desc) {
            mark_ty(ty);
        }
    }
    if program_has_strong_runtime
        || matches!(
            rt.get(RuntimeRole::ThrowUninitializedProperty),
            RoleResolution::Resolved {
                by: ResolvedBy::Name | ResolvedBy::Reference,
                ..
            }
        )
    {
        if let Some(ty) = s.lookup_type("Lkotlin/UninitializedPropertyAccessException;") {
            mark_ty(ty);
        }
    }

    // 2. Mark prototypes referencing any strong Kotlin type in O(|protos|).
    let mut is_strong_proto = vec![false; s.proto_count()];
    for pid in s.proto_ids() {
        let p = s.proto(pid);
        let hit = is_strong_type.get(p.ret.index()).copied().unwrap_or(false)
            || p.params
                .iter()
                .any(|t| is_strong_type.get(t.index()).copied().unwrap_or(false));
        if hit {
            if let Some(slot) = is_strong_proto.get_mut(pid.index()) {
                *slot = true;
            }
        }
    }

    // 3. Direct xref sweep over strong types, fields, methods, runtime roles, and coroutine string.
    for tid in s.type_ids() {
        if is_strong_type.get(tid.index()).copied().unwrap_or(false) {
            for site in program.xrefs_to_type(tid) {
                mark_method_owner(site.method, &mut strong_class);
            }
        }
    }
    for fid in s.field_ids() {
        let fs = s.field(fid);
        if is_strong_type
            .get(fs.class.index())
            .copied()
            .unwrap_or(false)
            || is_strong_type.get(fs.ty.index()).copied().unwrap_or(false)
        {
            for site in program.xrefs_to_field(fid) {
                mark_method_owner(site.method, &mut strong_class);
            }
        }
    }
    for mid in s.method_ids() {
        let ms = s.method(mid);
        if is_strong_type
            .get(ms.class.index())
            .copied()
            .unwrap_or(false)
            || is_strong_proto
                .get(ms.proto.index())
                .copied()
                .unwrap_or(false)
        {
            for site in program.xrefs_to_method(mid) {
                mark_method_owner(site.method, &mut strong_class);
            }
        }
    }
    for role in [RuntimeRole::Unit, RuntimeRole::CoroutineSingletons] {
        for fid in rt.fields(role) {
            for site in program.xrefs_to_field(fid) {
                mark_method_owner(site.method, &mut strong_class);
            }
        }
    }
    for role in [
        RuntimeRole::ThrowOnFailure,
        RuntimeRole::GetCoroutineSuspended,
        RuntimeRole::NullOutSpilledVariable,
        RuntimeRole::StartRestartGroup,
        RuntimeRole::EndRestartGroup,
        RuntimeRole::UpdateScope,
        RuntimeRole::RememberComposableLambda,
        RuntimeRole::ComposableLambda,
        RuntimeRole::ComposableLambdaInstance,
    ] {
        for mid in rt.methods(role) {
            for site in program.xrefs_to_method(mid) {
                mark_method_owner(site.method, &mut strong_class);
            }
        }
    }
    if let Some(rbi_str) = s.lookup_string(RESUME_BEFORE_INVOKE) {
        for site in program.xrefs_to_string(rbi_str) {
            mark_method_owner(site.method, &mut strong_class);
        }
    }
    for &outline in facts.resume_before_invoke_outlines() {
        mark_method_owner(outline, &mut strong_class);
        for site in program.xrefs_to_method(outline) {
            mark_method_owner(site.method, &mut strong_class);
        }
    }

    // 4. Fact-backed strong class signals: machines, Compose, Kotlin lambdas/refs, `$default`,
    //    `$WhenMappings`.
    for &cid in facts.machines().keys() {
        mark_class(cid, &mut strong_class);
    }
    for &m in facts.composables() {
        mark_method_owner(m, &mut strong_class);
    }
    for &m in facts.composable_callers() {
        mark_method_owner(m, &mut strong_class);
    }
    for &cid in facts.singleton_holders().keys() {
        mark_class(cid, &mut strong_class);
    }
    for &cid in facts.kotlin_class_lambdas() {
        mark_class(cid, &mut strong_class);
    }
    for &cid in facts.function_references() {
        mark_class(cid, &mut strong_class);
    }
    let func_family: BTreeSet<TypeId> = rt.types(RuntimeRole::FunctionFamily).into_iter().collect();
    if !func_family.is_empty() {
        for &cid in facts.object_class_lambdas() {
            if program
                .get_class_by_id(cid)
                .is_some_and(|d| d.interfaces.iter().any(|i| func_family.contains(i)))
            {
                mark_class(cid, &mut strong_class);
            }
        }
    }
    for &stub_m in facts.default_stubs().keys() {
        mark_method_owner(stub_m, &mut strong_class);
    }
    for (&cid, mc) in facts.mapping_classes() {
        // Java `javac` emits `$SwitchMap` classes with the same shape as Kotlin `$WhenMappings`;
        // only treat as a Kotlin signal when a strong Kotlin runtime is present or canonical
        // Kotlin `$WhenMappings`/`$EnumSwitchMapping$` names remain.
        let kotlin_named = program.get_class_by_id(cid).is_some_and(|d| {
            s.type_desc(d.ty).ends_with("$WhenMappings;")
                || mc.fields.iter().any(|&f| {
                    s.get_string(s.field(f).name)
                        .is_some_and(|n| n.starts_with("$EnumSwitchMapping$"))
                })
        });
        if program_has_strong_runtime || kotlin_named {
            mark_class(cid, &mut strong_class);
        }
    }

    // 5. Class declaration pass: supertypes, field types, method signatures, and composable class.
    for def in program.classes() {
        let cid = def.id;
        if strong_class.get(cid.index()).copied().unwrap_or(false) {
            continue;
        }
        let hit = facts.is_composable_class(cid)
            || def
                .superclass
                .is_some_and(|t| is_strong_type.get(t.index()).copied().unwrap_or(false))
            || def
                .interfaces
                .iter()
                .any(|t| is_strong_type.get(t.index()).copied().unwrap_or(false))
            || def.fields.iter().any(|f| {
                is_strong_type
                    .get(s.field(f.id).ty.index())
                    .copied()
                    .unwrap_or(false)
            })
            || def.methods.iter().any(|m| {
                is_strong_proto
                    .get(s.method(m.id).proto.index())
                    .copied()
                    .unwrap_or(false)
            });
        if hit {
            mark_class(cid, &mut strong_class);
        }
    }

    // 6. `StrippedKotlinMode::All`: when the program has resolved a strong Kotlin runtime role,
    //    also promote units calling Intrinsics (`areEqual`, `checkNotNull*`,
    //    `throwUninitializedProperty`) or matching `facts.objects()`.
    if kp.options().stripped == StrippedKotlinMode::All && program_has_strong_runtime {
        for &cid in facts.objects() {
            mark_class(cid, &mut strong_class);
        }
        for role in [
            RuntimeRole::AreEqual,
            RuntimeRole::AreEqualIeee,
            RuntimeRole::CheckNotNullParameter,
            RuntimeRole::CheckParameterIsNotNull,
            RuntimeRole::CheckNotNullExpressionValue,
            RuntimeRole::CheckExpressionValueIsNotNull,
            RuntimeRole::CheckNotNull,
            RuntimeRole::CheckNotNullMessage,
            RuntimeRole::ThrowUninitializedProperty,
        ] {
            for mid in rt.methods(role) {
                for site in program.xrefs_to_method(mid) {
                    mark_method_owner(site.method, &mut strong_class);
                }
            }
        }
    }

    strong_class
}

/// Whether metadata-less unit `unit` has a strong structural Kotlin signal in `strong_class`.
fn is_structural_kotlin_unit(unit: &UnitPlan, strong_class: &[bool]) -> bool {
    unit.classes()
        .iter()
        .any(|cid| strong_class.get(cid.index()).copied().unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cx::KotlinStage;

    #[test]
    fn propagate_fallbacks_handles_plain_java_singleton_holder_caller() {
        // Unit 0: Kotlin candidate holding singleton holder ClassId(10).
        // Unit 1: Kotlin candidate calling holder getter.
        // Unit 2: Plain Java (non-candidate) unit calling holder getter.
        let program = Program::new();
        let opts = crate::plan::KotlinOptions::default();
        let mut fuel = Fuel::new(100_000);
        let lift = |_: MethodId| None;
        let kp = crate::plan::plan(&program, &opts, &lift, &mut fuel);

        let mut class_to_unit = ClassUnitMap::default();
        class_to_unit.insert(ClassId(10), UnitId(0));

        let is_candidate = vec![true, true, false];
        let mut is_kotlin = vec![true, true, false];
        let mut reasons = vec![Vec::new(); 3];
        let mut owner_deps = vec![BTreeSet::new(); 3];

        let mut holder_users: BTreeMap<ClassId, BTreeSet<UnitId>> = BTreeMap::new();
        let users = holder_users.entry(ClassId(10)).or_default();
        users.insert(UnitId(1));
        users.insert(UnitId(2)); // plain Java caller!

        let suspend_deps = vec![Vec::new(); 3];
        let composable_deps = vec![Vec::new(); 3];

        propagate_fallbacks(
            &kp,
            3,
            &class_to_unit,
            &is_candidate,
            &suspend_deps,
            &composable_deps,
            &holder_users,
            &mut is_kotlin,
            &mut reasons,
            &mut owner_deps,
            &mut fuel,
        );

        assert!(
            !is_kotlin[0],
            "holder unit must fall back when plain Java unit calls its getter"
        );
        assert!(!is_kotlin[1], "other Kotlin caller must fall back too");
        assert!(
            reasons[0]
                .iter()
                .any(|r| r.as_str() == "compose: singletons")
        );
        assert!(
            reasons[1]
                .iter()
                .any(|r| r.as_str() == "compose: singletons")
        );
    }

    #[test]
    fn compute_owner_sets_converges_beyond_33_hops_and_on_cycles() {
        let n = 60usize;
        let is_candidate = vec![true; n];
        let is_kotlin = vec![false; n];
        let mut reasons: Vec<Vec<KotlinRefusal>> =
            vec![vec![KotlinRefusal::new("coroutine: callee in Java unit")]; n];
        reasons[n - 1] = vec![KotlinRefusal::new("clinit: stub")];
        let mut owner_deps: Vec<BTreeSet<UnitId>> = vec![BTreeSet::new(); n];
        for (i, deps) in owner_deps.iter_mut().enumerate().take(n - 1) {
            deps.insert(UnitId((i + 1) as u32));
        }
        // Add a back-edge creating a cycle at the front.
        owner_deps[10].insert(UnitId(0));

        let owners = compute_owner_sets(n, &is_candidate, &is_kotlin, &reasons, &owner_deps);
        for (i, &o) in owners.iter().enumerate() {
            assert!(
                o.contains(KotlinStage::K2a),
                "unit {i} must inherit K2a from unit {} across {} hops, got {o}",
                n - 1,
                n - 1 - i
            );
            if i < n - 1 {
                assert!(o.contains(KotlinStage::K4));
            }
        }
    }

    #[test]
    fn languages_cancellable_honors_cancel_flag() {
        let program = Program::new();
        let opts = crate::plan::KotlinOptions::default();
        let mut fuel = Fuel::new(100_000);
        let lift = |_: MethodId| None;
        let kp = crate::plan::plan(&program, &opts, &lift, &mut fuel);
        let cancel = AtomicBool::new(true);
        let res = languages_cancellable(&kp, &program, &[], None, &lift, &mut fuel, Some(&cancel));
        assert!(
            res.is_none(),
            "pre-cancelled languages_cancellable must return None"
        );
        cancel.store(false, Ordering::Relaxed);
        let res = languages_cancellable(&kp, &program, &[], None, &lift, &mut fuel, Some(&cancel));
        assert!(
            res.is_some(),
            "uncancelled languages_cancellable must succeed"
        );
    }
}
