//! The merge of the class scans into the facts (`docs/DEOBF.md` §4.1 to §4.7, §10.4, §10.5,
//! §10.7, §12.3), once, in `ClassId` order.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use dexrs_ir::{
    ArrayData, Block, BlockId, ConstValue, Def, EdgeKind, Fuel, InstId, InvokeTarget, MethodIr, Op,
    Terminator, ValueId,
};
use dexrs_model::{
    ClassDef, FieldId, InvokeKind, MethodId, Program, Resolution, Role, StringId, Subtype, TypeId,
};
use dexrs_plugin::{ClassScan, StageCx, WireArray, WireValue};

use super::graph::{Chain, Graph, HIERARCHY_LIMIT, Supers, Supertypes};
use super::ir::{Descs, Use, Uses, invoke_names, is_const_string, value_type};
use super::purity::Purity;
use super::worlds::{FieldInfo, Out, Reflective, World};
use super::{
    ClassData, ClinitOrderRefusal, CtorScan, Denote, DuringEnlargement, Establish, IntHelperInst,
    IntHelperSummary, MAX_INT_HELPER_INSTS, SuperCall, UnresolvedWrite, UnscannedReason,
};
use crate::cfg::CfgDeobfOptions;
use crate::cfg::opaque::KnownBits32;
use crate::facts::{ClassFacts, EvalFacts, StaticIntRange, TrustCounts, TrustRule};
use crate::local::read_only_consumer;
use crate::options::DeobfOptions;

/// Maximum number of distinct constant values kept in a sound [`StaticIntRange`].
const MAX_STATIC_INT_RANGE_VALUES: usize = 32;

/// Maximum number of distinct writing methods inspected during dead-write promotion.
const MAX_PROMO_METHODS: usize = 1024;

/// Maximum number of dead-write promotion rounds in [`Merge::promote_dead_static_int_writes`].
const MAX_PROMO_ROUNDS: usize = 8;

/// Per-method fuel cap during dead-write promotion.
const PROMO_METHOD_FUEL: u64 = 250_000;

/// Total fuel cap across all dead-write promotion work in one merge.
const MAX_PROMO_TOTAL_FUEL: u64 = 40_000_000;

/// Maximum number of candidate classes inspected for post-promotion `<clinit>` table recovery.
const MAX_TABLE_RECOVERY_CLASSES: usize = 512;

/// Per-method fuel cap during post-promotion `<clinit>` table recovery.
const TABLE_RECOVERY_METHOD_FUEL: u64 = 250_000;

/// Total fuel cap across all post-promotion `<clinit>` table recovery work in one merge.
const MAX_TABLE_RECOVERY_TOTAL_FUEL: u64 = 40_000_000;

/// Maximum number of distinct caller methods lifted during static array getter verification.
const MAX_GETTER_VERIFY_CALLERS: usize = 512;

/// Per-caller lift and verification fuel cap during static array getter verification.
const GETTER_CALLER_FUEL: u64 = 250_000;

/// Total fuel cap across all static array getter verification work in one merge.
const MAX_GETTER_VERIFY_TOTAL_FUEL: u64 = 20_000_000;

/// Maximum deterministic prefix steps walked from `ir.entry` in post-promotion `<clinit>`
/// table recovery when a switch dispatcher remains live after a constant entry prefix.
const MAX_CLINIT_PREFIX_STEPS: usize = 16;

/// A candidate sound constant-set range for a static `int` field with constant-only
/// non-`<clinit>` writes.
#[derive(Clone, Debug)]
struct IntRangeCandidate {
    /// Declaring class of the field.
    class: TypeId,
    /// Initial value after `<clinit>` (from `<clinit>` simulation or DEX encoded default).
    v0: i32,
    /// Sound range and known-bits summary over `{v0, v1, ...}`.
    range: StaticIntRange,
    /// Distinct methods performing the non-`<clinit>` constant writes to this field.
    writers: BTreeSet<MethodId>,
    /// Whether ruling out reflective writes depended on `trust-statics` rule (a).
    rests_on_writes: bool,
}

fn charge(fuel: &mut Fuel, n: u64) -> Result<(), Out> {
    fuel.consume(n).map_err(|_| Out)
}

/// Which rules of §4.1's fifth assumption (`trust-statics`) the facts apply: `true` is the
/// strict rule, `false` sets it aside.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Rules {
    /// (a): unresolved writes reach static fields.
    writes: bool,
    /// (b): unresolved lookups make static arrays mutable.
    lookups: bool,
    /// (c): `during(D)` and §4.6 rule 3 follow framework-callback edges.
    callbacks: bool,
}

impl Rules {
    const STRICT: Self = Self {
        writes: true,
        lookups: true,
        callbacks: true,
    };
    const TRUSTING: Self = Self {
        writes: false,
        lookups: false,
        callbacks: false,
    };

    /// The run's rules.
    fn of(opts: &DeobfOptions) -> Self {
        if opts.trust_statics {
            Self::TRUSTING
        } else {
            Self::STRICT
        }
    }

    /// The variants that attribute a trusting fact to a rule: (a) strict, then (a) and (b),
    /// then all three, with the rule each adds.
    const LADDER: [(Self, TrustRule); 3] = [
        (
            Self {
                writes: true,
                lookups: false,
                callbacks: false,
            },
            TrustRule::Writes,
        ),
        (
            Self {
                writes: true,
                lookups: true,
                callbacks: false,
            },
            TrustRule::Lookups,
        ),
        (Self::STRICT, TrustRule::Callbacks),
    ];
}

/// One class's decided values, with the rule each rests on.
type Decided = (usize, ClassValues, Vec<(FieldId, TrustRule)>);

/// What [`Merge::static_values`] decides for one class under one set of rules.
#[derive(Debug, Default)]
struct ClassValues {
    /// The statics' values.
    values: Vec<(FieldId, WireValue)>,
    /// The candidates the unscanned methods disqualified.
    disabled: u64,
    /// The in-`<clinit>` reads (§4.6): code unit and value.
    reads: Vec<(dexrs_model::CodeUnit, WireValue)>,
    /// The `String` statics §4.6 rule 3 refused, with the site to report.
    refused: Vec<(FieldId, Option<(MethodId, dexrs_model::CodeUnit)>)>,
    /// Sound constant-set range candidates for static `int` fields with constant-only
    /// non-`<clinit>` writes.
    int_ranges: Vec<(FieldId, IntRangeCandidate)>,
}

/// Merges `scans` into the facts.
pub(crate) fn merge(
    program: &Program<'_>,
    scans: Vec<ClassScan>,
    cx: &StageCx<'_>,
    fuel: &mut Fuel,
) -> EvalFacts {
    let data = collect(program, scans);
    let mut facts = EvalFacts::new();
    for d in &data {
        for &(m, r) in &d.unscanned {
            facts.insert_unscanned(m, r);
        }
    }
    let opts = DeobfOptions::from_plugin(cx.opts);
    if Merge::run(program, &data, cx, &opts, fuel, &mut facts).is_ok() {
        return facts;
    }
    // Only the report's entries survive (§1.3 step 2).
    let mut empty = EvalFacts::new();
    for d in &data {
        for &(m, r) in &d.unscanned {
            empty.insert_unscanned(m, r);
        }
    }
    empty.set_exhausted();
    empty
}

/// The scans in `ClassId` order, one per class of the program: a missing or foreign scan
/// leaves its class with every method unscanned.
fn collect(program: &Program<'_>, scans: Vec<ClassScan>) -> Vec<ClassData> {
    let mut scans = scans.into_iter();
    let mut out = Vec::with_capacity(program.class_count());
    for cd in program.classes() {
        let own = scans
            .next()
            .and_then(|s| s.0.downcast::<ClassData>().ok())
            .map(|b| *b)
            .filter(|d| d.class == cd.id);
        out.push(own.unwrap_or_else(|| {
            let mut d = ClassData::new(cd.id, cd.ty);
            d.primary = program.role(cd.dex) == Role::Primary;
            d.unscanned = super::sim::methods_with_code(cd)
                .into_iter()
                .map(|m| (m, UnscannedReason::Budget))
                .collect();
            d
        }));
    }
    out
}

/// What the unscanned methods disqualify (§4.1). A method the facts cannot see may write
/// any field by reflection (`setAccessible(true)` lifts Java access), call any class-init
/// helper, and look up any class by a computed name, so one unscanned method disqualifies
/// every field of the program: no value, no instance string. The contract's narrower rule
/// (the fields Java access lets the method reach) is unsound under reflection.
#[derive(Default)]
struct Unscanned {
    any: bool,
    /// The classes with unscanned methods.
    classes: HashSet<TypeId>,
}

impl Unscanned {
    /// Whether an unscanned method could write a field.
    fn disqualifies(&self) -> bool {
        self.any
    }
}

/// A list of denotations, indexed for the question "does one cover this class?" (§4.2,
/// §4.3, §4.4): the classes named one by one, the roots of the `Sub` denotations, and
/// whether one denotes every class. A class is covered by a `Sub(t)` when `t` is one of its
/// supertypes, which one cached walk up from the class answers.
#[derive(Debug, Default)]
struct DenoteSet {
    all: bool,
    one: BTreeSet<TypeId>,
    sub: BTreeSet<TypeId>,
}

impl DenoteSet {
    fn new(list: &[Denote]) -> Self {
        let mut out = Self::default();
        for &d in list {
            match d {
                Denote::Nothing => {}
                Denote::One(t) => {
                    out.one.insert(t);
                }
                Denote::Sub(t) => {
                    out.sub.insert(t);
                }
                Denote::All => out.all = true,
            }
        }
        out
    }

    /// Whether a denotation of the list covers class `ty`.
    fn covers(
        &self,
        program: &Program<'_>,
        supers: &mut Supers,
        ty: TypeId,
        fuel: &mut Fuel,
    ) -> Result<bool, Out> {
        if self.all || self.one.contains(&ty) {
            return Ok(true);
        }
        if self.sub.is_empty() {
            return Ok(false);
        }
        Ok(match supers.of(program, ty, fuel).ok_or(Out)? {
            Supertypes::Known(sup) => sup.iter().any(|t| self.sub.contains(t)),
            Supertypes::Unknown => true,
        })
    }

    /// Whether a denotation of the list covers `ty` or any subtype of `ty` (so reflective
    /// lookup through a subclass such as `Sub.class.getMethod("getArr")` or
    /// `Lookup.findStatic(Sub.class, "getArr", ...)` can reach an inherited static method on
    /// `ty`).
    fn covers_or_subclass(
        &self,
        program: &Program<'_>,
        supers: &mut Supers,
        ty: TypeId,
        fuel: &mut Fuel,
    ) -> Result<bool, Out> {
        if self.covers(program, supers, ty, fuel)? {
            return Ok(true);
        }
        for &t in self.one.iter().chain(&self.sub) {
            charge(fuel, 1)?;
            match supers.of(program, t, fuel).ok_or(Out)? {
                Supertypes::Known(sup) => {
                    if sup.binary_search(&ty).is_ok() {
                        return Ok(true);
                    }
                }
                Supertypes::Unknown => return Ok(true),
            }
        }
        Ok(false)
    }
}

/// The merge's state.
struct Merge<'a, 'p> {
    program: &'a Program<'p>,
    data: &'a [ClassData],
    opts: &'a DeobfOptions,
    /// The run's rules of `trust-statics`.
    rules: Rules,
    unscanned: Unscanned,
    /// Fields with an untrusted `sput` or `iput` (§4.3), resolved.
    untrusted: HashSet<FieldId>,
    /// The reflective writes, lookups and holder stores.
    refl: Reflective,
    /// The resolution with rule (a) applied, and the one without it (with `trust-statics`
    /// only).
    strict: Option<World>,
    trusting: Option<World>,
    /// The holder candidates that fail the structural checks.
    not_holder: HashSet<FieldId>,
    /// The denotations of unresolved reflective invocations (§10.4).
    reflect: DenoteSet,
    supers: Supers,
    /// Static fields some value read from which reaches a use §4.4 does not allow.
    array_bad: HashSet<FieldId>,
    /// Static primitive array fields read and returned by 0-arg static getters: `field -> getters`.
    getter_array_bad: BTreeMap<FieldId, BTreeSet<MethodId>>,
    /// Static primitive array fields whose getter verification relied on `trust-statics` rule (a)
    /// because an unresolved reflective invocation covers a getter's declaring class.
    getter_array_rests_on_trust: HashSet<FieldId>,
    /// Methods directly referenced by `MethodHandle`s or `invoke-custom` bootstraps.
    direct_targets: HashSet<MethodId>,
    /// Fields method handles name.
    handle_fields: HashSet<FieldId>,
    /// Fields some instruction stores (trusted or not).
    stored: HashSet<FieldId>,
    const_classes: HashSet<TypeId>,
    const_strings: HashSet<StringId>,
    computed_names: bool,
    /// The definitions `invoke-static` and method handles reach, with their callers.
    callers: HashMap<MethodId, BTreeSet<MethodId>>,
    /// Where each scanned method's scan is: class and method index.
    scans: HashMap<MethodId, (usize, usize)>,
    /// Constant non-`<clinit>` writes to static `int` fields: `field -> [(method, value, inst)]`.
    static_int_const_writes: BTreeMap<FieldId, Vec<(MethodId, i32, InstId)>>,
    /// Static `int` fields with a non-constant non-`<clinit>` write (or unconfirmed helper
    /// write).
    static_int_nonconst_writes: HashSet<FieldId>,
}

impl<'a, 'p> Merge<'a, 'p> {
    fn run(
        program: &'a Program<'p>,
        data: &'a [ClassData],
        cx: &'a StageCx<'a>,
        opts: &'a DeobfOptions,
        fuel: &mut Fuel,
        facts: &mut EvalFacts,
    ) -> Result<(), Out> {
        let mut m = Merge {
            program,
            data,
            opts,
            rules: Rules::of(opts),
            unscanned: Unscanned::default(),
            untrusted: HashSet::new(),
            refl: Reflective::default(),
            strict: None,
            trusting: None,
            not_holder: HashSet::new(),
            reflect: DenoteSet::default(),
            supers: Supers::default(),
            array_bad: HashSet::new(),
            getter_array_bad: BTreeMap::new(),
            getter_array_rests_on_trust: HashSet::new(),
            direct_targets: HashSet::new(),
            handle_fields: HashSet::new(),
            stored: HashSet::new(),
            const_classes: HashSet::new(),
            const_strings: HashSet::new(),
            computed_names: false,
            callers: HashMap::new(),
            scans: HashMap::new(),
            static_int_const_writes: BTreeMap::new(),
            static_int_nonconst_writes: HashSet::new(),
        };
        let cfg_enabled = cx.opts.is_enabled(crate::CFG_ID);
        m.globals(facts, cfg_enabled, fuel)?;
        m.worlds(fuel)?;
        m.report_poison(facts, fuel)?;
        if cfg_enabled {
            m.verify_getter_arrays(cx, fuel)?;
        } else {
            let getter_fields = std::mem::take(&mut m.getter_array_bad);
            m.array_bad.extend(getter_fields.into_keys());
        }
        let mut graph = Graph::new(program, data, cfg_enabled, fuel).ok_or(Out)?;
        let run_rules = m.rules;
        // Every primary class gets its class facts; during(D) only where a static is
        // recorded (the only query that reads it, §4.6 rule 2).
        let mut disabled_fields = 0u64;
        let mut disabled_classes = 0u64;
        let mut trust = TrustCounts::default();
        let mut statics: Vec<Decided> = Vec::new();
        let mut read_rests: Vec<(usize, Vec<(dexrs_model::CodeUnit, TrustRule)>)> = Vec::new();
        for (di, d) in data.iter().enumerate() {
            charge(fuel, 1)?;
            if !d.primary {
                continue;
            }
            let Some(cd) = program.get_class_by_id(d.class) else {
                continue;
            };
            if !d.unscanned.is_empty() {
                disabled_classes += 1;
            }
            let cv = m.static_values(d, cd, &mut graph, run_rules, cfg_enabled, fuel)?;
            disabled_fields += cv.disabled;
            for &(f, site) in &cv.refused {
                facts.push_clinit_order(ClinitOrderRefusal {
                    class: cd.ty,
                    field: Some(f),
                    site,
                    detail: "a call before the store may read the field",
                });
            }
            // With trust-statics, the values and reads the strict facts would not record,
            // each under the first rule of the ladder that drops it (§12.3).
            let mut rests = Vec::new();
            let mut rrests = Vec::new();
            if run_rules == Rules::TRUSTING && (!cv.values.is_empty() || !cv.reads.is_empty()) {
                let mut vleft: BTreeSet<FieldId> = cv.values.iter().map(|(f, _)| *f).collect();
                let mut rleft: BTreeSet<dexrs_model::CodeUnit> =
                    cv.reads.iter().map(|(at, _)| *at).collect();
                for (rules, rule) in Rules::LADDER {
                    if vleft.is_empty() && rleft.is_empty() {
                        break;
                    }
                    let v = m.static_values(d, cd, &mut graph, rules, false, fuel)?;
                    let kept: BTreeSet<FieldId> = v.values.iter().map(|(f, _)| *f).collect();
                    let rkept: BTreeSet<dexrs_model::CodeUnit> =
                        v.reads.iter().map(|(at, _)| *at).collect();
                    for f in vleft.iter().filter(|f| !kept.contains(f)) {
                        rests.push((*f, rule));
                        if let Some(c) = trust.values.get_mut(rule.index()) {
                            *c += 1;
                        }
                    }
                    for at in rleft.iter().filter(|at| !rkept.contains(at)) {
                        rrests.push((*at, rule));
                        if let Some(c) = trust.clinit_reads.get_mut(rule.index()) {
                            *c += 1;
                        }
                    }
                    vleft.retain(|f| kept.contains(f));
                    rleft.retain(|at| rkept.contains(at));
                }
            }
            read_rests.push((di, rrests));
            statics.push((di, cv, rests));
        }
        let mut read_rests: HashMap<usize, Vec<(dexrs_model::CodeUnit, TrustRule)>> =
            read_rests.into_iter().collect();
        let mut int_candidates: BTreeMap<FieldId, IntRangeCandidate> = BTreeMap::new();
        let mut during_computed: BTreeSet<TypeId> = BTreeSet::new();
        let mut strict_classes: BTreeMap<TypeId, ClassFacts> = BTreeMap::new();
        for (di, cv, rests) in statics {
            charge(fuel, 1)?;
            let d = data.get(di).ok_or(Out)?;
            let ty = d.ty;
            let mut cf = ClassFacts {
                init_pure: false,
                during: BTreeSet::new(),
                during_everything: true,
                clinit: d.clinit,
            };
            // during(D) is read for a recorded static (§4.6 rule 2), for a frozen singleton
            // (§10.6), and for `StaticIntRange` / `int_helper` candidates when `cfg-deobf`
            // is enabled.
            let singleton = d.sim.as_ref().is_some_and(|x| !x.singletons.is_empty());
            let has_int_range = !cv.int_ranges.is_empty();
            let has_int_helper_own = d.int_helpers.iter().any(|h| h.class == ty);
            if !cv.values.is_empty()
                || singleton
                || (cfg_enabled && (has_int_range || has_int_helper_own))
            {
                during_computed.insert(ty);
                if let Chain::Nodes(roots) = graph.chain(ty, fuel).ok_or(Out)? {
                    let skip = !run_rules.callbacks;
                    let reach = graph.reach(&roots, &[], &[], &[], skip, fuel).ok_or(Out)?;
                    for (method, at, cause, added) in &reach.enlarged {
                        facts.push_enlargement(DuringEnlargement {
                            class: ty,
                            method: *method,
                            at: *at,
                            cause: *cause,
                            added: *added,
                        });
                    }
                    cf.during_everything = reach.everything;
                    if !reach.everything {
                        cf.during = reach.methods.into_iter().collect();
                    }
                    // Rule (c): the reads only the skipped callback edges would refuse.
                    if skip && reach.skipped && !cf.during_everything {
                        let strict = graph.reach(&roots, &[], &[], &[], false, fuel).ok_or(Out)?;
                        let strict_cf = ClassFacts {
                            init_pure: false,
                            during: if strict.everything {
                                BTreeSet::new()
                            } else {
                                strict.methods.iter().copied().collect()
                            },
                            during_everything: strict.everything,
                            clinit: d.clinit,
                        };
                        strict_classes.insert(ty, strict_cf);
                        let extra = (!strict.everything).then(|| {
                            strict
                                .methods
                                .into_iter()
                                .filter(|x| !cf.during.contains(x))
                                .collect::<BTreeSet<MethodId>>()
                        });
                        facts.set_strict_during(ty, extra);
                    }
                }
            }
            facts.set_class(ty, cf);
            for (f, v) in cv.values {
                facts.insert_static(f, ty, v);
            }
            for (f, r) in rests {
                facts.set_static_rests(f, r);
            }
            for (f, cand) in cv.int_ranges {
                int_candidates.insert(f, cand);
            }
            if let Some(clinit) = d.clinit {
                let rr: HashMap<dexrs_model::CodeUnit, TrustRule> = read_rests
                    .remove(&di)
                    .unwrap_or_default()
                    .into_iter()
                    .collect();
                for (at, v) in cv.reads {
                    let rests = rr.get(&at).copied();
                    facts.insert_clinit_read(clinit, at, v, rests);
                }
            }
        }
        // Dead-write static promotion, 0-arg `()I` helper ranges, 1-arg `hashCode()` proxies,
        // and post-promotion `<clinit>` constant-table recovery (ONLY when `cfg-deobf` is
        // enabled).
        if cfg_enabled {
            m.populate_hashcode_proxies(facts, fuel)?;
            let mut strict_probe = m.promote_dead_static_int_writes(
                cx,
                facts,
                &strict_classes,
                &mut int_candidates,
                &mut trust,
                fuel,
            )?;
            for (f, cand) in int_candidates {
                if let Some(sp) = strict_probe.as_mut() {
                    if !cand.rests_on_writes {
                        sp.insert_static_int_range(f, cand.range);
                    }
                }
                facts.insert_static_int_range(f, cand.range);
            }
            m.populate_int_helper_ranges(facts, fuel)?;
            if let Some(sp) = strict_probe.as_mut() {
                m.populate_int_helper_ranges(sp, fuel)?;
            }
            m.recover_clinit_tables(
                cx,
                &mut graph,
                &mut during_computed,
                facts,
                strict_probe.as_ref(),
                &mut trust,
                fuel,
            )?;
        }
        facts.set_disabled(disabled_fields, disabled_classes);
        facts.set_trust_counts(trust);
        // Init-purity, in ClassId order (§4.2), on at most half the fuel left: past it the
        // classes not yet decided are not init-pure, which is sound and keeps the facts
        // already recorded.
        let share = fuel.remaining() / 2;
        let mut purity_fuel = Fuel::new(share);
        let mut purity = Purity::new(program, cx, opts);
        for d in data {
            if d.primary && purity.decide(d.ty, facts, &mut purity_fuel).is_err() {
                break;
            }
        }
        charge(fuel, share - purity_fuel.remaining())?;
        let mut refusals = std::mem::take(&mut purity.refusals);
        refusals.sort();
        refusals.dedup();
        for r in refusals {
            facts.push_clinit_order(r);
        }
        facts.set_framework_init_decisions(purity.framework_decisions());
        // Junk and parity-only statics (§4.8), after init-purity (whose runs never read a
        // kind) and before the singletons (whose constructions may skip a junk store).
        m.junk_kinds(&mut graph, facts, fuel)?;
        // Frozen singletons (§10.6).
        m.singletons(cx, facts, fuel)?;
        // Instance strings (§4.7).
        let mut dropped = 0u64;
        m.instance_strings(&mut graph, facts, fuel, &mut dropped)?;
        let (f0, c0) = (facts.disabled_fields(), facts.disabled_classes());
        facts.set_disabled(f0 + dropped, c0);
        Ok(())
    }

    /// The program-wide sets of the scans.
    fn globals(
        &mut self,
        facts: &mut EvalFacts,
        cfg_enabled: bool,
        fuel: &mut Fuel,
    ) -> Result<(), Out> {
        let p = self.program;
        let mut reflect: Vec<Denote> = Vec::new();
        let mut helper_written: HashSet<FieldId> = HashSet::new();
        for (ci, d) in self.data.iter().enumerate() {
            for (mi, ms) in d.methods.iter().enumerate() {
                self.scans.entry(ms.id).or_insert((ci, mi));
            }
            if !d.unscanned.is_empty() {
                self.unscanned.any = true;
                self.unscanned.classes.insert(d.ty);
            }
            for ms in &d.methods {
                charge(fuel, 1)?;
                let cfg_extra = if cfg_enabled {
                    ms.getter_array_bad.len() + ms.readonly_array_params.len()
                } else {
                    0
                };
                charge(
                    fuel,
                    (ms.untrusted.len()
                        + ms.helper_writes.len()
                        + ms.helper_array_bad.len()
                        + ms.array_bad.len()
                        + cfg_extra
                        + ms.handle_fields.len()
                        + ms.const_classes.len()
                        + ms.const_strings.len()
                        + ms.static_calls.len()
                        + ms.direct.len()
                        + ms.edges.len()
                        + ms.static_int_const_writes.len()
                        + ms.static_int_nonconst_writes.len()) as u64,
                )?;
                for &(f, _) in &ms.untrusted {
                    self.untrusted.insert(f);
                    self.stored.insert(f);
                }
                for &(f, val, inst) in &ms.static_int_const_writes {
                    self.static_int_const_writes
                        .entry(f)
                        .or_default()
                        .push((ms.id, val, inst));
                }
                self.static_int_nonconst_writes
                    .extend(ms.static_int_nonconst_writes.iter().copied());
                self.stored.extend(ms.helper_writes.iter().copied());
                helper_written.extend(ms.helper_writes.iter().copied());
                self.array_bad.extend(ms.array_bad.iter().copied());
                if cfg_enabled {
                    for &(f, g) in &ms.getter_array_bad {
                        self.getter_array_bad.entry(f).or_default().insert(g);
                    }
                } else if !ms.getter_array_bad.is_empty() {
                    self.array_bad
                        .extend(ms.getter_array_bad.iter().map(|&(f, _)| f));
                }
                for &m in &ms.direct {
                    self.direct_targets.insert(m);
                    self.callers.entry(m).or_default().insert(ms.id);
                    if let Some(rm) = resolve_primary_static_method(p, m) {
                        self.direct_targets.insert(rm);
                        self.callers.entry(rm).or_default().insert(ms.id);
                    }
                }
                self.handle_fields.extend(ms.handle_fields.iter().copied());
                self.const_classes.extend(ms.const_classes.iter().copied());
                self.const_strings.extend(ms.const_strings.iter().copied());
                self.computed_names |= ms.computed_names;
                if ms.loader {
                    facts.insert_loader_method(ms.id);
                }
                for &c in &ms.static_calls {
                    self.callers.entry(c).or_default().insert(ms.id);
                }
                for (_, e) in &ms.edges {
                    if let super::Edge::Reflect(d) = e {
                        reflect.push(*d);
                    }
                }
            }
            if let Some(sim) = &d.sim {
                self.stored.extend(sim.values.iter().map(|v| v.field));
            }
        }
        charge(fuel, reflect.len() as u64)?;
        reflect.sort();
        reflect.dedup();
        self.reflect = DenoteSet::new(&reflect);
        // The reflective writes, lookups and holder stores (§4.3, §4.4).
        self.refl = Reflective::gather(self.data, fuel)?;
        // A holder's every store is one of its <clinit> prefix stores, no class-init helper
        // stores it, no method handle names it, and every method of the program is scanned.
        let mut not_holder: HashSet<FieldId> = HashSet::new();
        for f in self.refl.holder_values.keys() {
            if self.unscanned.any || helper_written.contains(f) || self.handle_fields.contains(f) {
                not_holder.insert(*f);
            }
        }
        if !self.refl.holder_values.is_empty() {
            for d in self.data {
                for ms in &d.methods {
                    charge(fuel, ms.untrusted.len() as u64)?;
                    for &(f, at) in &ms.untrusted {
                        let Some(sites) = self.refl.holder_sites.get(&f) else {
                            continue;
                        };
                        if !sites.contains(&(ms.id, at)) {
                            not_holder.insert(f);
                        }
                    }
                }
            }
        }
        self.not_holder = not_holder;
        // The class-init helpers that are not (§10.4): their stores are untrusted and the
        // arrays they write are mutable.
        for d in self.data {
            let Some(sim) = &d.sim else { continue };
            charge(fuel, 1 + sim.helpers.len() as u64)?;
            let reflected = self.reflect.covers(p, &mut self.supers, d.ty, fuel)?;
            let mut ok: BTreeSet<MethodId> = if reflected {
                BTreeSet::new()
            } else {
                sim.helpers
                    .iter()
                    .copied()
                    .filter(|h| !sim.helpers_rerun.contains(h))
                    .collect()
            };
            // A helper stays one while every caller is the <clinit> or another one.
            loop {
                charge(fuel, ok.len() as u64)?;
                let bad: Vec<MethodId> = ok
                    .iter()
                    .copied()
                    .filter(|h| {
                        self.callers.get(h).is_some_and(|cs| {
                            cs.iter().any(|c| Some(*c) != d.clinit && !ok.contains(c))
                        })
                    })
                    .collect();
                if bad.is_empty() {
                    break;
                }
                for b in bad {
                    ok.remove(&b);
                }
            }
            for ms in &d.methods {
                if !ok.contains(&ms.id) {
                    self.untrusted.extend(ms.helper_writes.iter().copied());
                    self.array_bad.extend(ms.helper_array_bad.iter().copied());
                    self.static_int_nonconst_writes
                        .extend(ms.helper_writes.iter().copied());
                }
            }
        }
        Ok(())
    }

    /// Resolves the reflective writes and lookups: with rule (a) applied, and, with
    /// `trust-statics`, without it.
    fn worlds(&mut self, fuel: &mut Fuel) -> Result<(), Out> {
        let p = self.program;
        self.strict = Some(World::build(
            p,
            &self.refl,
            true,
            &self.not_holder,
            &mut self.supers,
            fuel,
        )?);
        if !self.rules.writes {
            self.trusting = Some(World::build(
                p,
                &self.refl,
                false,
                &self.not_holder,
                &mut self.supers,
                fuel,
            )?);
        }
        Ok(())
    }

    /// Records the unresolved writes and the fields each poisoned under the run's rules
    /// (§4.3, §12.3): the fields of its sets, counted once per set (a write through a holder
    /// with several stores may count a field twice).
    fn report_poison(&mut self, facts: &mut EvalFacts, fuel: &mut Fuel) -> Result<(), Out> {
        let p = self.program;
        let strict = self.rules.writes;
        let offsets = self.refl.static_offsets;
        let world = if strict {
            self.strict.take()
        } else {
            self.trusting.take()
        }
        .ok_or(Out)?;
        // Per field, the sets that reach it, kept as the number of fields with each
        // combination of sets: a write whose sets reach a field through several of them
        // poisons it once (§12.3).
        let mut combos: BTreeMap<Vec<usize>, u64> = BTreeMap::new();
        if !world.unresolved.is_empty() {
            for d in self.data.iter().filter(|d| d.primary) {
                charge(fuel, 1)?;
                let Some(cd) = p.get_class_by_id(d.class) else {
                    continue;
                };
                let sets = world
                    .writes
                    .class_sets(p, &mut self.supers, cd.ty, offsets, fuel)?;
                if sets.is_empty() {
                    continue;
                }
                for fd in &cd.fields {
                    let info = FieldInfo::of(p, cd.ty, fd);
                    let mut reached: Vec<usize> = Vec::new();
                    for &k in &sets {
                        charge(fuel, 1)?;
                        if world.writes.reaches(
                            p,
                            &mut self.supers,
                            &info,
                            &[k],
                            strict,
                            offsets,
                            fuel,
                        )? {
                            reached.push(k);
                        }
                    }
                    if !reached.is_empty() {
                        reached.sort_unstable();
                        reached.dedup();
                        *combos.entry(reached).or_insert(0) += 1;
                    }
                }
            }
        }
        let mut writes = Vec::new();
        // The combinations each set is part of, so that a write's count costs the
        // combinations its own sets reach, not every combination of the program.
        let combos: Vec<(Vec<usize>, u64)> = combos.into_iter().collect();
        let mut by_set: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (ci, (reached, _)) in combos.iter().enumerate() {
            charge(fuel, reached.len() as u64)?;
            for &k in reached {
                by_set.entry(k).or_default().push(ci);
            }
        }
        for (method, at, kind, sets) in &world.unresolved {
            charge(fuel, 1)?;
            let mut seen: BTreeSet<usize> = BTreeSet::new();
            let mut fields = 0u64;
            for k in sets {
                let list = by_set.get(k).map_or(&[][..], Vec::as_slice);
                charge(fuel, 1 + list.len() as u64)?;
                for &ci in list {
                    if seen.insert(ci) {
                        fields = fields.saturating_add(combos.get(ci).map_or(0, |c| c.1));
                    }
                }
            }
            writes.push(UnresolvedWrite {
                method: *method,
                at: *at,
                fields,
                kind: *kind,
            });
        }
        writes.sort();
        writes.dedup();
        for w in writes {
            facts.push_unresolved_write(w);
        }
        if strict {
            self.strict = Some(world);
        } else {
            self.trusting = Some(world);
        }
        Ok(())
    }

    /// Whether field `info` has a method-handle or reflective write under `rules` (ignoring
    /// direct `sput`/`iput` untrusted writes).
    fn has_reflective_or_handle_write(
        &mut self,
        info: &FieldInfo<'_>,
        rules: Rules,
        class_sets: &[usize],
        fuel: &mut Fuel,
    ) -> Result<bool, Out> {
        if self.handle_fields.contains(&info.id) {
            return Ok(true);
        }
        let p = self.program;
        let offsets = self.refl.static_offsets;
        let world = if rules.writes {
            self.strict.as_ref()
        } else {
            self.trusting.as_ref()
        }
        .ok_or(Out)?;
        world.writes.reaches(
            p,
            &mut self.supers,
            info,
            class_sets,
            rules.writes,
            offsets,
            fuel,
        )
    }

    /// Whether field `f` (of class `class`) has an untrusted write (§4.3) under `rules`:
    /// an untrusted `sput` or `iput`, a method handle naming it, or a reflective write that
    /// reaches it (an unresolved one reaching a static only under rule (a)). `class_sets` are
    /// the indices of the write sets that include its class.
    fn is_untrusted(
        &mut self,
        info: &FieldInfo<'_>,
        rules: Rules,
        class_sets: &[usize],
        fuel: &mut Fuel,
    ) -> Result<bool, Out> {
        if self.untrusted.contains(&info.id) {
            return Ok(true);
        }
        self.has_reflective_or_handle_write(info, rules, class_sets, fuel)
    }

    /// Whether static field `info` is obtained by a reflective lookup (§4.4) under `rules`:
    /// a lookup resolved to it, or, under rule (b), an unresolved one whose set reaches it.
    /// `class_sets` are the indices of the lookup sets that include its class.
    fn looked_up(
        &mut self,
        info: &FieldInfo<'_>,
        rules: Rules,
        class_sets: &[usize],
        fuel: &mut Fuel,
    ) -> Result<bool, Out> {
        let p = self.program;
        let world = if rules.writes {
            self.strict.as_ref()
        } else {
            self.trusting.as_ref()
        }
        .ok_or(Out)?;
        if world.lookups.exact(info.id) {
            return Ok(true);
        }
        if !rules.lookups {
            return Ok(false);
        }
        world
            .lookups
            .reaches(p, &mut self.supers, info, class_sets, true, false, fuel)
    }

    /// The values of the statics of class `d` the facts record under `rules` (§4.4 to §4.6,
    /// §10.5, §10.7), the in-`<clinit>` reads (§4.6), the number of candidates the unscanned
    /// methods disqualified, and the `String` statics rule 3 refused.
    #[allow(
        clippy::too_many_lines,
        clippy::many_single_char_names,
        clippy::too_many_arguments,
        reason = "the rules of §4.4 to §4.6 for one class, kept together, in the merge's short names"
    )]
    fn static_values(
        &mut self,
        d: &ClassData,
        cd: &ClassDef,
        graph: &mut Graph<'_, '_>,
        rules: Rules,
        collect_int_ranges: bool,
        fuel: &mut Fuel,
    ) -> Result<ClassValues, Out> {
        let p = self.program;
        let s = p.symbols();
        let mut out = ClassValues::default();
        // The write sets that include the class, and the fields' untrusted state and
        // lookups, each decided once.
        let (class_sets, lookup_sets) = {
            let world = if rules.writes {
                self.strict.as_ref()
            } else {
                self.trusting.as_ref()
            }
            .ok_or(Out)?;
            let writes = world.writes.class_sets(
                p,
                &mut self.supers,
                cd.ty,
                self.refl.static_offsets,
                fuel,
            )?;
            let lookups = if rules.lookups {
                world
                    .lookups
                    .class_sets(p, &mut self.supers, cd.ty, false, fuel)?
            } else {
                Vec::new()
            };
            (writes, lookups)
        };
        let mut untrusted: HashMap<FieldId, bool> = HashMap::new();
        let mut looked: HashMap<FieldId, bool> = HashMap::new();
        for fd in cd.fields.iter().filter(|fd| fd.is_static) {
            charge(fuel, 1)?;
            let info = FieldInfo::of(p, cd.ty, fd);
            let u = self.is_untrusted(&info, rules, &class_sets, fuel)?;
            untrusted.insert(fd.id, u);
            let l = self.looked_up(&info, rules, &lookup_sets, fuel)?;
            looked.insert(fd.id, l);
        }
        let is_untrusted = |f: &FieldId| untrusted.get(f).copied().unwrap_or(true);
        let any_untrusted = untrusted.values().any(|u| *u);
        // The simulated values. From the first point where the simulation read a static of
        // the class that has an untrusted write (one it did not see: a superclass's
        // <clinit> storing into it, an inexact store, another writer), what it computed may
        // rest on a stale value: every simulated value that settles there or later is
        // dropped (the fields stay stored, so no dex value stands in).
        let mut sim_values: BTreeMap<FieldId, Option<&WireValue>> = BTreeMap::new();
        let mut stale_from: Option<usize> = None;
        if let Some(sim) = &d.sim {
            charge(fuel, (sim.values.len() + sim.reads.len()) as u64)?;
            stale_from = sim
                .reads
                .iter()
                .filter(|(f, _)| is_untrusted(f))
                .map(|(_, k)| *k)
                .min();
            if let Some(k) = sim.reads_all {
                if any_untrusted {
                    stale_from = Some(stale_from.map_or(k, |s| s.min(k)));
                }
            }
            for v in &sim.values {
                let stale = stale_from.is_some_and(|k| v.settled >= k);
                sim_values.insert(v.field, if stale { None } else { v.value.as_deref() });
            }
        }
        let decls = p.field_decls(cd.ty);
        // Arrays (§4.4, §4.5): the fields that hold one array share its fate.
        let mut bad_arrays: HashSet<u32> = HashSet::new();
        let arrays: HashMap<FieldId, u32> = d
            .sim
            .as_ref()
            .map(|sim| sim.arrays.iter().copied().collect())
            .unwrap_or_default();
        if let Some(sim) = &d.sim {
            for (f, id) in &sim.arrays {
                charge(fuel, 1)?;
                if looked.get(f).copied().unwrap_or(true)
                    || sim.tainted.contains(f)
                    || self.array_bad.contains(f)
                    || (rules.writes && self.getter_array_rests_on_trust.contains(f))
                    || is_untrusted(f)
                {
                    bad_arrays.insert(*id);
                }
            }
        }
        // §4.6 rule 3: the String statics a call of the prefix before their store may read
        // (searched only when one could be recorded).
        let candidates = !self.unscanned.disqualifies()
            && d.sim.as_ref().is_some_and(|sim| {
                sim.trace.cuts.iter().any(|(f, _)| {
                    sim_values.get(f).is_some_and(Option::is_some) && !is_untrusted(f)
                })
            });
        let refused = if candidates {
            self.rule3(d, graph, !rules.callbacks, fuel)?
        } else {
            BTreeMap::new()
        };
        for (k, fd) in cd.fields.iter().enumerate() {
            charge(fuel, 1)?;
            if !fd.is_static {
                continue;
            }
            let Some(fs) = s.get_field(fd.id) else {
                continue;
            };
            let desc = s.type_desc(fs.ty);
            let value = match sim_values.get(&fd.id) {
                Some(Some(v)) => Val::Sim(v),
                None if !self.stored.contains(&fd.id) => {
                    let constant = decls
                        .as_ref()
                        .and_then(|ds| ds.get(k))
                        .and_then(|dd| dd.constant.as_ref());
                    let dex = match constant {
                        Some(c) => super::sim::initial_wire(p, desc, c),
                        None => Some(super::sim::default_of(desc)),
                    };
                    match dex {
                        Some(v) => Val::Dex(v),
                        None => continue,
                    }
                }
                Some(None) | None => continue,
            };
            if is_untrusted(&fd.id) {
                continue;
            }
            let wire: &WireValue = match &value {
                Val::Sim(v) => v,
                Val::Dex(v) => v,
            };
            if let WireValue::Array(a) = wire {
                let ok = arrays
                    .get(&fd.id)
                    .is_some_and(|id| !bad_arrays.contains(id))
                    && table_kind(a)
                    && wire_len(a) <= self.opts.max_table_size as usize;
                if !ok {
                    continue;
                }
            } else if !matches!(
                wire,
                WireValue::Int(_)
                    | WireValue::Long(_)
                    | WireValue::Float(_)
                    | WireValue::Double(_)
                    | WireValue::Boolean(_)
                    | WireValue::Char(_)
                    | WireValue::Byte(_)
                    | WireValue::Short(_)
                    | WireValue::String(_)
                    | WireValue::Class(_)
                    | WireValue::Null(_)
            ) {
                continue;
            }
            if self.unscanned.classes.contains(&cd.ty) || self.unscanned.disqualifies() {
                out.disabled += 1;
                continue;
            }
            if let Some(r) = refused.get(&fd.id) {
                out.refused.push((fd.id, *r));
                continue;
            }
            // The recorded value: the simulation's (a copy per field, charged per element
            // and code unit, as the scan kept one shared), or, never stored, the dex static
            // value (§10.5).
            let value = match value {
                Val::Sim(v) => {
                    charge(fuel, wire_units(v))?;
                    v.clone()
                }
                Val::Dex(v) => v,
            };
            out.values.push((fd.id, value));
        }
        // Sound constant-set ranges for static `int` fields that were not recorded in
        // `out.values` because they have non-`<clinit>` writes, when every write in the
        // program is a known `i32` constant and no reflective/handle write reaches them.
        if collect_int_ranges
            && !self.unscanned.classes.contains(&cd.ty)
            && !self.unscanned.disqualifies()
        {
            let recorded: HashSet<FieldId> = out.values.iter().map(|(f, _)| *f).collect();
            let mut strict_sets: Option<Vec<usize>> = None;
            for (k, fd) in cd.fields.iter().enumerate() {
                if !fd.is_static || recorded.contains(&fd.id) {
                    continue;
                }
                let Some(fs) = s.get_field(fd.id) else {
                    continue;
                };
                if s.type_desc(fs.ty) != "I" {
                    continue;
                }
                if self.static_int_nonconst_writes.contains(&fd.id)
                    || !self.static_int_const_writes.contains_key(&fd.id)
                {
                    continue;
                }
                let info = FieldInfo::of(p, cd.ty, fd);
                if self.has_reflective_or_handle_write(&info, rules, &class_sets, fuel)? {
                    continue;
                }
                let v0 = match sim_values.get(&fd.id) {
                    Some(Some(WireValue::Int(v))) => *v,
                    Some(_) => continue,
                    None => {
                        let constant = decls
                            .as_ref()
                            .and_then(|ds| ds.get(k))
                            .and_then(|dd| dd.constant.as_ref());
                        match constant {
                            Some(c) => match super::sim::initial_wire(p, "I", c) {
                                Some(WireValue::Int(v)) => v,
                                _ => continue,
                            },
                            None => 0,
                        }
                    }
                };
                let (vals, writers) = {
                    let Some(writes) = self.static_int_const_writes.get(&fd.id) else {
                        continue;
                    };
                    if writes.is_empty() {
                        continue;
                    }
                    charge(fuel, 1 + writes.len() as u64)?;
                    let mut vals: BTreeSet<i32> = BTreeSet::new();
                    vals.insert(v0);
                    let mut writers: BTreeSet<MethodId> = BTreeSet::new();
                    for &(wm, val, _) in writes {
                        vals.insert(val);
                        writers.insert(wm);
                        if vals.len() > MAX_STATIC_INT_RANGE_VALUES {
                            break;
                        }
                    }
                    (vals, writers)
                };
                if vals.len() > MAX_STATIC_INT_RANGE_VALUES {
                    continue;
                }
                let Some(range) = StaticIntRange::from_values(cd.ty, vals) else {
                    continue;
                };
                let rests_on_writes = if rules.writes {
                    false
                } else {
                    let ssets = if let Some(sets) = &strict_sets {
                        sets.clone()
                    } else {
                        let sw = self.strict.as_ref().ok_or(Out)?;
                        let sets = sw.writes.class_sets(
                            p,
                            &mut self.supers,
                            cd.ty,
                            self.refl.static_offsets,
                            fuel,
                        )?;
                        strict_sets = Some(sets.clone());
                        sets
                    };
                    self.has_reflective_or_handle_write(&info, Rules::STRICT, &ssets, fuel)?
                };
                out.int_ranges.push((
                    fd.id,
                    IntRangeCandidate {
                        class: cd.ty,
                        v0,
                        range,
                        writers,
                        rests_on_writes,
                    },
                ));
            }
        }
        // §4.6's in-<clinit> reads: before the first point the stale-region rule drops
        // values from, of statics with no untrusted write whose arrays pass §4.4.
        if let Some(sim) = &d.sim {
            if !self.unscanned.disqualifies() && !sim.clinit_reads.is_empty() {
                let clean = |f: &FieldId| {
                    let getter_bad = rules.writes && self.getter_array_rests_on_trust.contains(f);
                    !is_untrusted(f)
                        && !sim.tainted.contains(f)
                        && !self.array_bad.contains(f)
                        && !getter_bad
                        && !looked.get(f).copied().unwrap_or(true)
                        && arrays.get(f).is_none_or(|id| !bad_arrays.contains(id))
                };
                for c in &sim.clinit_reads {
                    charge(fuel, 1 + c.deps.len() as u64)?;
                    if stale_from.is_some_and(|k| c.pos >= k) || !c.deps.iter().all(clean) {
                        continue;
                    }
                    charge(fuel, wire_units(&c.value))?;
                    out.reads.push((c.at, (*c.value).clone()));
                }
            }
        }
        Ok(out)
    }

    /// §4.6 rule 3 for class `d`: the `String` statics with a simulated value that a call or
    /// class initialisation of the prefix before their store may read, with the site to
    /// report. One search of the init graph serves every static of the class: the prefixes
    /// before the stores are nested, so the search is extended cut by cut, and each method
    /// it reaches adds the class's statics it reads.
    fn rule3(
        &self,
        d: &ClassData,
        graph: &mut Graph<'_, '_>,
        skip_callbacks: bool,
        fuel: &mut Fuel,
    ) -> Result<BTreeMap<FieldId, Option<(MethodId, dexrs_model::CodeUnit)>>, Out> {
        let mut refused = BTreeMap::new();
        let Some(sim) = &d.sim else {
            return Ok(refused);
        };
        let trace = &sim.trace;
        if trace.cuts.is_empty() {
            return Ok(refused);
        }
        let own: HashSet<FieldId> = trace.cuts.iter().map(|(f, _)| *f).collect();
        let mut read: HashSet<FieldId> = HashSet::new();
        let mut search = graph.start_with(skip_callbacks);
        let mut done = super::Cut::default();
        let mut reached = 0usize;
        for &(f, cut) in &trace.cuts {
            charge(fuel, 1)?;
            let calls = trace.calls.get(done.calls..cut.calls).unwrap_or(&[]);
            let inits = trace.inits.get(done.inits..cut.inits).unwrap_or(&[]);
            let edges = trace.edges.get(done.edges..cut.edges).unwrap_or(&[]);
            graph
                .extend(&mut search, calls, inits, edges, fuel)
                .ok_or(Out)?;
            done = cut;
            if !search.everything() {
                for m in graph.methods(&search, reached) {
                    if let Some(ms) = self
                        .scans
                        .get(&m)
                        .and_then(|&(c, k)| self.data.get(c)?.methods.get(k))
                    {
                        charge(fuel, ms.reads.len() as u64)?;
                        read.extend(ms.reads.iter().filter(|x| own.contains(x)));
                    }
                }
                reached = search.len();
            }
            if search.everything() || read.contains(&f) {
                let site = trace
                    .first
                    .filter(|(at, _)| *at <= cut.at)
                    .and_then(|(_, unit)| d.clinit.map(|c| (c, unit)));
                refused.insert(f, site);
            }
        }
        Ok(refused)
    }

    /// The instance `String` fields (§4.7).
    fn instance_strings(
        &mut self,
        graph: &mut Graph<'_, '_>,
        facts: &mut EvalFacts,
        fuel: &mut Fuel,
        dropped: &mut u64,
    ) -> Result<(), Out> {
        let p = self.program;
        let s = p.symbols();
        if self.computed_names {
            return Ok(());
        }
        let rules = self.rules;
        let ctors: HashMap<MethodId, &CtorScan> = self
            .data
            .iter()
            .flat_map(|d| d.ctors.iter().map(|c| (c.id, c)))
            .collect();
        let mut benign: HashMap<MethodId, bool> = HashMap::new();
        let serializable = s.lookup_type("Ljava/io/Serializable;");
        for d in self.data {
            charge(fuel, 1)?;
            if !d.primary || d.ctors.is_empty() {
                continue;
            }
            let Some(cd) = p.get_class_by_id(d.class) else {
                continue;
            };
            let Some(first) = d.ctors.first() else {
                continue;
            };
            if first.establishes.is_empty() || cd.is_interface() {
                continue;
            }
            // The class conditions.
            if serializable.is_some_and(|ser| p.is_subtype(cd.ty, ser) != Subtype::No) {
                continue;
            }
            let family = self.instance_family(cd.ty, fuel)?;
            let Some(family) = family else { continue };
            // The class and its program subclasses: an instance of any of them carries the
            // field, and one made without a constructor (from a `const-class`, or a name in
            // a `const-string`) carries it unset.
            let mut named = false;
            for &t in &family {
                charge(fuel, 1)?;
                if t != cd.ty && (p.class(t).is_none() || p.is_subtype(t, cd.ty) == Subtype::No) {
                    continue;
                }
                if self.const_classes.contains(&t) {
                    named = true;
                    break;
                }
                let desc = s.type_desc(t);
                let dotted = desc
                    .strip_prefix('L')
                    .and_then(|x| x.strip_suffix(';'))
                    .unwrap_or("")
                    .replace('/', ".");
                if s.lookup_string(&dotted)
                    .is_some_and(|id| self.const_strings.contains(&id))
                {
                    named = true;
                    break;
                }
            }
            if named {
                continue;
            }
            let class_sets = {
                let world = if rules.writes {
                    self.strict.as_ref()
                } else {
                    self.trusting.as_ref()
                }
                .ok_or(Out)?;
                world.writes.class_sets(
                    p,
                    &mut self.supers,
                    cd.ty,
                    self.refl.static_offsets,
                    fuel,
                )?
            };
            for (f, _) in &first.establishes {
                charge(fuel, 1)?;
                let Some(fd) = cd.fields.iter().find(|x| x.id == *f) else {
                    continue;
                };
                let info = FieldInfo::of(p, cd.ty, fd);
                let mut text: Option<Box<[u16]>> = None;
                let mut ok = true;
                for c in &d.ctors {
                    match establish(&ctors, &mut benign, graph, c, *f, fuel)? {
                        Some(t) if text.as_ref().is_none_or(|x| *x == t) => text = Some(t),
                        _ => {
                            ok = false;
                            break;
                        }
                    }
                }
                let Some(text) = text.filter(|_| ok) else {
                    continue;
                };
                if self.is_untrusted(&info, rules, &class_sets, fuel)? {
                    continue;
                }
                if self.unscanned.classes.contains(&cd.ty) || self.unscanned.disqualifies() {
                    *dropped += 1;
                    continue;
                }
                facts.insert_instance_string(*f, text);
            }
        }
        Ok(())
    }

    /// The classes an instance of `ty` can have (it, its superclasses and its program
    /// subclasses), `None` when one declares a `finalize()` other than `Object`'s (§4.7),
    /// or the walk passes its bound, which answers conservatively.
    fn instance_family(&self, ty: TypeId, fuel: &mut Fuel) -> Result<Option<Vec<TypeId>>, Out> {
        let p = self.program;
        let mut out = vec![ty];
        let mut stack = vec![ty];
        let mut seen = HashSet::new();
        while let Some(t) = stack.pop() {
            charge(fuel, 1)?;
            if !seen.insert(t) {
                continue;
            }
            if seen.len() > 1 << 16 {
                return Ok(None);
            }
            for &c in p.subclasses(t) {
                if let Some(cd) = p.get_class_by_id(c) {
                    out.push(cd.ty);
                    stack.push(cd.ty);
                }
            }
        }
        let mut chain = p.superclass_chain(ty);
        for sup in chain.by_ref().take(HIERARCHY_LIMIT) {
            charge(fuel, 1)?;
            out.push(sup);
        }
        if chain.next().is_some() {
            return Ok(None);
        }
        for &t in &out {
            charge(fuel, 1)?;
            if let Some(cd) = p.class(t) {
                let finalizer = cd.methods.iter().any(|m| {
                    !m.access.is_static()
                        && super::sim::method_name(p, m.id) == "finalize"
                        && p.symbols().get_method(m.id).is_some_and(|ms| {
                            p.symbols()
                                .get_proto(ms.proto)
                                .is_some_and(|pr| pr.params.is_empty())
                                && p.symbols()
                                    .get_proto(ms.proto)
                                    .is_some_and(|pr| p.symbols().type_desc(pr.ret) == "V")
                        })
                });
                if finalizer {
                    return Ok(None);
                }
            } else if p.symbols().type_desc(t) != "Ljava/lang/Object;" {
                // A framework superclass may declare one; the benign chain excludes it anyway.
                return Ok(None);
            }
        }
        out.sort_unstable();
        out.dedup();
        Ok(Some(out))
    }

    /// Builds a lightweight probe [`EvalFacts`] containing `ClassFacts`, scalar static
    /// constants (no arrays or strings copied), candidate [`StaticIntRange`]s, and pure
    /// 1-arg `hashCode()` proxies.
    ///
    /// When `strict_only` is `true`, only strictly-proven static values (`static_trust == None`),
    /// strict `during(D)` sets (`strict_classes`), and `!cand.rests_on_writes` candidates are
    /// included.
    fn build_probe_facts(
        &self,
        facts: &EvalFacts,
        strict_classes: &BTreeMap<TypeId, ClassFacts>,
        candidates: &BTreeMap<FieldId, IntRangeCandidate>,
        strict_only: bool,
        fuel: &mut Fuel,
    ) -> Option<EvalFacts> {
        let mut probe = EvalFacts::new();
        for (ty, cf) in facts.classes() {
            fuel.consume(1).ok()?;
            let eff = if strict_only {
                strict_classes.get(&ty).unwrap_or(cf)
            } else {
                cf
            };
            probe.set_class(ty, eff.clone());
        }
        for (fid, sf) in facts.statics() {
            fuel.consume(1).ok()?;
            if strict_only && facts.static_trust(fid).is_some() {
                continue;
            }
            match sf.value {
                WireValue::Int(_)
                | WireValue::Boolean(_)
                | WireValue::Byte(_)
                | WireValue::Char(_)
                | WireValue::Short(_)
                | WireValue::Long(_) => {
                    probe.insert_static(fid, sf.class, sf.value.clone());
                }
                _ => {}
            }
        }
        for (&fid, cand) in candidates {
            fuel.consume(1).ok()?;
            if strict_only && cand.rests_on_writes {
                continue;
            }
            probe.insert_static_int_range(fid, cand.range);
        }
        for d in self.data {
            if !d.primary || d.hashcode_proxies.is_empty() {
                continue;
            }
            fuel.consume(d.hashcode_proxies.len() as u64).ok()?;
            for &mid in &d.hashcode_proxies {
                probe.insert_hashcode_proxy(mid);
            }
        }
        Some(probe)
    }

    /// Runs up to [`MAX_PROMO_ROUNDS`] fuel-bounded rounds of opaque-predicate folding against
    /// `probe_facts` over `base_lifted`, refreshing 0-arg `()I` helper ranges before each
    /// round, and returns every promoted field `(FieldId -> (class, v0))`.
    fn run_promotion_probe(
        &self,
        probe_facts: &mut EvalFacts,
        mut candidates: BTreeMap<FieldId, IntRangeCandidate>,
        base_lifted: &BTreeMap<MethodId, MethodIr>,
        promo_fuel: &mut Fuel,
    ) -> BTreeMap<FieldId, (TypeId, i32)> {
        let mut promoted_all: BTreeMap<FieldId, (TypeId, i32)> = BTreeMap::new();
        let mut overrides: BTreeMap<MethodId, MethodIr> = BTreeMap::new();
        let symbols = Some(self.program.symbols());
        let throwable = Some(self.program.throwable_type());

        for _round in 0..MAX_PROMO_ROUNDS {
            if candidates.is_empty() || promo_fuel.is_exhausted() {
                break;
            }
            if self
                .populate_int_helper_ranges(probe_facts, promo_fuel)
                .is_err()
            {
                break;
            }

            let mut needed_writers: BTreeSet<MethodId> = BTreeSet::new();
            let mut unpromotable: BTreeSet<FieldId> = BTreeSet::new();
            for (&fid, cand) in &candidates {
                if cand.writers.iter().all(|w| base_lifted.contains_key(w)) {
                    needed_writers.extend(cand.writers.iter().copied());
                } else {
                    unpromotable.insert(fid);
                }
            }
            if needed_writers.is_empty() {
                break;
            }

            let mut surviving: BTreeSet<FieldId> = unpromotable;
            let mut failed_writers: BTreeSet<MethodId> = BTreeSet::new();

            for wm in needed_writers {
                if promo_fuel.is_exhausted() {
                    failed_writers.insert(wm);
                    continue;
                }
                let Some(ir) = overrides.get(&wm).or_else(|| base_lifted.get(&wm)) else {
                    failed_writers.insert(wm);
                    continue;
                };
                let method_cap = promo_fuel.remaining().min(PROMO_METHOD_FUEL);
                let mut method_fuel = Fuel::new(method_cap);
                let op = crate::cfg::opaque::fold_opaque(
                    ir,
                    symbols,
                    throwable,
                    Some(probe_facts),
                    Some(self.program),
                    wm,
                    &mut method_fuel,
                );
                let _ = promo_fuel.consume(method_cap - method_fuel.remaining());

                if op.fuel_exhausted {
                    failed_writers.insert(wm);
                    continue;
                }
                if let Some(cleaned) = op.ir {
                    overrides.insert(wm, cleaned);
                }
                let Some(cur_ir) = overrides.get(&wm).or_else(|| base_lifted.get(&wm)) else {
                    failed_writers.insert(wm);
                    continue;
                };
                if !surviving_static_puts(self.program, cur_ir, &mut surviving, promo_fuel) {
                    failed_writers.insert(wm);
                }
            }

            // Fail closed for any candidate whose writer failed or ran out of fuel.
            for (&fid, cand) in &candidates {
                if cand.writers.iter().any(|w| failed_writers.contains(w)) {
                    surviving.insert(fid);
                }
            }

            let promoted: Vec<FieldId> = candidates
                .keys()
                .copied()
                .filter(|fid| !surviving.contains(fid))
                .collect();
            if promoted.is_empty() {
                break;
            }
            for fid in promoted {
                if let Some(cand) = candidates.remove(&fid) {
                    promoted_all.insert(fid, (cand.class, cand.v0));
                    probe_facts.insert_static(fid, cand.class, WireValue::Int(cand.v0));
                    if let Some(exact_range) = StaticIntRange::from_values(cand.class, [cand.v0]) {
                        probe_facts.insert_static_int_range(fid, exact_range);
                    }
                }
            }
        }
        promoted_all
    }

    /// Runs up to [`MAX_PROMO_ROUNDS`] fuel-bounded rounds of opaque-predicate folding on the
    /// constant-only non-`<clinit>` writers of `candidates`, promoting any static `int` field
    /// whose every non-`<clinit>` write disappears into an exact static fact
    /// `WireValue::Int(v0)`.
    ///
    /// When `trust-statics` is enabled (`self.rules == Rules::TRUSTING`), runs a strict probe
    /// first (using only strict facts and strict `during(D)`) and then a trusting probe so any
    /// field promoted only due to trusting facts is accurately attributed to
    /// [`TrustRule::Writes`] in `facts` and `trust`.
    ///
    /// Returns the strictly-proven probe [`EvalFacts`] when `self.rules == Rules::TRUSTING`
    /// and trusting facts differ from strict facts (reused for post-promotion table-recovery
    /// provenance), else `None`.
    fn promote_dead_static_int_writes(
        &self,
        cx: &StageCx<'_>,
        facts: &mut EvalFacts,
        strict_classes: &BTreeMap<TypeId, ClassFacts>,
        candidates: &mut BTreeMap<FieldId, IntRangeCandidate>,
        trust: &mut TrustCounts,
        fuel: &mut Fuel,
    ) -> Result<Option<EvalFacts>, Out> {
        let is_trusting = self.rules == Rules::TRUSTING;
        let has_trusting_delta = is_trusting
            && (!strict_classes.is_empty()
                || facts
                    .statics()
                    .any(|(fid, _)| facts.static_trust(fid).is_some())
                || candidates.values().any(|c| c.rests_on_writes));

        let promo_budget = (fuel.remaining() / 4).min(MAX_PROMO_TOTAL_FUEL);
        let mut promo_fuel = Fuel::new(promo_budget);

        if candidates.is_empty() {
            let sp = if has_trusting_delta {
                self.build_probe_facts(facts, strict_classes, candidates, true, &mut promo_fuel)
            } else {
                None
            };
            charge(fuel, promo_budget - promo_fuel.remaining())?;
            return Ok(sp);
        }

        let Some(mut strict_probe) =
            self.build_probe_facts(facts, strict_classes, candidates, true, &mut promo_fuel)
        else {
            charge(fuel, promo_budget - promo_fuel.remaining())?;
            return Ok(None);
        };

        // Lift up to `MAX_PROMO_METHODS` distinct writing methods once in deterministic
        // `MethodId` order. Any writer outside the cap fails closed (its writes stay live).
        let mut all_writers: BTreeSet<MethodId> = BTreeSet::new();
        for cand in candidates.values() {
            all_writers.extend(cand.writers.iter().copied());
        }
        let mut base_lifted: BTreeMap<MethodId, MethodIr> = BTreeMap::new();
        for wm in all_writers.into_iter().take(MAX_PROMO_METHODS) {
            if promo_fuel.is_exhausted() {
                break;
            }
            let lift_cap = promo_fuel.remaining().min(PROMO_METHOD_FUEL);
            let mut lift_fuel = Fuel::new(lift_cap);
            let ir = (cx.lift)(wm, &mut lift_fuel);
            let _ = promo_fuel.consume(lift_cap - lift_fuel.remaining());
            if let Some(ir) = ir {
                if ir.method == wm {
                    base_lifted.insert(wm, ir);
                }
            }
        }

        // 1. Strict probe: uses ONLY strict facts, strict `during(D)`, and `!rests_on_writes`.
        let strict_cands: BTreeMap<FieldId, IntRangeCandidate> = candidates
            .iter()
            .filter(|(_, c)| !c.rests_on_writes)
            .map(|(&fid, c)| (fid, c.clone()))
            .collect();
        let strictly_promoted = self.run_promotion_probe(
            &mut strict_probe,
            strict_cands,
            &base_lifted,
            &mut promo_fuel,
        );

        // 2. Trusting probe (only when `trust-statics` is on and trusting facts differ).
        if has_trusting_delta {
            let trusting_promoted = if let Some(mut trusting_probe) =
                self.build_probe_facts(facts, strict_classes, candidates, false, &mut promo_fuel)
            {
                self.run_promotion_probe(
                    &mut trusting_probe,
                    candidates.clone(),
                    &base_lifted,
                    &mut promo_fuel,
                )
            } else {
                BTreeMap::new()
            };
            let mut final_promoted = strictly_promoted.clone();
            for (fid, val) in trusting_promoted {
                final_promoted.entry(fid).or_insert(val);
            }
            for (fid, (class, v0)) in final_promoted {
                candidates.remove(&fid);
                facts.insert_static(fid, class, WireValue::Int(v0));
                if !strictly_promoted.contains_key(&fid) {
                    facts.set_static_rests(fid, TrustRule::Writes);
                    if let Some(c) = trust.values.get_mut(TrustRule::Writes.index()) {
                        *c += 1;
                    }
                }
            }
            charge(fuel, promo_budget - promo_fuel.remaining())?;
            return Ok(Some(strict_probe));
        }

        // No trusting delta (either `trust-statics` is off or every fact is already strict).
        for (fid, (class, v0)) in strictly_promoted {
            candidates.remove(&fid);
            facts.insert_static(fid, class, WireValue::Int(v0));
        }
        charge(fuel, promo_budget - promo_fuel.remaining())?;
        Ok(None)
    }

    /// Inserts every pure single-block 1-arg static `hashCode()` proxy declared on primary
    /// classes into `facts`.
    fn populate_hashcode_proxies(&self, facts: &mut EvalFacts, fuel: &mut Fuel) -> Result<(), Out> {
        for d in self.data {
            if !d.primary || d.hashcode_proxies.is_empty() {
                continue;
            }
            charge(fuel, d.hashcode_proxies.len() as u64)?;
            for &mid in &d.hashcode_proxies {
                facts.insert_hashcode_proxy(mid);
            }
        }
        Ok(())
    }

    /// Evaluates every pure 0-arg static `()I` helper summary over `facts`'s recorded static
    /// values and static `int` ranges using [`KnownBits32`], inserting sound helper ranges
    /// into `facts`.
    fn populate_int_helper_ranges(
        &self,
        facts: &mut EvalFacts,
        fuel: &mut Fuel,
    ) -> Result<(), Out> {
        for d in self.data {
            if !d.primary || d.int_helpers.is_empty() {
                continue;
            }
            for helper in &d.int_helpers {
                charge(fuel, 1 + helper.insts.len() as u64)?;
                if let Some(range) = eval_int_helper(helper, facts) {
                    facts.insert_int_helper_range(helper.method, range);
                }
            }
        }
        Ok(())
    }

    /// Post-promotion `<clinit>` constant primitive-array table recovery (ONLY when `cfg-deobf`
    /// is enabled).
    ///
    /// Recovers constant `[B`, `[C`, `[S`, `[I`, `[J` static fields whose `<clinit>` was
    /// switch-flattened or called an unmodelled framework method before `sput-object`,
    /// whenever the cleaned `<clinit>` has a single reachable `NewArray` + `FillArrayData` +
    /// `StaticPut` sequence whose block dominates every reachable `Return` and the array is
    /// never mutated or leaked anywhere in the program.
    #[allow(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "sound post-promotion <clinit> table recovery with trust attribution"
    )]
    fn recover_clinit_tables(
        &mut self,
        cx: &StageCx<'_>,
        graph: &mut Graph<'_, '_>,
        during_computed: &mut BTreeSet<TypeId>,
        facts: &mut EvalFacts,
        strict_facts: Option<&EvalFacts>,
        trust: &mut TrustCounts,
        fuel: &mut Fuel,
    ) -> Result<(), Out> {
        if self.unscanned.disqualifies() {
            return Ok(());
        }
        let p = self.program;
        let s = p.symbols();
        let run_rules = self.rules;
        let max_table = usize::try_from(self.opts.max_table_size).unwrap_or(usize::MAX);
        if max_table == 0 {
            return Ok(());
        }

        // Gather fields written outside their declaring class's `<clinit>` or by any helper.
        let mut non_clinit_written: HashSet<FieldId> = HashSet::new();
        let mut clinit_untrusted: HashMap<MethodId, BTreeSet<FieldId>> = HashMap::new();
        for d in self.data {
            for ms in &d.methods {
                charge(
                    fuel,
                    1 + (ms.untrusted.len() + ms.helper_writes.len()) as u64,
                )?;
                for &(f, _) in &ms.untrusted {
                    if ms.is_clinit && Some(ms.id) == d.clinit {
                        clinit_untrusted.entry(ms.id).or_default().insert(f);
                    } else {
                        non_clinit_written.insert(f);
                    }
                }
                non_clinit_written.extend(ms.helper_writes.iter().copied());
            }
        }
        if clinit_untrusted.is_empty() {
            return Ok(());
        }

        // Collect candidate `(data_idx, clinit_id, field -> desc)` in deterministic `ClassId` order.
        let mut candidates: Vec<(usize, MethodId, BTreeMap<FieldId, &'static str>)> = Vec::new();
        for (di, d) in self.data.iter().enumerate() {
            charge(fuel, 1)?;
            if !d.primary || !d.unscanned.is_empty() || self.unscanned.classes.contains(&d.ty) {
                continue;
            }
            let Some(clinit) = d.clinit else {
                continue;
            };
            let Some(written_in_clinit) = clinit_untrusted.get(&clinit) else {
                continue;
            };
            let Some(cd) = p.get_class_by_id(d.class) else {
                continue;
            };
            let mut field_descs: BTreeMap<FieldId, &'static str> = BTreeMap::new();
            let mut class_sets_cache: Option<(Vec<usize>, Vec<usize>)> = None;
            for fd in cd.fields.iter().filter(|fd| fd.is_static) {
                if !written_in_clinit.contains(&fd.id)
                    || facts.static_fact(fd.id).is_some()
                    || self.array_bad.contains(&fd.id)
                    || non_clinit_written.contains(&fd.id)
                {
                    continue;
                }
                let Some(fs) = s.get_field(fd.id) else {
                    continue;
                };
                let prim_arr = match s.type_desc(fs.ty) {
                    "[B" => "[B",
                    "[C" => "[C",
                    "[S" => "[S",
                    "[I" => "[I",
                    "[J" => "[J",
                    _ => continue,
                };
                let (class_sets, lookup_sets) = if let Some(cached) = &class_sets_cache {
                    cached.clone()
                } else {
                    let world = if run_rules.writes {
                        self.strict.as_ref()
                    } else {
                        self.trusting.as_ref()
                    }
                    .ok_or(Out)?;
                    let writes = world.writes.class_sets(
                        p,
                        &mut self.supers,
                        cd.ty,
                        self.refl.static_offsets,
                        fuel,
                    )?;
                    let lookups = if run_rules.lookups {
                        world
                            .lookups
                            .class_sets(p, &mut self.supers, cd.ty, false, fuel)?
                    } else {
                        Vec::new()
                    };
                    class_sets_cache = Some((writes.clone(), lookups.clone()));
                    (writes, lookups)
                };
                let info = FieldInfo::of(p, cd.ty, fd);
                if self.has_reflective_or_handle_write(&info, run_rules, &class_sets, fuel)?
                    || self.looked_up(&info, run_rules, &lookup_sets, fuel)?
                {
                    continue;
                }
                field_descs.insert(fd.id, prim_arr);
            }
            if !field_descs.is_empty() {
                candidates.push((di, clinit, field_descs));
                if candidates.len() >= MAX_TABLE_RECOVERY_CLASSES {
                    break;
                }
            }
        }
        if candidates.is_empty() {
            return Ok(());
        }

        let budget = (fuel.remaining() / 4).min(MAX_TABLE_RECOVERY_TOTAL_FUEL);
        let mut rec_fuel = Fuel::new(budget);
        let mut cfg_opts = CfgDeobfOptions::from_plugin(cx.opts);
        cfg_opts.max_fuel = cfg_opts.max_fuel.min(TABLE_RECOVERY_METHOD_FUEL);
        let mut hashcode_proxies: HashSet<MethodId> = HashSet::new();
        for d in self.data {
            if d.primary && d.unscanned.is_empty() {
                hashcode_proxies.extend(d.hashcode_proxies.iter().copied());
            }
        }

        for (di, clinit, field_descs) in candidates {
            if rec_fuel.is_exhausted() {
                break;
            }
            let Some(d) = self.data.get(di) else {
                continue;
            };
            let Some(cd) = p.get_class_by_id(d.class) else {
                continue;
            };
            let lift_cap = rec_fuel.remaining().min(TABLE_RECOVERY_METHOD_FUEL);
            let mut lift_fuel = Fuel::new(lift_cap);
            let lifted = (cx.lift)(clinit, &mut lift_fuel);
            let _ = rec_fuel.consume(lift_cap - lift_fuel.remaining());
            let Some(ir) = lifted.filter(|x| x.method == clinit) else {
                continue;
            };

            let clean_cap = rec_fuel.remaining().min(TABLE_RECOVERY_METHOD_FUEL);
            let mut clean_fuel = Fuel::new(clean_cap);
            let out = crate::cfg::clean_method(p, Some(facts), &ir, &cfg_opts, &mut clean_fuel);
            let _ = rec_fuel.consume(clean_cap - clean_fuel.remaining());
            if out.fuel_exhausted {
                continue;
            }
            let cleaned = out.ir.as_ref().unwrap_or(&ir);
            let recovered =
                extract_clinit_tables(p, cleaned, facts, &field_descs, max_table, &mut rec_fuel);
            if recovered.is_empty() {
                continue;
            }

            // Determine strict-vs-trusting provenance when `trust-statics` is on.
            let mut strict_recovered: Option<BTreeSet<FieldId>> = None;
            let mut strict_sets: Option<(Vec<usize>, Vec<usize>)> = None;
            if run_rules == Rules::TRUSTING {
                if let Some(sf) = strict_facts {
                    let scap = rec_fuel.remaining().min(TABLE_RECOVERY_METHOD_FUEL);
                    let mut sfuel = Fuel::new(scap);
                    let sout = crate::cfg::clean_method(p, Some(sf), &ir, &cfg_opts, &mut sfuel);
                    let _ = rec_fuel.consume(scap - sfuel.remaining());
                    if sout.fuel_exhausted {
                        strict_recovered = Some(BTreeSet::new());
                    } else {
                        let scleaned = sout.ir.as_ref().unwrap_or(&ir);
                        let srec = extract_clinit_tables(
                            p,
                            scleaned,
                            sf,
                            &field_descs,
                            max_table,
                            &mut rec_fuel,
                        );
                        strict_recovered = Some(srec.into_keys().collect());
                    }
                }
            }

            // Ensure `during(cd.ty)` is computed so `facts.static_value(f, site)` can serve
            // the newly recorded static tables outside `during(cd.ty)`.
            if !during_computed.contains(&cd.ty) {
                during_computed.insert(cd.ty);
                let mut cf = ClassFacts {
                    init_pure: false,
                    during: BTreeSet::new(),
                    during_everything: true,
                    clinit: d.clinit,
                };
                if let Chain::Nodes(roots) = graph.chain(cd.ty, fuel).ok_or(Out)? {
                    let skip = !run_rules.callbacks;
                    let reach = graph.reach(&roots, &[], &[], &[], skip, fuel).ok_or(Out)?;
                    for (method, at, cause, added) in &reach.enlarged {
                        facts.push_enlargement(DuringEnlargement {
                            class: cd.ty,
                            method: *method,
                            at: *at,
                            cause: *cause,
                            added: *added,
                        });
                    }
                    cf.during_everything = reach.everything;
                    if !reach.everything {
                        cf.during = reach.methods.into_iter().collect();
                    }
                    if skip && reach.skipped && !cf.during_everything {
                        let strict = graph.reach(&roots, &[], &[], &[], false, fuel).ok_or(Out)?;
                        let extra = (!strict.everything).then(|| {
                            strict
                                .methods
                                .into_iter()
                                .filter(|x| !cf.during.contains(x))
                                .collect::<BTreeSet<MethodId>>()
                        });
                        facts.set_strict_during(cd.ty, extra);
                    }
                }
                facts.set_class(cd.ty, cf);
            }

            for (fid, rec) in recovered {
                let arr = rec.array;
                let pre_store_insts = rec.pre_store_insts;
                let mut rests: Option<TrustRule> = None;
                if run_rules == Rules::TRUSTING {
                    let (sw, sl) = if let Some(cached) = &strict_sets {
                        cached.clone()
                    } else {
                        let sworld = self.strict.as_ref().ok_or(Out)?;
                        let writes = sworld.writes.class_sets(
                            p,
                            &mut self.supers,
                            cd.ty,
                            self.refl.static_offsets,
                            fuel,
                        )?;
                        let lookups =
                            sworld
                                .lookups
                                .class_sets(p, &mut self.supers, cd.ty, false, fuel)?;
                        strict_sets = Some((writes.clone(), lookups.clone()));
                        (writes, lookups)
                    };
                    if let Some(fd) = cd.fields.iter().find(|x| x.id == fid) {
                        let info = FieldInfo::of(p, cd.ty, fd);
                        if self.has_reflective_or_handle_write(&info, Rules::STRICT, &sw, fuel)?
                            || self.getter_array_rests_on_trust.contains(&fid)
                        {
                            rests = Some(TrustRule::Writes);
                        } else if self.looked_up(&info, Rules::STRICT, &sl, fuel)? {
                            rests = Some(TrustRule::Lookups);
                        } else if strict_recovered
                            .as_ref()
                            .is_some_and(|set| !set.contains(&fid))
                        {
                            rests = Some(TrustRule::Writes);
                        }
                    }
                }
                facts.insert_static(fid, cd.ty, WireValue::Array(arr));
                if let Some(pre_insts) = pre_store_insts {
                    if let Some((pre_during, skipped_callbacks)) = compute_pre_store_during(
                        p,
                        cleaned,
                        &pre_insts,
                        cd.ty,
                        clinit,
                        graph,
                        &hashcode_proxies,
                        !run_rules.callbacks,
                        fuel,
                    )? {
                        if skipped_callbacks {
                            let extra = compute_pre_store_during(
                                p,
                                cleaned,
                                &pre_insts,
                                cd.ty,
                                clinit,
                                graph,
                                &hashcode_proxies,
                                false,
                                fuel,
                            )?
                            .map(|(strict_during, _)| {
                                strict_during
                                    .into_iter()
                                    .filter(|m| !pre_during.contains(m))
                                    .collect::<BTreeSet<MethodId>>()
                            });
                            facts.set_strict_field_during(fid, extra);
                        }
                        facts.set_field_during(fid, pre_during);
                    }
                }
                if let Some(rule) = rests {
                    facts.set_static_rests(fid, rule);
                    if let Some(c) = trust.values.get_mut(rule.index()) {
                        *c += 1;
                    }
                }
            }
        }

        charge(fuel, budget - rec_fuel.remaining())?;
        Ok(())
    }

    /// Interprocedural §4.4 verification for 0-arg static primitive-array getters (ONLY when
    /// `cfg-deobf` is enabled).
    ///
    /// For every static primitive array field `f` whose only non-read-only uses in the scan
    /// were `Terminator::Return` inside 0-arg static getters `G`, lifts every caller of every
    /// `G` and verifies that every returned array value is used ONLY in read-only ways
    /// (`Phi`/`CheckCast`, `ArrayGet`, `ArrayLength`, external JDK `read_only_consumer`, or
    /// static calls to verified `readonly_array_params` slots). Any unverified caller,
    /// unscanned method, direct method-handle target, reflection exposure (in strict mode),
    /// or budget exhaustion fails closed by inserting `f` into `self.array_bad`.
    #[allow(
        clippy::too_many_lines,
        reason = "bounded interprocedural getter verification with fail-closed checks"
    )]
    fn verify_getter_arrays(&mut self, cx: &StageCx<'_>, fuel: &mut Fuel) -> Result<(), Out> {
        let getters_by_field = std::mem::take(&mut self.getter_array_bad);
        if getters_by_field.is_empty() {
            return Ok(());
        }
        if self.unscanned.disqualifies() {
            self.array_bad.extend(getters_by_field.into_keys());
            return Ok(());
        }
        let p = self.program;
        // Collect strictly read-only primitive array parameter slots across scanned primary methods.
        let mut readonly_params: BTreeSet<(MethodId, usize)> = BTreeSet::new();
        for d in self.data {
            if !d.primary || !d.unscanned.is_empty() {
                continue;
            }
            for ms in &d.methods {
                if !ms.readonly_array_params.is_empty() {
                    charge(fuel, ms.readonly_array_params.len() as u64)?;
                    for &k in &ms.readonly_array_params {
                        readonly_params.insert((ms.id, usize::from(k)));
                    }
                }
            }
        }

        let budget = (fuel.remaining() / 4).min(MAX_GETTER_VERIFY_TOTAL_FUEL);
        let mut vfuel = Fuel::new(budget);
        let mut lifted_callers: BTreeMap<MethodId, Option<(MethodIr, Uses)>> = BTreeMap::new();
        let descs = Descs::default();

        for (f, getters) in getters_by_field {
            if self.array_bad.contains(&f) {
                continue;
            }
            let mut safe = true;
            let mut rests_on_trust = false;
            for g in getters {
                if vfuel.consume(1).is_err() {
                    safe = false;
                    break;
                }
                if self.direct_targets.contains(&g) {
                    safe = false;
                    break;
                }
                let Some(&(ci, _)) = self.scans.get(&g) else {
                    safe = false;
                    break;
                };
                let Some(d) = self.data.get(ci) else {
                    safe = false;
                    break;
                };
                if !d.primary || !d.unscanned.is_empty() {
                    safe = false;
                    break;
                }
                let is_static = p.get_class_by_id(d.class).is_some_and(|cd| {
                    cd.methods
                        .iter()
                        .find(|md| md.id == g)
                        .is_some_and(|md| md.access.is_static())
                });
                if !is_static {
                    safe = false;
                    break;
                }
                let Ok(reflected) =
                    self.reflect
                        .covers_or_subclass(p, &mut self.supers, d.ty, &mut vfuel)
                else {
                    safe = false;
                    break;
                };
                if reflected {
                    if self.rules.writes {
                        safe = false;
                        break;
                    }
                    rests_on_trust = true;
                }

                let mut callers: BTreeSet<MethodId> =
                    self.callers.get(&g).cloned().unwrap_or_default();
                for site in p.xrefs_to_method(g) {
                    if vfuel.consume(1).is_err() {
                        safe = false;
                        break;
                    }
                    callers.insert(site.method);
                }
                if !safe {
                    break;
                }

                for caller in callers {
                    if !lifted_callers.contains_key(&caller) {
                        if lifted_callers.len() >= MAX_GETTER_VERIFY_CALLERS || vfuel.is_exhausted()
                        {
                            safe = false;
                            break;
                        }
                        let lift_cap = vfuel.remaining().min(GETTER_CALLER_FUEL);
                        let mut lift_fuel = Fuel::new(lift_cap);
                        let lifted = (cx.lift)(caller, &mut lift_fuel)
                            .filter(|ir| ir.method == caller)
                            .map(|ir| {
                                let uses = Uses::new(&ir);
                                (ir, uses)
                            });
                        let _ = vfuel.consume(lift_cap - lift_fuel.remaining());
                        lifted_callers.insert(caller, lifted);
                    }
                    let Some(Some((caller_ir, caller_uses))) = lifted_callers.get(&caller) else {
                        safe = false;
                        break;
                    };
                    let check_cap = vfuel.remaining().min(GETTER_CALLER_FUEL);
                    let mut check_fuel = Fuel::new(check_cap);
                    let ok = verify_getter_caller_uses(
                        p,
                        caller_ir,
                        caller_uses,
                        g,
                        &readonly_params,
                        &descs,
                        &mut check_fuel,
                    );
                    let _ = vfuel.consume(check_cap - check_fuel.remaining());
                    if !matches!(ok, Ok(true)) {
                        safe = false;
                        break;
                    }
                }
                if !safe {
                    break;
                }
            }
            if !safe {
                self.array_bad.insert(f);
            } else if rests_on_trust {
                self.getter_array_rests_on_trust.insert(f);
            }
        }
        charge(fuel, budget - vfuel.remaining())?;
        Ok(())
    }
}

/// Resolves a static `MethodId` to its primary program definition `MethodId`, if any.
fn resolve_primary_static_method(program: &Program<'_>, mid: MethodId) -> Option<MethodId> {
    match program.resolve_method(mid, InvokeKind::Static) {
        Resolution::Defined { class, def }
        | Resolution::DefinedInSuper {
            found: class, def, ..
        } => {
            let cd = program.get_class_by_id(class)?;
            if program.role(cd.dex) != Role::Primary {
                return None;
            }
            Some(cd.methods.get(def)?.id)
        }
        _ => None,
    }
}

/// Verifies that every call to static array getter `getter` in `caller_ir` uses its returned
/// array value ONLY in read-only ways (`Phi`/`CheckCast` forwarding, `ArrayGet` as array,
/// `ArrayLength`, external JDK `read_only_consumer`, or static calls to verified
/// `readonly_params` slots).
fn verify_getter_caller_uses(
    program: &Program<'_>,
    caller_ir: &MethodIr,
    uses: &Uses,
    getter: MethodId,
    readonly_params: &BTreeSet<(MethodId, usize)>,
    descs: &Descs,
    fuel: &mut Fuel,
) -> Result<bool, Out> {
    let symbols = program.symbols();
    for b in caller_ir.block_ids() {
        charge(fuel, 1)?;
        for (_, inst) in caller_ir.insts_of(b) {
            charge(fuel, 1)?;
            let Op::Invoke {
                dst: Some(d),
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(mid),
                ..
            } = inst.op
            else {
                continue;
            };
            if resolve_primary_static_method(program, mid) != Some(getter) {
                continue;
            }
            let mut seen = BTreeSet::new();
            let mut work = vec![d];
            while let Some(v) = work.pop() {
                if !seen.insert(v) {
                    continue;
                }
                for u in uses.of(v) {
                    charge(fuel, 1)?;
                    let i = match *u {
                        Use::Term(b) => {
                            if caller_ir.block(b).is_some_and(|blk| {
                                matches!(
                                    blk.term,
                                    Terminator::If {
                                        cond: dexrs_ir::Cond::Eq | dexrs_ir::Cond::Ne,
                                        lhs,
                                        rhs: None,
                                        ..
                                    } if lhs == v
                                )
                            }) {
                                continue;
                            }
                            return Ok(false);
                        }
                        Use::Inst(i) => i,
                    };
                    let Some(uinst) = caller_ir.inst(i) else {
                        return Ok(false);
                    };
                    let ok = match uinst.op {
                        Op::Phi { dst, .. } | Op::CheckCast { dst, .. } => {
                            work.push(dst);
                            true
                        }
                        Op::ArrayGet { array, index, .. } => array == v && index != v,
                        Op::ArrayLength { .. } => true,
                        Op::Invoke {
                            kind, target, args, ..
                        } => {
                            let op_args = caller_ir.operands_of(args);
                            let external_ro = invoke_names(program, target).is_some_and(|c| {
                                target.method().is_some_and(|m| {
                                    matches!(
                                        program.resolve_method(m, kind),
                                        Resolution::External { .. }
                                    )
                                }) && {
                                    let desc = descs.of(symbols, c.proto);
                                    let first = usize::from(kind != InvokeKind::Static);
                                    op_args.iter().enumerate().all(|(k, &a)| {
                                        a != v
                                            || (k >= first
                                                && read_only_consumer(
                                                    c.class,
                                                    c.name,
                                                    &desc,
                                                    k - first,
                                                ))
                                    })
                                }
                            });
                            if external_ro {
                                true
                            } else if let (InvokeKind::Static, InvokeTarget::Method(h)) =
                                (kind, target)
                            {
                                resolve_primary_static_method(program, h).is_some_and(|rh| {
                                    op_args
                                        .iter()
                                        .enumerate()
                                        .all(|(k, &a)| a != v || readonly_params.contains(&(rh, k)))
                                })
                            } else {
                                false
                            }
                        }
                        _ => false,
                    };
                    if !ok {
                        return Ok(false);
                    }
                }
            }
        }
    }
    Ok(true)
}

/// Evaluates one pure 0-arg static `()I` helper summary over `facts` using [`KnownBits32`].
fn eval_int_helper(helper: &IntHelperSummary, facts: &EvalFacts) -> Option<StaticIntRange> {
    if helper.insts.is_empty() || helper.insts.len() > MAX_INT_HELPER_INSTS {
        return None;
    }
    let mut slots = [KnownBits32::unknown(); MAX_INT_HELPER_INSTS];
    for (idx, &inst) in helper.insts.iter().enumerate() {
        let val = match inst {
            IntHelperInst::Const(k) => KnownBits32::exact(k),
            IntHelperInst::StaticGet(fid) => {
                if let Some(sf) = facts.static_fact(fid) {
                    let k = match sf.value {
                        WireValue::Int(v) => v,
                        WireValue::Boolean(v) => i32::from(v),
                        WireValue::Byte(v) => i32::from(v),
                        WireValue::Char(v) => i32::from(v),
                        WireValue::Short(v) => i32::from(v),
                        _ => return None,
                    };
                    KnownBits32::exact(k)
                } else if let Some(&r) = facts.static_int_ranges().get(&fid) {
                    KnownBits32::from_range(r)
                } else {
                    return None;
                }
            }
            IntHelperInst::Unary { op, src } => slots.get(usize::from(src))?.eval_unary(op),
            IntHelperInst::Binary { op, lhs, rhs } => slots
                .get(usize::from(lhs))?
                .eval_binary(op, *slots.get(usize::from(rhs))?),
        };
        *slots.get_mut(idx)? = val;
    }
    slots.get(usize::from(helper.ret))?.to_range(helper.class)
}

/// Decodes a `fill-array-data` payload into a [`WireArray`] for primitive array type `desc`
/// (`[B`, `[C`, `[S`, `[I`, `[J`), requiring exact element width and element count.
fn decode_array_data(desc: &str, expected_len: usize, data: &ArrayData) -> Option<WireArray> {
    let width: u16 = match desc {
        "[B" => 1,
        "[C" | "[S" => 2,
        "[I" => 4,
        "[J" => 8,
        _ => return None,
    };
    if data.element_width != width
        || data.len() != expected_len
        || data.data.len() != expected_len.checked_mul(usize::from(width))?
    {
        return None;
    }
    Some(match desc {
        "[B" => WireArray::Byte(data.data.iter().map(|&b| b as i8).collect()),
        "[C" => WireArray::Char(
            data.elements()
                .map(|e| {
                    Ok::<u16, std::array::TryFromSliceError>(u16::from_le_bytes(e.try_into()?))
                })
                .collect::<Result<Vec<_>, _>>()
                .ok()?,
        ),
        "[S" => WireArray::Short(
            data.elements()
                .map(|e| {
                    Ok::<i16, std::array::TryFromSliceError>(i16::from_le_bytes(e.try_into()?))
                })
                .collect::<Result<Vec<_>, _>>()
                .ok()?,
        ),
        "[I" => WireArray::Int(
            data.elements()
                .map(|e| {
                    Ok::<i32, std::array::TryFromSliceError>(i32::from_le_bytes(e.try_into()?))
                })
                .collect::<Result<Vec<_>, _>>()
                .ok()?,
        ),
        "[J" => WireArray::Long(
            data.elements()
                .map(|e| {
                    Ok::<i64, std::array::TryFromSliceError>(i64::from_le_bytes(e.try_into()?))
                })
                .collect::<Result<Vec<_>, _>>()
                .ok()?,
        ),
        _ => return None,
    })
}

/// Resolves the constant `i32` switch key on entry to block `cur` from `prev`, checking both
/// directly constant keys and a `Phi` in `cur` whose incoming value along `(prev_blk, prev_edge)`
/// is constant.
fn resolve_switch_key_const(
    ir: &MethodIr,
    cur: BlockId,
    blk: &Block,
    key: ValueId,
    prev: Option<(BlockId, EdgeKind)>,
    consts: &[Option<i32>],
) -> Option<i32> {
    if let Some(k) = consts.get(key.index()).copied().flatten() {
        return Some(k);
    }
    let (prev_blk, prev_edge) = prev?;
    let Def::Phi(phi_id) = ir.value(key)?.def else {
        return None;
    };
    let phi_inst = ir.inst(phi_id)?;
    if phi_inst.block != cur {
        return None;
    }
    let Op::Phi { args, .. } = phi_inst.op else {
        return None;
    };
    let mut matched: Option<usize> = None;
    for (idx, p) in blk.preds.iter().enumerate() {
        if p.block == prev_blk && p.edge == prev_edge {
            if matched.is_some() {
                return None;
            }
            matched = Some(idx);
        }
    }
    let pred_idx = matched?;
    let incoming = *ir.operands_of(args).get(pred_idx)?;
    consts.get(incoming.index()).copied().flatten()
}

/// Computes the ordered list of blocks in `ir` visited by the unique catch-free deterministic
/// entry prefix starting at `ir.entry` (following `Goto` and constant-key `Switch` transitions
/// up to [`MAX_CLINIT_PREFIX_STEPS`] steps, stopping before any block with catch handlers and
/// at the first branch, dynamic switch key, return, throw, or revisit).
///
/// Every normal execution of `<clinit>` that reaches any `Terminator::Return` MUST execute
/// every block in the returned prefix first (any exception along this catch-free prefix aborts
/// `<clinit>` uncaught).
fn compute_clinit_entry_prefix(
    program: &Program<'_>,
    ir: &MethodIr,
    eval_facts: &EvalFacts,
    fuel: &mut Fuel,
) -> Vec<BlockId> {
    let mut prefix = Vec::new();
    let Ok(consts) = crate::cfg::opaque::compute_i32_constants(
        ir,
        Some(eval_facts),
        Some(program),
        ir.method,
        fuel,
    ) else {
        return prefix;
    };
    let mut cur = ir.entry;
    let mut prev: Option<(BlockId, EdgeKind)> = None;
    let mut visited: BTreeSet<(BlockId, Option<crate::cfg::EdgeKey>)> = BTreeSet::new();

    for _ in 0..MAX_CLINIT_PREFIX_STEPS {
        if fuel.consume(1).is_err() {
            break;
        }
        let state_key = (cur, prev.map(|(pb, pe)| crate::cfg::EdgeKey::new(pb, pe)));
        if !visited.insert(state_key) {
            break;
        }
        let Some(blk) = ir.block(cur) else {
            break;
        };
        if !blk.catches.is_empty() {
            break;
        }
        prefix.push(cur);
        match blk.term {
            Terminator::Goto(next) => {
                let edge = if blk.term_at.is_some() {
                    EdgeKind::Jump
                } else {
                    EdgeKind::Fallthrough
                };
                prev = Some((cur, edge));
                cur = next;
            }
            Terminator::Switch {
                key,
                table,
                default,
            } => {
                let Some(k) = resolve_switch_key_const(ir, cur, blk, key, prev, &consts) else {
                    break;
                };
                let Some(t) = ir.switch_table(table) else {
                    break;
                };
                if fuel.consume(t.cases.len() as u64 + 1).is_err() {
                    break;
                }
                let (next, edge) = match t.cases.iter().find(|c| c.key == k) {
                    Some(c) => (c.target, EdgeKind::Switch(k)),
                    None => (default, EdgeKind::SwitchDefault),
                };
                prev = Some((cur, edge));
                cur = next;
            }
            _ => break,
        }
    }
    prefix
}

/// One primitive-array table recovered from a cleaned `<clinit>`, together with the ordered
/// instructions strictly before its `StaticPut` when the store lies in the unique catch-free
/// deterministic entry prefix.
struct RecoveredTable {
    array: WireArray,
    pre_store_insts: Option<Vec<InstId>>,
}

/// Computes the sound pre-store `during` set for a field stored immediately after `pre_insts`
/// along the unique catch-free deterministic entry prefix of `clinit` on class `class_ty`.
///
/// Returns `Ok(Some((methods, skipped_callbacks)))` when every instruction in `pre_insts` has
/// a completely known call/init footprint and the resulting reach from
/// superclass/superinterface `<clinit>`s plus `pre_insts` is bounded (`!reach.everything`),
/// else `Ok(None)` (fail closed to full `ClassFacts::during`).
#[allow(
    clippy::too_many_arguments,
    reason = "pre-store init-graph reach context"
)]
fn compute_pre_store_during(
    program: &Program<'_>,
    cleaned: &MethodIr,
    pre_insts: &[InstId],
    class_ty: TypeId,
    clinit: MethodId,
    graph: &mut Graph<'_, '_>,
    hashcode_proxies: &HashSet<MethodId>,
    skip_callbacks: bool,
    fuel: &mut Fuel,
) -> Result<Option<(BTreeSet<MethodId>, bool)>, Out> {
    let symbols = program.symbols();
    let mut pre_calls: Vec<(MethodId, InvokeKind)> = Vec::new();
    let mut pre_inits: Vec<TypeId> = Vec::new();
    let mut leaf_proxies: BTreeSet<MethodId> = BTreeSet::new();

    for &i in pre_insts {
        charge(fuel, 1)?;
        let Some(inst) = cleaned.inst(i) else {
            return Ok(None);
        };
        match inst.op {
            Op::Const {
                value: ConstValue::MethodHandle(_),
                ..
            } => return Ok(None),
            Op::Const { .. }
            | Op::Unary { .. }
            | Op::Binary { .. }
            | Op::Compare { .. }
            | Op::Phi { .. }
            | Op::CheckCast { .. }
            | Op::InstanceOf { .. }
            | Op::NewArray { .. }
            | Op::FilledNewArray { .. }
            | Op::FillArrayData { .. }
            | Op::ArrayGet { .. }
            | Op::ArrayPut { .. }
            | Op::ArrayLength { .. }
            | Op::InstanceGet { .. }
            | Op::InstancePut { .. } => {}
            Op::NewInstance { ty, .. } => {
                if program.class_id(ty).is_some() {
                    pre_inits.push(ty);
                }
            }
            Op::StaticGet { field, .. } => {
                if let Some((cid, idx)) = field.field().and_then(|f| program.resolve_field_def(f)) {
                    if let Some(cd) = program.get_class_by_id(cid) {
                        if cd.fields.get(idx).is_some_and(|fd| fd.is_static) {
                            pre_inits.push(cd.ty);
                        }
                    }
                }
            }
            Op::StaticPut { field, .. } => {
                if let Some((cid, idx)) = program.resolve_field_def(field) {
                    if let Some(cd) = program.get_class_by_id(cid) {
                        if cd.fields.get(idx).is_some_and(|fd| fd.is_static) {
                            pre_inits.push(cd.ty);
                        }
                    }
                }
            }
            Op::Invoke {
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(m),
                args,
                ..
            } => {
                let Some(rm) = resolve_primary_static_method(program, m) else {
                    return Ok(None);
                };
                if let Some(ms) = symbols.get_method(rm) {
                    pre_inits.push(ms.class);
                }
                let op_args = cleaned.operands_of(args);
                let is_string_proxy = hashcode_proxies.contains(&rm)
                    && matches!(op_args, &[a0] if is_const_string(program, cleaned, a0)
                        || value_type(cleaned, a0)
                            .is_some_and(|t| symbols.type_desc(t) == "Ljava/lang/String;"));
                if is_string_proxy {
                    leaf_proxies.insert(rm);
                } else {
                    pre_calls.push((m, InvokeKind::Static));
                }
            }
            _ => return Ok(None),
        }
    }

    let Chain::Nodes(all_roots) = graph.chain(class_ty, fuel).ok_or(Out)? else {
        return Ok(None);
    };
    let clinit_node = graph.node(clinit);
    let super_roots: Vec<u32> = all_roots
        .iter()
        .copied()
        .filter(|&n| Some(n) != clinit_node)
        .collect();
    let reach = graph
        .reach(
            &super_roots,
            &pre_calls,
            &pre_inits,
            &[],
            skip_callbacks,
            fuel,
        )
        .ok_or(Out)?;
    if reach.everything {
        return Ok(None);
    }
    let mut pre_during: BTreeSet<MethodId> = reach.methods.into_iter().collect();
    pre_during.extend(leaf_proxies);
    Ok(Some((pre_during, skip_callbacks && reach.skipped)))
}

/// Extracts constant primitive-array tables from a cleaned `<clinit>` IR when each field has
/// a single reachable `NewArray` + `FillArrayData` + `StaticPut` in one block that dominates
/// every reachable `Return` (either statically over normal+catch edges, or dynamically via the
/// catch-free deterministic entry prefix before any branch or return) and the array value never
/// mutates or escapes anywhere in `<clinit>`.
fn extract_clinit_tables(
    program: &Program<'_>,
    ir: &MethodIr,
    eval_facts: &EvalFacts,
    cand_fields: &BTreeMap<FieldId, &'static str>,
    max_table_size: usize,
    fuel: &mut Fuel,
) -> BTreeMap<FieldId, RecoveredTable> {
    let mut out = BTreeMap::new();
    let n_blocks = ir.blocks.len();
    if fuel.consume(n_blocks as u64 + 1).is_err() || ir.entry.index() >= n_blocks {
        return out;
    }

    // 1. Reachability over ALL edges (normal + catch) from `ir.entry`.
    let mut reachable = vec![false; n_blocks];
    let mut stack = vec![ir.entry];
    if let Some(slot) = reachable.get_mut(ir.entry.index()) {
        *slot = true;
    } else {
        return out;
    }
    while let Some(b) = stack.pop() {
        let Some(blk) = ir.block(b) else {
            continue;
        };
        for s in &blk.succs {
            if let Some(slot) = reachable.get_mut(s.block.index()) {
                if !*slot {
                    *slot = true;
                    stack.push(s.block);
                }
            }
        }
        for c in &blk.catches {
            if let Some(slot) = reachable.get_mut(c.handler.index()) {
                if !*slot {
                    *slot = true;
                    stack.push(c.handler);
                }
            }
        }
    }

    // 2. Collect reachable `Return` blocks and candidate `StaticPut`s.
    let mut ret_blocks: Vec<BlockId> = Vec::new();
    let mut puts_by_field: BTreeMap<FieldId, Vec<(BlockId, usize, InstId, ValueId)>> =
        BTreeMap::new();
    for (bi, blk) in ir.blocks.iter().enumerate() {
        if !reachable.get(bi).copied().unwrap_or(false) {
            continue;
        }
        let bid = BlockId(bi as u32);
        if matches!(blk.term, Terminator::Return(_)) {
            ret_blocks.push(bid);
        }
        for (pos, &i) in blk.insts.iter().enumerate() {
            if fuel.consume(1).is_err() {
                return out;
            }
            if let Some(Op::StaticPut { field, value, .. }) = ir.inst(i).map(|x| x.op) {
                if let Some((cid, idx)) = program.resolve_field_def(field) {
                    if let Some(fd) = program
                        .get_class_by_id(cid)
                        .and_then(|cd| cd.fields.get(idx))
                    {
                        if fd.is_static && cand_fields.contains_key(&fd.id) {
                            puts_by_field
                                .entry(fd.id)
                                .or_default()
                                .push((bid, pos, i, value));
                        }
                    }
                }
            }
        }
    }
    if ret_blocks.is_empty() || !puts_by_field.values().any(|v| v.len() == 1) {
        return out;
    }

    // 3. Collect all uses of candidate array values across reachable blocks.
    let mut watched_vals: BTreeSet<ValueId> = BTreeSet::new();
    for puts in puts_by_field.values() {
        if let [(_, _, _, val)] = puts.as_slice() {
            watched_vals.insert(*val);
        }
    }
    let mut val_inst_uses: BTreeMap<ValueId, Vec<(BlockId, usize, InstId)>> = BTreeMap::new();
    let mut val_term_used: BTreeSet<ValueId> = BTreeSet::new();
    for (bi, blk) in ir.blocks.iter().enumerate() {
        if !reachable.get(bi).copied().unwrap_or(false) {
            continue;
        }
        let bid = BlockId(bi as u32);
        for (pos, &i) in blk.insts.iter().enumerate() {
            if fuel.consume(1).is_err() {
                return out;
            }
            let Some(inst) = ir.inst(i) else {
                continue;
            };
            for u in ir.uses_of(inst) {
                if watched_vals.contains(&u) {
                    val_inst_uses.entry(u).or_default().push((bid, pos, i));
                }
            }
        }
        for u in blk.term.uses().into_iter().flatten() {
            if watched_vals.contains(&u) {
                val_term_used.insert(u);
            }
        }
    }

    // 4. Compute full-CFG normal-completion dominance (handles catch edges soundly!), plus
    //    lazily compute the catch-free deterministic entry prefix when a dispatcher stays live.
    if fuel.consume(n_blocks as u64 + 1).is_err() {
        return out;
    }
    let flow = crate::flow::Flow::new(ir);
    let mut entry_prefix: Option<Vec<BlockId>> = None;
    let symbols = program.symbols();

    for (&fid, &desc) in cand_fields {
        let Some(puts) = puts_by_field.get(&fid) else {
            continue;
        };
        let &[(put_blk, put_pos, put_inst, value)] = puts.as_slice() else {
            continue;
        };
        if val_term_used.contains(&value) {
            continue;
        }
        // `put_blk` must dominate every reachable normal `Return` of `<clinit>` (either
        // statically over normal+catch edges, or dynamically via the catch-free deterministic
        // entry prefix before any branch or return).
        let prefix = entry_prefix
            .get_or_insert_with(|| compute_clinit_entry_prefix(program, ir, eval_facts, fuel));
        let prefix_idx = prefix.iter().position(|&b| b == put_blk);
        let dominates_all_returns = prefix_idx.is_some()
            || ret_blocks
                .iter()
                .all(|&rb| rb == put_blk || flow.block_dominates_normally(put_blk, rb));
        if !dominates_all_returns {
            continue;
        }
        // `value` must be defined in `put_blk` (before `put_pos`) by `Op::NewArray` of matching
        // type with constant positive length `n <= max_table_size`.
        let Some(Def::Inst(new_inst)) = ir.value(value).map(|v| v.def) else {
            continue;
        };
        let Some((new_blk, new_pos)) = flow.position(new_inst) else {
            continue;
        };
        if new_blk != put_blk || new_pos >= put_pos {
            continue;
        }
        let Some(Op::NewArray { ty, len, .. }) = ir.inst(new_inst).map(|x| x.op) else {
            continue;
        };
        if symbols.type_desc(ty) != desc {
            continue;
        }
        let Some(Def::Inst(len_inst)) = ir.value(len).map(|v| v.def) else {
            continue;
        };
        let Some(Op::Const {
            value: ConstValue::I32(n_i32),
            ..
        }) = ir.inst(len_inst).map(|x| x.op)
        else {
            continue;
        };
        let Ok(n) = usize::try_from(n_i32) else {
            continue;
        };
        if n == 0 || n > max_table_size {
            continue;
        }

        // Verify every reachable use of `value`: exactly one `FillArrayData` in `put_blk`
        // strictly between `new_pos` and `put_pos`, the one `StaticPut`, and optionally
        // read-only `ArrayGet`/`ArrayLength` uses; NO mutations or escapes anywhere.
        let mut fill_data: Option<dexrs_ir::ArrayDataId> = None;
        let mut uses_ok = true;
        for &(ublk, upos, uinst) in val_inst_uses.get(&value).map_or(&[][..], Vec::as_slice) {
            if uinst == put_inst {
                continue;
            }
            let Some(op) = ir.inst(uinst).map(|x| x.op) else {
                uses_ok = false;
                break;
            };
            match op {
                Op::FillArrayData { array, data }
                    if array == value
                        && ublk == put_blk
                        && new_pos < upos
                        && upos < put_pos
                        && fill_data.is_none() =>
                {
                    fill_data = Some(data);
                }
                Op::ArrayGet { array, index, .. } if array == value && index != value => {}
                Op::ArrayLength { array, .. } if array == value => {}
                _ => {
                    uses_ok = false;
                    break;
                }
            }
        }
        if !uses_ok {
            continue;
        }
        let Some(data_id) = fill_data else {
            continue;
        };
        if fuel.consume(n as u64).is_err() {
            return out;
        }
        let Some(payload) = ir.array_data_at(data_id) else {
            continue;
        };
        if let Some(arr) = decode_array_data(desc, n, payload) {
            let pre_store_insts = prefix_idx.and_then(|pidx| {
                let mut pre = Vec::new();
                for &b in prefix.get(..pidx)? {
                    if let Some(blk) = ir.block(b) {
                        pre.extend(blk.insts.iter().copied());
                    }
                }
                if let Some(blk) = ir.block(put_blk) {
                    pre.extend(blk.insts.get(..put_pos)?.iter().copied());
                }
                Some(pre)
            });
            out.insert(
                fid,
                RecoveredTable {
                    array: arr,
                    pre_store_insts,
                },
            );
        }
    }
    out
}

/// Inserts every resolved static field written by a reachable `Op::StaticPut` in `ir` into
/// `out`. Returns `false` if `fuel` runs out or `ir.entry` is out of bounds.
fn surviving_static_puts(
    program: &Program<'_>,
    ir: &MethodIr,
    out: &mut BTreeSet<FieldId>,
    fuel: &mut Fuel,
) -> bool {
    let n = ir.blocks.len();
    if fuel.consume(n as u64 + 1).is_err() {
        return false;
    }
    let mut seen = vec![false; n];
    let mut stack = vec![ir.entry];
    if let Some(slot) = seen.get_mut(ir.entry.index()) {
        *slot = true;
    } else {
        return false;
    }
    while let Some(b) = stack.pop() {
        let Some(blk) = ir.block(b) else {
            continue;
        };
        for &i in &blk.insts {
            if fuel.consume(1).is_err() {
                return false;
            }
            if let Some(Op::StaticPut { field, .. }) = ir.inst(i).map(|x| x.op) {
                if let Some((cid, idx)) = program.resolve_field_def(field) {
                    if let Some(fd) = program
                        .get_class_by_id(cid)
                        .and_then(|cd| cd.fields.get(idx))
                    {
                        if fd.is_static {
                            out.insert(fd.id);
                        }
                    }
                }
            }
        }
        for s in &blk.succs {
            if let Some(slot) = seen.get_mut(s.block.index()) {
                if !*slot {
                    *slot = true;
                    stack.push(s.block);
                }
            }
        }
        for c in &blk.catches {
            if let Some(slot) = seen.get_mut(c.handler.index()) {
                if !*slot {
                    *slot = true;
                    stack.push(c.handler);
                }
            }
        }
    }
    true
}

/// The constant constructor `c` establishes for field `f`, following `this(..)` and
/// checking the superclass chain (§4.7).
fn establish(
    ctors: &HashMap<MethodId, &CtorScan>,
    benign: &mut HashMap<MethodId, bool>,
    graph: &mut Graph<'_, '_>,
    c: &CtorScan,
    f: FieldId,
    fuel: &mut Fuel,
) -> Result<Option<Box<[u16]>>, Out> {
    let mut cur = c;
    let mut seen = HashSet::new();
    loop {
        charge(fuel, 1)?;
        if !seen.insert(cur.id) {
            return Ok(None);
        }
        let Some((_, est)) = cur.establishes.iter().find(|(x, _)| *x == f) else {
            return Ok(None);
        };
        match est {
            Establish::Stores { text, after_super } => {
                let ok = match after_super {
                    None | Some(SuperCall::Object) => true,
                    Some(SuperCall::Other) => false,
                    Some(SuperCall::Program(m)) => chain_benign(ctors, benign, graph, *m, fuel)?,
                };
                return Ok(ok.then(|| text.clone()));
            }
            Establish::Delegates(d) => match ctors.get(d) {
                Some(next) => cur = next,
                None => return Ok(None),
            },
            Establish::Fails => return Ok(None),
        }
    }
}

/// Whether the constructor chain from `m` up to `java.lang.Object.<init>` lets `this`
/// escape nowhere (§4.7): each constructor is benign by its own scan and none of its calls
/// can reach a primary-program method (the init graph's cached targets, asked once per
/// constructor).
fn chain_benign(
    ctors: &HashMap<MethodId, &CtorScan>,
    benign: &mut HashMap<MethodId, bool>,
    graph: &mut Graph<'_, '_>,
    m: MethodId,
    fuel: &mut Fuel,
) -> Result<bool, Out> {
    let mut cur = m;
    let mut seen = HashSet::new();
    loop {
        charge(fuel, 1)?;
        if !seen.insert(cur) {
            return Ok(false);
        }
        let Some(c) = ctors.get(&cur) else {
            return Ok(false);
        };
        let ok = if let Some(&b) = benign.get(&cur) {
            b
        } else {
            let mut b = c.benign;
            for &(callee, kind) in &c.calls {
                if !b {
                    break;
                }
                if graph.calls_program(callee, kind, fuel).ok_or(Out)? {
                    b = false;
                }
            }
            benign.insert(cur, b);
            b
        };
        if !ok {
            return Ok(false);
        }
        match c.next {
            Some(SuperCall::Object) => return Ok(true),
            Some(SuperCall::Program(n)) => cur = n,
            Some(SuperCall::Other) | None => return Ok(false),
        }
    }
}

/// A candidate value of a static: the simulation's, or the dex static value of a static
/// nothing stores (§10.5).
enum Val<'v> {
    Sim(&'v WireValue),
    Dex(WireValue),
}

/// Whether an array is one the facts record as a table: one dimension of primitives or
/// strings (§4.5, §10.7).
fn table_kind(a: &WireArray) -> bool {
    match a {
        WireArray::Ref { ty, items } => {
            &**ty == "[Ljava/lang/String;"
                && items
                    .iter()
                    .all(|i| matches!(i, WireValue::String(_) | WireValue::Null(_)))
        }
        _ => true,
    }
}

/// The number of elements of an array.
fn wire_len(a: &WireArray) -> usize {
    match a {
        WireArray::Boolean(v) => v.len(),
        WireArray::Byte(v) => v.len(),
        WireArray::Char(v) => v.len(),
        WireArray::Short(v) => v.len(),
        WireArray::Int(v) => v.len(),
        WireArray::Long(v) => v.len(),
        WireArray::Float(v) => v.len(),
        WireArray::Double(v) => v.len(),
        WireArray::Ref { items, .. } => items.len(),
    }
}

/// The array elements and string code units of a value the merge records (one unit for a
/// scalar), the merge's charge for copying it into the facts.
fn wire_units(v: &WireValue) -> u64 {
    match v {
        WireValue::String(t) => 1 + t.len() as u64,
        WireValue::Array(WireArray::Ref { items, .. }) => {
            1 + items.iter().map(wire_units).fold(0u64, u64::saturating_add)
        }
        WireValue::Array(a) => 1 + wire_len(a) as u64,
        _ => 1,
    }
}

/// One frozen singleton the merge decided (§10.6): the static, its class, the object's class
/// and the readable fields.
type Frozen = (FieldId, TypeId, TypeId, Vec<(FieldId, WireValue)>);

/// Whether a field's type is integral (a parity static's, §4.8).
/// The array dimensions of type `desc` (`0` for no array).
fn array_dims(desc: &str) -> usize {
    desc.bytes().take_while(|&b| b == b'[').count()
}

/// How deep arrays nest in `v`: `0` for no array, `1` for an array holding no array, and so
/// on. Iterative, over every element.
fn array_depth(v: &WireValue) -> usize {
    let mut deepest = 0;
    let mut work: Vec<(&WireValue, usize)> = vec![(v, 0)];
    while let Some((w, d)) = work.pop() {
        let WireValue::Array(a) = w else { continue };
        deepest = deepest.max(d + 1);
        if let WireArray::Ref { items, .. } = a {
            work.extend(items.iter().map(|i| (i, d + 1)));
        }
    }
    deepest
}

fn integral(desc: &str) -> bool {
    matches!(desc, "I" | "J" | "S" | "B" | "C" | "Z")
}

impl Merge<'_, '_> {
    /// Whether a reflective, method-handle, `Unsafe`, `VarHandle` or updater write may reach
    /// field `info` under `rules` (§4.3; an unresolved one reaching a static only under rule
    /// (a)), or a method handle names it.
    fn written_elsewhere(
        &mut self,
        info: &FieldInfo<'_>,
        rules: Rules,
        fuel: &mut Fuel,
    ) -> Result<bool, Out> {
        if self.handle_fields.contains(&info.id) {
            return Ok(true);
        }
        let p = self.program;
        let offsets = self.refl.static_offsets;
        let world = if rules.writes {
            self.strict.as_ref()
        } else {
            self.trusting.as_ref()
        }
        .ok_or(Out)?;
        world
            .writes
            .reaches_field(p, &mut self.supers, info, rules.writes, offsets, fuel)
    }

    /// Whether a reflective lookup may obtain field `info` (§4.4): one resolved to it, or,
    /// for a static only under rule (b) and for an instance field always, an unresolved one
    /// whose set reaches it.
    fn obtained(
        &mut self,
        info: &FieldInfo<'_>,
        rules: Rules,
        fuel: &mut Fuel,
    ) -> Result<bool, Out> {
        let p = self.program;
        let world = if rules.writes {
            self.strict.as_ref()
        } else {
            self.trusting.as_ref()
        }
        .ok_or(Out)?;
        if world.lookups.exact(info.id) {
            return Ok(true);
        }
        if info.is_static && !rules.lookups {
            return Ok(false);
        }
        world
            .lookups
            .reaches_field(p, &mut self.supers, info, true, false, fuel)
    }

    /// The junk and parity-only statics (§4.8) under the run's rules, recorded into `facts`
    /// with the `trust-statics` rule each rests on. None when a method is unscanned (§4.1).
    #[allow(
        clippy::too_many_lines,
        clippy::many_single_char_names,
        reason = "§4.8's candidates and initial parities for one program, kept together, in \
                  the merge's short names"
    )]
    fn junk_kinds(
        &mut self,
        graph: &mut Graph<'_, '_>,
        facts: &mut EvalFacts,
        fuel: &mut Fuel,
    ) -> Result<(), Out> {
        if self.unscanned.disqualifies() {
            return Ok(());
        }
        let p = self.program;
        let s = p.symbols();
        let mut jf = super::junk::JunkFacts::default();
        for d in self.data {
            for ms in &d.methods {
                jf.add(&ms.junk, fuel).ok_or(Out)?;
            }
        }
        // The methods that read each static.
        let mut readers: HashMap<FieldId, BTreeSet<MethodId>> = HashMap::new();
        for d in self.data {
            for ms in &d.methods {
                charge(fuel, ms.reads.len() as u64)?;
                for &f in &ms.reads {
                    if jf.stores.contains_key(&f) && !jf.observed.contains(&f) {
                        readers.entry(f).or_default().insert(ms.id);
                    }
                }
            }
        }
        let by_ty: HashMap<TypeId, usize> = self
            .data
            .iter()
            .enumerate()
            .map(|(i, d)| (d.ty, i))
            .collect();
        // during(D) with every edge followed, per class asked.
        let mut during: HashMap<TypeId, Option<BTreeSet<MethodId>>> = HashMap::new();
        // The private statics of primary classes that some `sput` stores and nothing
        // observes, with their types and initial parities: the parity of §10.5's value (else
        // even), or, when the class's `<clinit>` prefix stores an integral constant into it
        // before any read of it there and no method that may run during the class's
        // initialisation (other than `<clinit>`) reads it, that constant's parity, since no
        // read can see the value before it.
        let mut pre: Vec<(TypeId, dexrs_model::FieldDef)> = Vec::new();
        let mut decls_of: HashMap<TypeId, Option<Box<[dexrs_model::FieldDecl]>>> = HashMap::new();
        let mut kinds_of: BTreeSet<FieldId> = BTreeSet::new();
        let mut initial: BTreeMap<FieldId, bool> = BTreeMap::new();
        let stored: Vec<FieldId> = jf.stores.keys().copied().collect();
        for f in stored {
            charge(fuel, 1)?;
            if jf.observed.contains(&f) {
                continue;
            }
            let Some((c, k)) = p.resolve_field_def(f) else {
                continue;
            };
            let Some(cd) = p.get_class_by_id(c) else {
                continue;
            };
            let Some(fd) = cd.fields.get(k).copied() else {
                continue;
            };
            if p.role(cd.dex) != Role::Primary || !fd.is_static || !fd.access.is_private() {
                continue;
            }
            let desc = s.get_field(fd.id).map_or("", |fs| s.type_desc(fs.ty));
            if integral(desc) {
                kinds_of.insert(fd.id);
                let decls = decls_of
                    .entry(cd.ty)
                    .or_insert_with(|| p.field_decls(cd.ty));
                let constant = decls
                    .as_ref()
                    .and_then(|ds| ds.get(k))
                    .and_then(|dd| dd.constant.as_ref())
                    .and_then(|v| super::sim::initial_wire(p, desc, v));
                let mut odd = match constant {
                    Some(WireValue::Int(v)) => v & 1 != 0,
                    Some(WireValue::Long(v)) => v & 1 != 0,
                    Some(WireValue::Short(v)) => v & 1 != 0,
                    Some(WireValue::Byte(v)) => v & 1 != 0,
                    Some(WireValue::Char(v)) => v & 1 != 0,
                    Some(WireValue::Boolean(v)) => v,
                    _ => false,
                };
                let data = by_ty.get(&cd.ty).and_then(|&i| self.data.get(i));
                let sim = data.and_then(|d| d.sim.as_ref().map(|x| (x, d.clinit)));
                if let Some((sim, Some(clinit))) = sim {
                    let store = sim.first_stores.iter().find(|(g, _, _)| *g == fd.id);
                    if let Some(&(_, k, Some(par))) = store {
                        let read_after = sim
                            .reads
                            .iter()
                            .find(|(g, _)| *g == fd.id)
                            .is_none_or(|(_, r)| *r > k)
                            && sim.reads_all.is_none_or(|r| r > k);
                        if read_after {
                            if let std::collections::hash_map::Entry::Vacant(e) =
                                during.entry(cd.ty)
                            {
                                let set = match graph.chain(cd.ty, fuel).ok_or(Out)? {
                                    Chain::Nodes(roots) => {
                                        let r = graph
                                            .reach(&roots, &[], &[], &[], false, fuel)
                                            .ok_or(Out)?;
                                        (!r.everything).then(|| r.methods.into_iter().collect())
                                    }
                                    Chain::Truncated => None,
                                };
                                e.insert(set);
                            }
                            let quiet =
                                during
                                    .get(&cd.ty)
                                    .and_then(Option::as_ref)
                                    .is_some_and(|set| {
                                        readers.get(&fd.id).is_none_or(|rs| {
                                            rs.iter().all(|r| *r == clinit || !set.contains(r))
                                        })
                                    });
                            if quiet {
                                odd = par;
                            }
                        }
                    }
                }
                initial.insert(fd.id, odd);
            }
            pre.push((cd.ty, fd));
        }
        if pre.is_empty() {
            return Ok(());
        }
        let run = self.rules;
        let decide = |m: &mut Self, rules: Rules, fuel: &mut Fuel| -> Result<_, Out> {
            let mut cands = BTreeSet::new();
            for (ty, fd) in &pre {
                let info = FieldInfo::of(p, *ty, fd);
                if !m.written_elsewhere(&info, rules, fuel)? && !m.obtained(&info, rules, fuel)? {
                    cands.insert(fd.id);
                }
            }
            super::junk::resolve(&cands, &jf, &kinds_of, &initial, fuel).ok_or(Out)
        };
        let kinds = decide(self, run, fuel)?;
        // With trust-statics, the kinds the strict rules would not give, under the first rule
        // of the ladder that drops them (only (a) and (b) bear on §4.8).
        let mut rests: BTreeMap<FieldId, TrustRule> = BTreeMap::new();
        if run == Rules::TRUSTING && !kinds.is_empty() {
            for (rules, rule) in Rules::LADDER.into_iter().take(2) {
                let strict = decide(self, rules, fuel)?;
                for (f, k) in &kinds {
                    if !rests.contains_key(f) && strict.get(f) != Some(k) {
                        rests.insert(*f, rule);
                    }
                }
            }
        }
        // A static whose value the facts record (§4.6) keeps it: its reads fold to the value,
        // which a kind would replace by an unknown or a parity. It stays in the fixpoint
        // above, so the statics its values flow into keep their proofs.
        for (f, k) in kinds {
            charge(fuel, 1)?;
            if facts.static_fact(f).is_none() {
                facts.insert_static_kind(f, k);
                if let Some(r) = rests.get(&f) {
                    facts.set_kind_rests(f, *r);
                }
            }
        }
        Ok(())
    }

    /// The construction-only methods (§10.6, `KeyData.resolveConstructionOnly`) among those
    /// it matters for: the greatest set of instance methods of primary classes, not
    /// constructors, that every call which may dispatch to them (`possible_targets`) makes on
    /// its own `this` from a constructor of their class or from another such method of it,
    /// which no method handle or `invoke-custom` reaches, which override no framework method
    /// (a framework callback may run them on any object), and of a class no unresolved
    /// reflective invocation may denote (§4.2). Only the methods that write or leak, from
    /// their own `this`, an array field of `relevant` are asked about, with the methods that
    /// call them on `this` (whose own status decides theirs); the call sites examined are
    /// those whose named method has the name and prototype of one asked about, so that
    /// `possible_targets` is asked only for them.
    #[allow(
        clippy::too_many_lines,
        reason = "the worklist over the call sites and the fixpoint, kept together"
    )]
    fn construction_only(
        &mut self,
        relevant: &HashSet<FieldId>,
        fuel: &mut Fuel,
    ) -> Result<HashSet<MethodId>, Out> {
        if relevant.is_empty() {
            return Ok(HashSet::new());
        }
        let p = self.program;
        let syms = p.symbols();
        let data = self.data;
        let mut direct: HashSet<MethodId> = HashSet::new();
        for d in data {
            for ms in &d.methods {
                charge(fuel, 1 + ms.direct.len() as u64)?;
                direct.extend(ms.direct.iter().copied());
            }
        }
        // Whether a method may be construction-only, and its class.
        let mut reflected: HashMap<TypeId, bool> = HashMap::new();
        let mut eligible =
            |m: &mut Self, id: MethodId, fuel: &mut Fuel| -> Result<Option<TypeId>, Out> {
                charge(fuel, 1)?;
                let Some(&(ci, mi)) = m.scans.get(&id) else {
                    return Ok(None);
                };
                let Some(d) = data.get(ci) else {
                    return Ok(None);
                };
                let Some(ms) = d.methods.get(mi) else {
                    return Ok(None);
                };
                let is_static = p
                    .method_def(ms.id)
                    .and_then(|(c, k)| c.methods.get(k))
                    .is_none_or(|md| md.access.is_static());
                if !d.primary
                    || is_static
                    || ms.is_ctor
                    || ms.is_clinit
                    || ms.overrides_framework
                    || direct.contains(&ms.id)
                {
                    return Ok(None);
                }
                let covered = if let Some(&c) = reflected.get(&d.ty) {
                    c
                } else {
                    let c = m.reflect.covers(p, &mut m.supers, d.ty, fuel)?;
                    reflected.insert(d.ty, c);
                    c
                };
                Ok((!covered).then_some(d.ty))
            };
        // The methods asked about, with their classes.
        let mut cand: HashMap<MethodId, TypeId> = HashMap::new();
        let mut work: Vec<MethodId> = Vec::new();
        for d in data {
            for ms in &d.methods {
                charge(fuel, ms.escape.escapes.len() as u64)?;
                if ms
                    .escape
                    .escapes
                    .iter()
                    .any(|(f, this)| *this && relevant.contains(f))
                    && !cand.contains_key(&ms.id)
                {
                    if let Some(t) = eligible(self, ms.id, fuel)? {
                        cand.insert(ms.id, t);
                        work.push(ms.id);
                    }
                }
            }
        }
        // Every call that may dispatch to a method of an examined signature, by target
        // (whether or not the target is asked about yet): caller, its class, whether it is a
        // constructor, whether the receiver is its `this`. A call can dispatch only to a
        // method of the name and prototype it names, so once a signature is examined the
        // list of each of its methods is complete. One pass over the program's call sites
        // per round of new signatures; each method asked about is then followed once, after
        // its signature was examined, whatever the round or order that added it.
        let mut calls: HashMap<MethodId, Vec<(MethodId, TypeId, bool, bool)>> = HashMap::new();
        let mut targets: HashMap<(MethodId, u8), Vec<MethodId>> = HashMap::new();
        let mut sigs_done: HashSet<(dexrs_model::StringId, dexrs_model::ProtoId)> = HashSet::new();
        while !work.is_empty() {
            let batch: Vec<MethodId> = std::mem::take(&mut work);
            let mut sigs: HashSet<(dexrs_model::StringId, dexrs_model::ProtoId)> = HashSet::new();
            for &m in &batch {
                if let Some(ms) = syms.get_method(m) {
                    if sigs_done.insert((ms.name, ms.proto)) {
                        sigs.insert((ms.name, ms.proto));
                    }
                }
            }
            if !sigs.is_empty() {
                for d in data {
                    for ms in &d.methods {
                        charge(fuel, 1 + ms.escape.calls.len() as u64)?;
                        for &(n, kind, on_this) in &ms.escape.calls {
                            let Some(named) = syms.get_method(n) else {
                                continue;
                            };
                            if !sigs.contains(&(named.name, named.proto)) {
                                continue;
                            }
                            // Asked once per named method and kind; every use charged.
                            let list = targets
                                .entry((n, kind as u8))
                                .or_insert_with(|| p.possible_targets(n, kind));
                            charge(fuel, 1 + list.len() as u64)?;
                            for &t in list.iter() {
                                calls
                                    .entry(t)
                                    .or_default()
                                    .push((ms.id, d.ty, ms.is_ctor, on_this));
                            }
                        }
                    }
                }
            }
            // A caller on `this` from the class of a method asked about that is not a
            // constructor must be construction-only itself.
            for m in batch {
                let class = cand.get(&m).copied();
                let Some(sites) = calls.get(&m) else { continue };
                charge(fuel, sites.len() as u64)?;
                for &(c, cc, ctor, this) in sites {
                    if this && !ctor && Some(cc) == class && !cand.contains_key(&c) {
                        if let Some(t) = eligible(self, c, fuel)? {
                            cand.insert(c, t);
                            work.push(c);
                        }
                    }
                }
            }
        }
        let mut co: HashSet<MethodId> = cand.keys().copied().collect();
        loop {
            charge(fuel, co.len() as u64)?;
            let bad: Vec<MethodId> = co
                .iter()
                .copied()
                .filter(|m| {
                    let class = cand.get(m).copied();
                    calls.get(m).is_none_or(|cs| {
                        cs.is_empty()
                            || cs.iter().any(|&(c, cc, ctor, this)| {
                                !(this && Some(cc) == class && (ctor || co.contains(&c)))
                            })
                    })
                })
                .collect();
            if bad.is_empty() {
                break;
            }
            for b in bad {
                co.remove(&b);
            }
        }
        Ok(co)
    }

    /// The frozen singletons (§10.6), recorded into `facts`: each candidate of a primary
    /// class's `<clinit>` prefix whose static has no store but that one and no untrusted
    /// write, settles before any stale read of an own static (§4.5), and whose object the
    /// evaluator constructs over the facts recorded so far, on at most half of the merge
    /// fuel left for all the constructions together. A field of the object is readable when
    /// it has no untrusted write (§4.3: no `iput` outside a constructor on its own `this`,
    /// no reflective, method-handle, `Unsafe`, `VarHandle` or updater write) and, when it
    /// holds an array, no write or leak of the contents outside a construction-only method
    /// on its own `this` and no reflective lookup obtains it; an array is readable only from
    /// a field whose declared array type covers every level it nests to (the escape scan
    /// traces only those, so an array in an `Object` field, or an `int[]` held in an
    /// `Object[]`, may be written through a cast it does not see). An array field two frozen
    /// objects share (the same field declaration) is readable in neither: the evaluator
    /// keeps one copy per field and evaluation. None when a method is unscanned (§4.1).
    #[allow(
        clippy::too_many_lines,
        reason = "§10.6's conditions for one candidate, kept together"
    )]
    fn singletons(
        &mut self,
        cx: &StageCx<'_>,
        facts: &mut EvalFacts,
        fuel: &mut Fuel,
    ) -> Result<(), Out> {
        let data = self.data;
        if self.unscanned.disqualifies()
            || !data
                .iter()
                .any(|d| d.primary && d.sim.as_ref().is_some_and(|x| !x.singletons.is_empty()))
        {
            return Ok(());
        }
        let p = self.program;
        let rules = self.rules;
        // The array fields a frozen object may hold: those of the candidates' classes and
        // their program superclasses.
        let mut relevant: HashSet<FieldId> = HashSet::new();
        let classes: BTreeSet<TypeId> = data
            .iter()
            .filter_map(|d| d.sim.as_ref())
            .flat_map(|x| x.singletons.iter().map(|c| c.class))
            .collect();
        for class in classes {
            for t in std::iter::once(class).chain(p.superclass_chain(class).take(HIERARCHY_LIMIT)) {
                let Some(tc) = p.class(t) else { continue };
                charge(fuel, 1 + tc.fields.len() as u64)?;
                for fd in tc.fields.iter().filter(|fd| !fd.is_static) {
                    if FieldInfo::of(p, t, fd).desc.starts_with('[') {
                        relevant.insert(fd.id);
                    }
                }
            }
        }
        let co = self.construction_only(&relevant, fuel)?;
        // Contents written or leaked outside a construction-only method on its own `this`.
        let mut mutable: HashSet<FieldId> = HashSet::new();
        for d in data {
            for ms in &d.methods {
                charge(fuel, ms.escape.escapes.len() as u64)?;
                for &(f, from_this) in &ms.escape.escapes {
                    if relevant.contains(&f) && !(from_this && co.contains(&ms.id)) {
                        mutable.insert(f);
                    }
                }
            }
        }
        // The candidates' statics: their untrusted stores and helper stores.
        let cand_fields: HashSet<FieldId> = data
            .iter()
            .filter_map(|d| d.sim.as_ref())
            .flat_map(|x| x.singletons.iter().map(|c| c.field))
            .collect();
        let mut sites: HashMap<FieldId, BTreeSet<(MethodId, dexrs_model::CodeUnit)>> =
            HashMap::new();
        let mut helper_written: HashSet<FieldId> = HashSet::new();
        for d in data {
            for ms in &d.methods {
                charge(fuel, (ms.untrusted.len() + ms.helper_writes.len()) as u64)?;
                for &(f, at) in &ms.untrusted {
                    if cand_fields.contains(&f) {
                        sites.entry(f).or_default().insert((ms.id, at));
                    }
                }
                for f in &ms.helper_writes {
                    if cand_fields.contains(f) {
                        helper_written.insert(*f);
                    }
                }
            }
        }
        let share = fuel.remaining() / 2;
        let mut cfuel = Fuel::new(share);
        let mut frozen: Vec<Frozen> = Vec::new();
        'classes: for d in data.iter().filter(|d| d.primary) {
            let (Some(sim), Some(clinit)) = (&d.sim, d.clinit) else {
                continue;
            };
            if sim.singletons.is_empty() {
                continue;
            }
            let Some(cd) = p.get_class_by_id(d.class) else {
                continue;
            };
            // The class's own statics that may hold what the simulation did not see: a read
            // of one makes every value settling at or after it stale (§4.5). A candidate's
            // static whose only untrusted store is its own `sput` is not one of them.
            let only_own = |f: FieldId| {
                sim.singletons.iter().any(|c| {
                    c.field == f
                        && sites.get(&f).is_none_or(|ss| {
                            ss.iter().all(|&(m, at)| m == clinit && at == c.sput_at)
                        })
                })
            };
            let mut untrusted_own: HashSet<FieldId> = HashSet::new();
            for fd in cd.fields.iter().filter(|fd| fd.is_static) {
                charge(fuel, 1)?;
                let info = FieldInfo::of(p, cd.ty, fd);
                let stored = self.untrusted.contains(&fd.id) && !only_own(fd.id);
                if stored
                    || helper_written.contains(&fd.id)
                    || self.written_elsewhere(&info, rules, fuel)?
                {
                    untrusted_own.insert(fd.id);
                }
            }
            let mut stale_from = sim
                .reads
                .iter()
                .filter(|(f, _)| untrusted_own.contains(f))
                .map(|(_, k)| *k)
                .min();
            if let Some(k) = sim.reads_all {
                if !untrusted_own.is_empty() {
                    stale_from = Some(stale_from.map_or(k, |x| x.min(k)));
                }
            }
            for cand in &sim.singletons {
                charge(fuel, 1)?;
                if untrusted_own.contains(&cand.field) || stale_from.is_some_and(|k| cand.pos >= k)
                {
                    continue;
                }
                if !self.freezable(cand.class) {
                    continue;
                }
                let ecx = crate::eval::EvalCx {
                    program: p,
                    facts,
                    opts: self.opts,
                    lift: cx.lift,
                };
                let built = super::singleton::construct(ecx, clinit, cand, &mut cfuel);
                if cfuel.is_exhausted() {
                    break 'classes;
                }
                let Some(built) = built else {
                    continue;
                };
                let built: HashMap<FieldId, Option<WireValue>> = built.into_iter().collect();
                // Every instance field of the object's class and its program superclasses.
                let mut fields = Vec::new();
                let mut chain = vec![cand.class];
                chain.extend(
                    p.superclass_chain(cand.class)
                        .take(HIERARCHY_LIMIT)
                        .filter(|t| p.class(*t).is_some()),
                );
                for t in chain {
                    let Some(tc) = p.class(t) else { continue };
                    for fd in tc.fields.iter().filter(|fd| !fd.is_static) {
                        charge(fuel, 1)?;
                        let info = FieldInfo::of(p, t, fd);
                        let value = match built.get(&fd.id) {
                            Some(Some(w)) => w.clone(),
                            Some(None) => continue,
                            None => super::sim::default_of(info.desc),
                        };
                        if self.untrusted.contains(&fd.id) {
                            continue;
                        }
                        if self.written_elsewhere(&info, rules, fuel)? {
                            continue;
                        }
                        let holds_array = matches!(value, WireValue::Array(_));
                        // One unit per element and code unit: the walks below and the record.
                        charge(fuel, crate::value::wire_units(&value) as u64)?;
                        // The write and leak conditions follow an array only through a
                        // field of array type, and into its elements only while they are
                        // arrays by that type: an array held where the declared type does
                        // not cover it (an `Object` field, an `int[]` in an `Object[]`) may
                        // be written through a cast that nothing traces.
                        if array_depth(&value) > array_dims(info.desc) {
                            continue;
                        }
                        if holds_array
                            && (mutable.contains(&fd.id) || self.obtained(&info, rules, fuel)?)
                        {
                            continue;
                        }
                        fields.push((fd.id, value));
                    }
                }
                frozen.push((cand.field, cd.ty, cand.class, fields));
            }
        }
        charge(fuel, share - cfuel.remaining())?;
        // An array field two frozen objects hold is readable in neither.
        let mut arrays: HashMap<FieldId, u32> = HashMap::new();
        for (_, _, _, fields) in &frozen {
            for (f, v) in fields {
                if matches!(v, WireValue::Array(_)) {
                    *arrays.entry(*f).or_insert(0) += 1;
                }
            }
        }
        for (field, decl, class, mut fields) in frozen {
            fields.retain(|(f, v)| {
                !matches!(v, WireValue::Array(_)) || arrays.get(f).copied() == Some(1)
            });
            facts.insert_singleton(field, decl, class, fields);
        }
        Ok(())
    }

    /// Whether the object's class may be frozen: a program class of a primary entry that is
    /// neither abstract nor an interface (the evaluator's `new-instance` decides the rest).
    fn freezable(&self, class: TypeId) -> bool {
        let p = self.program;
        p.class(class).is_some_and(|c| {
            p.role(c.dex) == Role::Primary && !c.is_abstract() && !c.is_interface()
        })
    }
}
