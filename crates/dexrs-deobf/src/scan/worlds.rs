//! The program's reflective writes and lookups resolved for the merge (`docs/DEOBF.md` §4.3,
//! §4.4, §4.1's fifth assumption): the holders (statics that hold a `Field`, offset,
//! updater or `VarHandle`) whose every store is in their class's `<clinit>` prefix, and,
//! with them resolved, the fields each write and lookup may reach.
//!
//! A *world* is that resolution under one setting of rule (a) of `trust-statics`: with the
//! rule applied (strict), a write whose target does not resolve to one field writes the
//! static fields of its set too; set aside (trusting), it writes only instance fields. The
//! holders are the greatest set of candidates that no write reaches when the writes are
//! resolved through that set ([`World::build`] says why that is sound).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use dexrs_ir::Fuel;
use dexrs_model::{AccessFlags, CodeUnit, FieldId, MethodId, Program, StringId, TypeId};

use super::graph::{Supers, Supertypes};
use super::refl::{Filter, Sort, Statics, Target};
use super::{ClassData, Denote, Lookup, Write};
use crate::facts::WriteKind;

/// The fuel ran out.
pub(crate) struct Out;

fn charge(fuel: &mut Fuel, n: u64) -> Result<(), Out> {
    fuel.consume(n).map_err(|_| Out)
}

/// How deep a holder's resolution follows other holders (an offset of a `Field` held in a
/// static).
const HOLDER_DEPTH: usize = 4;

/// The class and field part of a [`Target::Set`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct SetKey {
    pub classes: Denote,
    pub inherited: bool,
    pub name: Option<StringId>,
    pub statics: Statics,
    pub instances: bool,
}

/// What resolved writes or lookups reach: exact fields and field sets with their filters.
#[derive(Debug, Default)]
pub(crate) struct Coverage {
    exact: HashSet<FieldId>,
    sets: Vec<(SetKey, Filter)>,
    index: HashMap<(SetKey, Filter), usize>,
    /// The sets by the classes they include, once [`finish`](Self::finish) built it.
    by_class: Option<SetIndex>,
}

/// The sets of a [`Coverage`] by the classes they include, so that the sets of one class
/// are found from its supertypes instead of by testing every set (each list in increasing
/// set order).
#[derive(Debug, Default)]
struct SetIndex {
    /// The sets that include every class: [`Denote::All`], and an inherited set whose
    /// root's supertypes are not all known.
    every: Vec<usize>,
    /// [`Denote::One`] sets, by their class.
    one: HashMap<TypeId, Vec<usize>>,
    /// [`Denote::Sub`] sets, by their root.
    sub: HashMap<TypeId, Vec<usize>>,
    /// Every [`Denote::Sub`] set (for a class whose supertypes are not all known).
    sub_all: Vec<usize>,
    /// Inherited sets, by every supertype of their root (the root included).
    up: HashMap<TypeId, Vec<usize>>,
    /// The static-offset sets ([`Statics::IfOffsets`]).
    offsets: Vec<usize>,
}

impl Coverage {
    /// Adds a resolved target; the index of its set, for a set.
    fn add(&mut self, t: &Target, filter: Filter) -> Option<usize> {
        match *t {
            Target::Exact(f) => {
                self.exact.insert(f);
                None
            }
            Target::Set {
                classes,
                inherited,
                name,
                statics,
                instances,
            } => {
                if classes == Denote::Nothing {
                    return None;
                }
                let key = SetKey {
                    classes,
                    inherited,
                    name,
                    statics,
                    instances,
                };
                let n = self.sets.len();
                Some(*self.index.entry((key, filter)).or_insert_with(|| {
                    self.sets.push((key, filter));
                    // A set added after the index was built is not in it.
                    self.by_class = None;
                    n
                }))
            }
            Target::Nothing | Target::Holder(..) => None,
        }
    }

    /// Whether field `f` is reached exactly.
    pub(crate) fn exact(&self, f: FieldId) -> bool {
        self.exact.contains(&f)
    }

    /// The field sets.
    pub(crate) fn sets(&self) -> &[(SetKey, Filter)] {
        &self.sets
    }
}

/// What a field check needs of a field.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FieldInfo<'p> {
    pub id: FieldId,
    pub class: TypeId,
    pub is_static: bool,
    pub desc: &'p str,
    pub access: AccessFlags,
    pub name: Option<StringId>,
}

impl<'p> FieldInfo<'p> {
    /// The field `fd` of class `class`.
    pub(crate) fn of(program: &'p Program<'_>, class: TypeId, fd: &dexrs_model::FieldDef) -> Self {
        let s = program.symbols();
        let sym = s.get_field(fd.id);
        Self {
            id: fd.id,
            class,
            is_static: fd.is_static,
            desc: sym.map_or("", |f| s.type_desc(f.ty)),
            access: fd.access,
            name: sym.map(|f| f.name),
        }
    }
}

/// Whether class `class` is among the classes of `key` (and their supertypes when
/// inherited).
pub(crate) fn class_in(
    program: &Program<'_>,
    supers: &mut Supers,
    key: &SetKey,
    class: TypeId,
    fuel: &mut Fuel,
) -> Result<bool, Out> {
    let up = |supers: &mut Supers, of: TypeId, fuel: &mut Fuel, t: TypeId| -> Result<bool, Out> {
        Ok(match supers.of(program, of, fuel).ok_or(Out)? {
            // The supertypes are sorted (`walk_supers` collects them from a `BTreeSet`).
            Supertypes::Known(sup) => sup.binary_search(&t).is_ok(),
            Supertypes::Unknown => true,
        })
    };
    Ok(match key.classes {
        Denote::All => true,
        Denote::Nothing => false,
        Denote::One(t) => t == class || (key.inherited && up(supers, t, fuel, class)?),
        Denote::Sub(t) => {
            up(supers, class, fuel, t)? || (key.inherited && up(supers, t, fuel, class)?)
        }
    })
}

/// Whether a field whose class is among `key`'s classes is reached by `key` with `filter`,
/// static fields counting only when `statics_on` (rule (a) applied).
fn field_in(
    key: &SetKey,
    filter: Filter,
    f: &FieldInfo<'_>,
    statics_on: bool,
    offsets: bool,
) -> bool {
    let kind_ok = if f.is_static {
        statics_on
            && match key.statics {
                Statics::No => false,
                Statics::Yes => true,
                Statics::IfOffsets => offsets,
            }
    } else {
        key.instances
    };
    kind_ok
        && key.name.is_none_or(|n| f.name == Some(n))
        && filter.width.admits(f.desc)
        && (!filter.volatile_only || f.access.is_volatile())
        && (!filter.non_final || !f.access.is_final())
}

impl Coverage {
    /// Indexes the sets by the classes they include (see [`class_sets`](Self::class_sets)):
    /// one step per set, and one per supertype of an inherited set's root.
    pub(crate) fn finish(
        &mut self,
        program: &Program<'_>,
        supers: &mut Supers,
        fuel: &mut Fuel,
    ) -> Result<(), Out> {
        let mut ix = SetIndex::default();
        for (k, (key, _)) in self.sets.iter().enumerate() {
            charge(fuel, 1)?;
            if key.statics == Statics::IfOffsets {
                ix.offsets.push(k);
            }
            let root = match key.classes {
                Denote::All => {
                    ix.every.push(k);
                    continue;
                }
                Denote::Nothing => continue,
                Denote::One(t) => {
                    ix.one.entry(t).or_default().push(k);
                    t
                }
                Denote::Sub(t) => {
                    ix.sub.entry(t).or_default().push(k);
                    ix.sub_all.push(k);
                    t
                }
            };
            if !key.inherited {
                continue;
            }
            match supers.of(program, root, fuel).ok_or(Out)? {
                Supertypes::Known(sup) => {
                    charge(fuel, sup.len() as u64)?;
                    for &u in sup {
                        ix.up.entry(u).or_default().push(k);
                    }
                }
                Supertypes::Unknown => ix.every.push(k),
            }
        }
        self.by_class = Some(ix);
        Ok(())
    }

    /// The indices, in increasing order, of the sets whose classes include class `class`
    /// (computed once per class), and, when the program names `staticFieldOffset`
    /// (`offsets`), the static-offset sets, which then reach every class's statics (§4.3).
    /// Without `offsets` a static-offset set reaches only instance fields of its classes, so
    /// it is listed only for them, like any other set.
    pub(crate) fn class_sets(
        &self,
        program: &Program<'_>,
        supers: &mut Supers,
        class: TypeId,
        offsets: bool,
        fuel: &mut Fuel,
    ) -> Result<Vec<usize>, Out> {
        let Some(ix) = &self.by_class else {
            // Not indexed: every set tested.
            let mut out = Vec::new();
            for (k, (key, _)) in self.sets.iter().enumerate() {
                charge(fuel, 1)?;
                if (offsets && key.statics == Statics::IfOffsets)
                    || class_in(program, supers, key, class, fuel)?
                {
                    out.push(k);
                }
            }
            return Ok(out);
        };
        let mut out: Vec<usize> = Vec::new();
        let mut take = |list: Option<&Vec<usize>>, fuel: &mut Fuel| -> Result<(), Out> {
            if let Some(list) = list {
                charge(fuel, list.len() as u64)?;
                out.extend_from_slice(list);
            }
            Ok(())
        };
        charge(fuel, 1)?;
        take(Some(&ix.every), fuel)?;
        take(ix.one.get(&class), fuel)?;
        take(ix.up.get(&class), fuel)?;
        if offsets {
            take(Some(&ix.offsets), fuel)?;
        }
        if !ix.sub.is_empty() {
            match supers.of(program, class, fuel).ok_or(Out)? {
                Supertypes::Known(sup) => {
                    charge(fuel, sup.len() as u64)?;
                    for u in sup {
                        take(ix.sub.get(u), fuel)?;
                    }
                }
                Supertypes::Unknown => take(Some(&ix.sub_all), fuel)?,
            }
        }
        out.sort_unstable();
        out.dedup();
        Ok(out)
    }

    /// Whether field `f` is reached, given the indices [`class_sets`](Self::class_sets) gave
    /// for its class.
    #[allow(
        clippy::too_many_arguments,
        reason = "the field, its class's sets, the rule and the bounds"
    )]
    pub(crate) fn reaches(
        &self,
        program: &Program<'_>,
        supers: &mut Supers,
        f: &FieldInfo<'_>,
        class_sets: &[usize],
        statics_on: bool,
        offsets: bool,
        fuel: &mut Fuel,
    ) -> Result<bool, Out> {
        if self.exact.contains(&f.id) {
            return Ok(true);
        }
        for &k in class_sets {
            charge(fuel, 1)?;
            let Some((key, filter)) = self.sets.get(k) else {
                continue;
            };
            if !field_in(key, *filter, f, statics_on, offsets) {
                continue;
            }
            // A static-offset set reaches every class's statics; its instance fields only
            // within its classes.
            if key.statics == Statics::IfOffsets
                && !f.is_static
                && !class_in(program, supers, key, f.class, fuel)?
            {
                continue;
            }
            return Ok(true);
        }
        Ok(false)
    }

    /// Whether field `f` is reached (the class test made here).
    pub(crate) fn reaches_field(
        &self,
        program: &Program<'_>,
        supers: &mut Supers,
        f: &FieldInfo<'_>,
        statics_on: bool,
        offsets: bool,
        fuel: &mut Fuel,
    ) -> Result<bool, Out> {
        if self.exact.contains(&f.id) {
            return Ok(true);
        }
        let sets = self.class_sets(program, supers, f.class, offsets, fuel)?;
        self.reaches(program, supers, f, &sets, statics_on, offsets, fuel)
    }
}

/// The program's reflective writes, lookups and holder stores, gathered once.
#[derive(Debug, Default)]
pub(crate) struct Reflective {
    /// Every write, with its method and code unit.
    pub writes: Vec<(MethodId, CodeUnit, Write)>,
    /// Every lookup, without duplicates.
    pub lookups: Vec<Lookup>,
    /// The values the `<clinit>` prefix stores of the holder candidates put there.
    pub holder_values: HashMap<FieldId, Vec<(Sort, Target)>>,
    /// The candidates with a store the scan does not recognise as a handle.
    pub holder_bad: HashSet<FieldId>,
    /// The candidates' stores in their `<clinit>` prefix: method and code unit.
    pub holder_sites: HashMap<FieldId, HashSet<(MethodId, CodeUnit)>>,
    /// Whether the program names `staticFieldOffset` or `staticFieldBase`.
    pub static_offsets: bool,
}

impl Reflective {
    /// Gathers the writes, lookups and holder stores of the scans.
    pub(crate) fn gather(data: &[ClassData], fuel: &mut Fuel) -> Result<Self, Out> {
        let mut out = Self::default();
        let mut lookups: HashSet<Lookup> = HashSet::new();
        let mut seen: HashSet<(FieldId, (Sort, Target))> = HashSet::new();
        for d in data {
            for ms in &d.methods {
                charge(
                    fuel,
                    1 + (ms.poison.len() + ms.lookups.len() + ms.holder_stores.len()) as u64,
                )?;
                out.static_offsets |= ms.static_offsets;
                for (at, w) in &ms.poison {
                    out.writes.push((ms.id, *at, w.clone()));
                }
                lookups.extend(ms.lookups.iter().cloned());
                for (f, at, stored) in &ms.holder_stores {
                    out.holder_sites.entry(*f).or_default().insert((ms.id, *at));
                    match stored {
                        // Each distinct value once, in the order first stored.
                        Some(v) => {
                            if seen.insert((*f, v.clone())) {
                                out.holder_values.entry(*f).or_default().push(v.clone());
                            }
                        }
                        None => {
                            out.holder_bad.insert(*f);
                        }
                    }
                }
            }
        }
        let mut lookups: Vec<Lookup> = lookups.into_iter().collect();
        lookups.sort();
        out.lookups = lookups;
        // Only statics with a recognised store are candidates.
        out.holder_values.retain(|f, _| !out.holder_bad.contains(f));
        Ok(out)
    }
}

/// The resolution under one setting of rule (a): the holders, and through them what the
/// writes and lookups reach.
#[derive(Debug)]
pub(crate) struct World {
    /// What the writes reach.
    pub writes: Coverage,
    /// What the lookups reach.
    pub lookups: Coverage,
    /// The writes that do not resolve to one field: method, code unit, kind, and the
    /// indices of their sets in [`writes`](Self::writes).
    pub unresolved: Vec<(MethodId, CodeUnit, WriteKind, Vec<usize>)>,
}

/// The most distinct leaves one holder resolves to; past it the holder stands for the
/// write's fallback, as a holder too deep does.
const LEAF_LIMIT: usize = 256;

/// What a holder resolves to at one depth: the targets in the order a depth-first walk of
/// its stores first reaches them, each once, `None` standing for the write's fallback (a
/// holder not among the set, of another sort, too deep or with too many leaves).
type Leaves = Vec<Option<Target>>;

/// The leaves of the holders of one holder set, each holder's computed once per depth and
/// independent of the write (whose fallback `None` stands for).
struct LeafCache<'h> {
    holders: &'h HashMap<FieldId, Vec<(Sort, Target)>>,
    memo: HashMap<(FieldId, Sort, usize), Rc<Leaves>>,
}

impl<'h> LeafCache<'h> {
    fn new(holders: &'h HashMap<FieldId, Vec<(Sort, Target)>>) -> Self {
        Self {
            holders,
            memo: HashMap::new(),
        }
    }

    /// The leaves of holder `f` read as a handle of sort `sort` at depth `depth`: one unit
    /// of fuel per store examined and per leaf taken from a nested holder.
    fn holder(
        &mut self,
        f: FieldId,
        sort: Sort,
        depth: usize,
        fuel: &mut Fuel,
    ) -> Result<Rc<Leaves>, Out> {
        if let Some(l) = self.memo.get(&(f, sort, depth)) {
            return Ok(Rc::clone(l));
        }
        let holders = self.holders;
        let mut out: Leaves = Vec::new();
        let mut seen: HashSet<Option<Target>> = HashSet::new();
        let mut push = |x: Option<Target>, out: &mut Leaves| {
            if seen.insert(x.clone()) {
                out.push(x);
            }
        };
        match holders.get(&f) {
            Some(values) if depth < HOLDER_DEPTH => {
                for (s, t) in values {
                    charge(fuel, 1)?;
                    if *s != sort {
                        push(None, &mut out);
                    } else if let Target::Holder(g, gs) = t {
                        let nested = self.holder(*g, *gs, depth + 1, fuel)?;
                        charge(fuel, nested.len() as u64)?;
                        for x in nested.iter() {
                            push(x.clone(), &mut out);
                        }
                    } else {
                        push(Some(t.clone()), &mut out);
                    }
                    if out.len() > LEAF_LIMIT {
                        out = vec![None];
                        break;
                    }
                }
            }
            _ => push(None, &mut out),
        }
        let out = Rc::new(out);
        self.memo.insert((f, sort, depth), Rc::clone(&out));
        Ok(out)
    }

    /// Adds what `target` resolves to through the holders (`fallback` for a holder it cannot
    /// resolve) to `cov` with `filter`, one unit of fuel per leaf; the indices of the sets it
    /// added go to `sets` when given.
    fn add_to(
        &mut self,
        cov: &mut Coverage,
        target: &Target,
        fallback: &Target,
        filter: Filter,
        mut sets: Option<&mut Vec<usize>>,
        fuel: &mut Fuel,
    ) -> Result<(), Out> {
        let mut add = |t: &Target, sets: &mut Option<&mut Vec<usize>>| {
            if let (Some(k), Some(sets)) = (cov.add(t, filter), sets.as_deref_mut()) {
                sets.push(k);
            }
        };
        match target {
            Target::Holder(f, sort) => {
                let leaves = self.holder(*f, *sort, 0, fuel)?;
                charge(fuel, leaves.len() as u64)?;
                for x in leaves.iter() {
                    add(x.as_ref().unwrap_or(fallback), &mut sets);
                }
            }
            t => add(t, &mut sets),
        }
        Ok(())
    }
}

/// The most rounds the holder set is refined in.
const ROUNDS: usize = 64;

impl World {
    /// What the writes reach, resolved through `holders`, indexed.
    fn write_coverage(
        program: &Program<'_>,
        refl: &Reflective,
        holders: &HashMap<FieldId, Vec<(Sort, Target)>>,
        supers: &mut Supers,
        fuel: &mut Fuel,
    ) -> Result<Coverage, Out> {
        let mut cov = Coverage::default();
        let mut cache = LeafCache::new(holders);
        for (_, _, w) in &refl.writes {
            charge(fuel, 1)?;
            cache.add_to(&mut cov, &w.target, &w.fallback, w.filter, None, fuel)?;
        }
        cov.finish(program, supers, fuel)?;
        Ok(cov)
    }

    /// Resolves the program's writes and lookups under rule (a) applied (`strict_writes`)
    /// or not. `not_holder` holds the candidates that fail the structural checks (a store
    /// outside the `<clinit>` prefix, a class-init helper store, a method-handle field, an
    /// unscanned method in the program).
    pub(crate) fn build(
        program: &Program<'_>,
        refl: &Reflective,
        strict_writes: bool,
        not_holder: &HashSet<FieldId>,
        supers: &mut Supers,
        fuel: &mut Fuel,
    ) -> Result<Self, Out> {
        // The holders: the greatest set of candidates no write reaches when the writes are
        // resolved through that set. It is sound by induction over the run: the first write
        // to give a holder of the set a value its <clinit> store did not would have had its
        // target computed while every holder of the set still held its stored value, so it
        // is resolved through the set, and the set says it reaches no holder of it. Each
        // round drops at least one candidate; past ROUNDS the candidates no write reaches
        // with every holder unresolved are kept (sound, as any resolution reaches less).
        let mut infos: Vec<(FieldId, FieldInfo<'_>)> = Vec::new();
        let mut candidates: Vec<&FieldId> = refl.holder_values.keys().collect();
        candidates.sort_unstable();
        for &f in candidates {
            charge(fuel, 1)?;
            if not_holder.contains(&f) {
                continue;
            }
            let Some((cd, k)) = program.field_def(f) else {
                continue;
            };
            let Some(fd) = cd.fields.get(k) else { continue };
            if fd.is_static {
                infos.push((f, FieldInfo::of(program, cd.ty, fd)));
            }
        }
        let mut ok: Vec<(FieldId, FieldInfo<'_>)> = infos.clone();
        let mut converged = false;
        for _ in 0..ROUNDS {
            let holders: HashMap<FieldId, Vec<(Sort, Target)>> = ok
                .iter()
                .filter_map(|(f, _)| refl.holder_values.get(f).map(|v| (*f, v.clone())))
                .collect();
            let cov = Self::write_coverage(program, refl, &holders, supers, fuel)?;
            let before = ok.len();
            let mut kept = Vec::with_capacity(before);
            for (f, info) in ok {
                if !cov.reaches_field(
                    program,
                    supers,
                    &info,
                    strict_writes,
                    refl.static_offsets,
                    fuel,
                )? {
                    kept.push((f, info));
                }
            }
            ok = kept;
            if ok.len() == before {
                converged = true;
                break;
            }
        }
        if !converged {
            let none = HashMap::new();
            let worst = Self::write_coverage(program, refl, &none, supers, fuel)?;
            let mut kept = Vec::new();
            for (f, info) in infos {
                if !worst.reaches_field(
                    program,
                    supers,
                    &info,
                    strict_writes,
                    refl.static_offsets,
                    fuel,
                )? {
                    kept.push((f, info));
                }
            }
            ok = kept;
        }
        let holders: HashMap<FieldId, Vec<(Sort, Target)>> = ok
            .iter()
            .filter_map(|(f, _)| refl.holder_values.get(f).map(|v| (*f, v.clone())))
            .collect();
        let mut cache = LeafCache::new(&holders);
        let mut writes = Coverage::default();
        let mut unresolved = Vec::new();
        for (m, at, w) in &refl.writes {
            charge(fuel, 1)?;
            let mut sets = Vec::new();
            cache.add_to(
                &mut writes,
                &w.target,
                &w.fallback,
                w.filter,
                Some(&mut sets),
                fuel,
            )?;
            if !sets.is_empty() {
                sets.sort_unstable();
                sets.dedup();
                unresolved.push((*m, *at, w.kind, sets));
            }
        }
        let mut lookups = Coverage::default();
        for l in &refl.lookups {
            charge(fuel, 1)?;
            cache.add_to(
                &mut lookups,
                &l.target,
                &l.fallback,
                Filter::ANY,
                None,
                fuel,
            )?;
        }
        writes.finish(program, supers, fuel)?;
        lookups.finish(program, supers, fuel)?;
        Ok(Self {
            writes,
            lookups,
            unresolved,
        })
    }
}
