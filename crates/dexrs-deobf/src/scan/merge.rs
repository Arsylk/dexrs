//! The merge of the class scans into the facts (`docs/DEOBF.md` §4.1 to §4.7, §10.4, §10.5,
//! §10.7, §12.3), once, in `ClassId` order.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use dexrs_ir::Fuel;
use dexrs_model::{ClassDef, FieldId, MethodId, Program, Role, StringId, Subtype, TypeId};
use dexrs_plugin::{ClassScan, StageCx, WireArray, WireValue};

use super::graph::{Chain, Graph, HIERARCHY_LIMIT, Supers, Supertypes};
use super::purity::Purity;
use super::worlds::{FieldInfo, Out, Reflective, World};
use super::{
    ClassData, ClinitOrderRefusal, CtorScan, Denote, DuringEnlargement, Establish, SuperCall,
    UnresolvedWrite, UnscannedReason,
};
use crate::facts::{ClassFacts, EvalFacts, TrustCounts, TrustRule};
use crate::options::DeobfOptions;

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
    one: HashSet<TypeId>,
    sub: HashSet<TypeId>,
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
            handle_fields: HashSet::new(),
            stored: HashSet::new(),
            const_classes: HashSet::new(),
            const_strings: HashSet::new(),
            computed_names: false,
            callers: HashMap::new(),
            scans: HashMap::new(),
        };
        m.globals(facts, fuel)?;
        m.worlds(fuel)?;
        m.report_poison(facts, fuel)?;
        let mut graph = Graph::new(program, data, fuel).ok_or(Out)?;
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
            let cv = m.static_values(d, cd, &mut graph, run_rules, fuel)?;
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
                    let v = m.static_values(d, cd, &mut graph, rules, fuel)?;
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
            // during(D) is read for a recorded static (§4.6 rule 2) and for a frozen
            // singleton (§10.6), so it is computed for a class with a candidate too.
            let singleton = d.sim.as_ref().is_some_and(|x| !x.singletons.is_empty());
            if !cv.values.is_empty() || singleton {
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
    fn globals(&mut self, facts: &mut EvalFacts, fuel: &mut Fuel) -> Result<(), Out> {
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
                charge(
                    fuel,
                    (ms.untrusted.len()
                        + ms.helper_writes.len()
                        + ms.helper_array_bad.len()
                        + ms.array_bad.len()
                        + ms.handle_fields.len()
                        + ms.const_classes.len()
                        + ms.const_strings.len()
                        + ms.static_calls.len()
                        + ms.direct.len()
                        + ms.edges.len()) as u64,
                )?;
                for &(f, _) in &ms.untrusted {
                    self.untrusted.insert(f);
                    self.stored.insert(f);
                }
                self.stored.extend(ms.helper_writes.iter().copied());
                helper_written.extend(ms.helper_writes.iter().copied());
                self.array_bad.extend(ms.array_bad.iter().copied());
                self.handle_fields.extend(ms.handle_fields.iter().copied());
                self.const_classes.extend(ms.const_classes.iter().copied());
                self.const_strings.extend(ms.const_strings.iter().copied());
                self.computed_names |= ms.computed_names;
                if ms.loader {
                    facts.insert_loader_method(ms.id);
                }
                for &c in ms.static_calls.iter().chain(&ms.direct) {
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
        if self.untrusted.contains(&info.id) || self.handle_fields.contains(&info.id) {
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
        reason = "the rules of §4.4 to §4.6 for one class, kept together, in the merge's short names"
    )]
    fn static_values(
        &mut self,
        d: &ClassData,
        cd: &ClassDef,
        graph: &mut Graph<'_, '_>,
        rules: Rules,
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
        // §4.6's in-<clinit> reads: before the first point the stale-region rule drops
        // values from, of statics with no untrusted write whose arrays pass §4.4.
        if let Some(sim) = &d.sim {
            if !self.unscanned.disqualifies() && !sim.clinit_reads.is_empty() {
                let clean = |f: &FieldId| {
                    !is_untrusted(f)
                        && !sim.tainted.contains(f)
                        && !self.array_bad.contains(f)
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
