//! The reverse-reference index: every instruction that names a string,
//! type, field, method, prototype, call site or method handle, filed under
//! what it names.
//!
//! [`Program::build_xrefs`] decodes the code items of every class
//! definition in parallel with `dexrs-insn`, each distinct item twice
//! whatever the number of methods sharing it: once to count its sites and
//! once to store them. Shadowed definitions of a class (see
//! [`Program::shadowed`]) are swept too, so the index covers all the code
//! the entries hold; a [`Site`] names the entry its code is in. The sites of
//! a code item shared by several methods are recorded once per method,
//! without decoding the item again, and those of a method listed several
//! times with the same code item once.
//!
//! The work is bounded by the input, whatever it holds. A code item that
//! starts inside the instructions of the one before it in its entry is not
//! decoded, so the instructions decoded never outnumber the entry's code
//! units. A class definition whose sites would pass [`MAX_SITES`] for the
//! program, or the number of bytes of its entry for the entry, is left out
//! and the definitions after it are still indexed.
//!
//! Storage is compressed sparse rows: one array of sites grouped by what
//! they reference, with one offset per key, so a query is two array
//! lookups and no hashing. Within a key, sites are in load order of their
//! class definitions, then in the order of the methods in the class data,
//! then by code unit, whatever the number of threads.
//!
//! The targets of method handles are filed too, apart from the instruction
//! operands: a `const-method-handle` instruction, and an `invoke-custom`
//! instruction for its call site's bootstrap handle and every method handle
//! among its extra arguments, are also filed under the method or field the
//! handle names ([`Program::handle_refs_to_method`],
//! [`Program::handle_refs_to_field`]). They count against [`MAX_SITES`] but
//! not in [`XrefStats::sites`]. Each distinct `call_site_item` is decoded
//! once, however many call sites share it, and the items of an entry
//! together at most one value per byte of the entry
//! ([`Anomaly::CallSiteTargetsTruncated`] past that); the sites of a code
//! item are counted in one step per instruction, however many handle
//! targets its call sites have, before the per-entry limit decides whether
//! its definition is stored.

use rayon::prelude::*;

use dexrs_format::{
    CallSiteIdx, Dex, EncodedValue, FieldIdx, MethodHandleIdx, MethodHandleTarget, MethodIdx,
    Offset, ProtoIdx, StringIdx, TypeIdx,
};
use dexrs_insn::{CodeUnit, Insns, Opcode, RefKind};

use crate::ids::{DexId, FieldId, MethodId, ProtoId, StringId, TypeId};
use crate::program::{Anomaly, CodeError, DexMap, Program};
use crate::resolve::InvokeKind;

/// The most sites the index holds, a bound on its memory: 2^24 sites of 12
/// bytes are 192 MiB, and building the index holds at most as much again.
/// The 10-entry application of `docs/MODEL.md` §7 has 3.5 million; only
/// input that shares code items between very many methods comes near it,
/// and then the class definitions that would pass it are left out
/// ([`Anomaly::XrefsTruncated`]).
pub const MAX_SITES: u64 = 1 << 24;

/// One instruction that references a symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Site {
    /// The method whose code holds the instruction.
    pub method: MethodId,
    /// The instruction's position in that code.
    pub at: CodeUnit,
    /// The instruction's opcode: it tells reads from writes and the invoke
    /// kind.
    pub op: Opcode,
    /// The entry whose code holds the instruction. It is the entry of the
    /// method's winning class definition unless the code is that of a
    /// shadowed definition.
    pub dex: DexId,
}

impl Site {
    /// The invoke kind, for a site of an invoke instruction.
    #[must_use]
    pub const fn invoke_kind(&self) -> Option<InvokeKind> {
        InvokeKind::of(self.op)
    }

    /// Whether the site reads a field (`iget*`, `sget*`).
    #[must_use]
    pub const fn is_read(&self) -> bool {
        matches!(self.op.byte(), 0x52..=0x58 | 0x60..=0x66) && !self.op.is_payload()
    }

    /// Whether the site writes a field (`iput*`, `sput*`).
    #[must_use]
    pub const fn is_write(&self) -> bool {
        matches!(self.op.byte(), 0x59..=0x5f | 0x67..=0x6d)
    }
}

/// What [`Program::build_xrefs`] swept and recorded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct XrefStats {
    /// Class definitions indexed, winning and shadowed.
    pub definitions: u64,
    /// Class definitions left out because their sites would have passed a
    /// limit of the index (see [`Anomaly::XrefsTruncated`]).
    pub skipped_definitions: u64,
    /// Method listings with code, each listing counted.
    pub methods_with_code: u64,
    /// Distinct code items.
    pub code_items: u64,
    /// Instructions of the indexed code, payloads excluded, counted once per
    /// method and code item like the sites.
    pub instructions: u64,
    /// Sites in the index.
    pub sites: u64,
    /// Sites of invoke instructions with a method operand.
    pub method_sites: u64,
    /// Sites that read a field.
    pub field_reads: u64,
    /// Sites that write a field.
    pub field_writes: u64,
    /// Sites of `const-class`, `check-cast`, `instance-of`, `new-instance`,
    /// `new-array` and `filled-new-array*`.
    pub type_sites: u64,
    /// Sites of `const-string` and `const-string/jumbo`.
    pub string_sites: u64,
    /// Sites of `invoke-polymorphic*` (their prototype operand) and
    /// `const-method-type`.
    pub proto_sites: u64,
    /// Sites of `invoke-custom*`.
    pub call_site_sites: u64,
    /// Sites of `const-method-handle`.
    pub method_handle_sites: u64,
    /// Entries filed under the method or field a method handle names, apart
    /// from [`sites`](Self::sites): one per `const-method-handle`
    /// instruction and one per distinct handle target of an `invoke-custom`
    /// instruction's call site.
    pub handle_target_sites: u64,
    /// Distinct code items that could not be read or decoded to their end,
    /// or that overlap the one before them and were not decoded.
    pub bad_code: u64,
    /// Instructions of distinct code items whose index lies past its table.
    pub bad_references: u64,
    /// Whether a limit of the index left a class definition out.
    pub truncated: bool,
    /// Heap bytes of the index.
    pub index_bytes: u64,
}

/// The layout of the key space: methods, fields, types, strings,
/// prototypes, then the call sites and method handles of each entry, then
/// the methods and the fields again for the targets of method handles.
/// The counts of each kind are the interner's when the index was built, so
/// an id interned later has no key.
#[derive(Clone, Debug, Default)]
struct Keys {
    /// The number of methods, fields, types, strings and prototypes.
    counts: [u32; 5],
    field: u32,
    ty: u32,
    string: u32,
    proto: u32,
    call_site: Box<[(u32, u32)]>,
    method_handle: Box<[(u32, u32)]>,
    handle_method: u32,
    handle_field: u32,
    end: u32,
    /// Per entry: the handle-target key of each method handle, or `NO_KEY`.
    handle_targets: Box<[Box<[u32]>]>,
    /// Per entry: per call site, the range of its handle-target keys in
    /// `site_target_list`, distinct, of its bootstrap handle and the method
    /// handles among its extra arguments. Call sites that share a
    /// `call_site_item` share one range.
    site_targets: Box<[Box<[KeyRange]>]>,
    site_target_list: Box<[Box<[u32]>]>,
}

/// A range of handle-target keys: start and end in an entry's key list.
type KeyRange = (u32, u32);

/// A method handle whose target has no key.
const NO_KEY: u32 = u32::MAX;

/// Adds the method handles among `values` (and the arrays among them) to
/// `out`, each value decoded taking one from `budget`. Returns `false`, with
/// `out` incomplete, when the budget runs out first.
fn handles_in(
    values: dexrs_format::EncodedValues<'_>,
    out: &mut Vec<MethodHandleIdx>,
    budget: &mut u64,
) -> bool {
    for v in values {
        let Some(left) = budget.checked_sub(1) else {
            return false;
        };
        *budget = left;
        match v {
            Ok(EncodedValue::MethodHandle(h)) => out.push(h),
            Ok(EncodedValue::Array(a)) => {
                if !handles_in(a.iter(), out, budget) {
                    return false;
                }
            }
            Ok(_) => {}
            Err(_) => return true,
        }
    }
    true
}

/// The handle-target keys of the call sites of one entry, see
/// [`Keys::site_targets`]: each distinct `call_site_item` decoded once, and
/// all of them together decoding at most one value per byte of the entry.
/// Past that, a call site whose item was not decoded yet gets no keys and
/// the entry gets one [`Anomaly::CallSiteTargetsTruncated`].
fn call_site_targets(
    d: &Dex<'_>,
    dex: DexId,
    targets: &[u32],
) -> (Box<[KeyRange]>, Box<[u32]>, Option<Anomaly>) {
    let n = d.call_site_ids().len();
    let mut ranges = Vec::with_capacity(n as usize);
    let mut keys: Vec<u32> = Vec::new();
    let mut by_item: std::collections::HashMap<u32, KeyRange> = std::collections::HashMap::new();
    let mut budget = d.bytes().len() as u64;
    let mut handles = Vec::new();
    let mut left_out: Option<(CallSiteIdx, u64)> = None;
    for i in 0..n {
        let Ok(id) = d.call_site_id(CallSiteIdx(i)) else {
            ranges.push((0, 0));
            continue;
        };
        if let Some(&range) = by_item.get(&id.call_site_off.0) {
            ranges.push(range);
            continue;
        }
        if let Some((_, count)) = &mut left_out {
            *count += 1;
            ranges.push((0, 0));
            continue;
        }
        handles.clear();
        let mut complete = true;
        if let Ok(site) = d.call_site_at(id.call_site_off) {
            handles.push(site.method_handle);
            complete = handles_in(site.extra_args(), &mut handles, &mut budget);
        }
        if !complete {
            left_out = Some((CallSiteIdx(i), 1));
            ranges.push((0, 0));
            continue;
        }
        let mut own: Vec<u32> = handles
            .iter()
            .filter_map(|h| targets.get(h.0 as usize).copied())
            .filter(|&k| k != NO_KEY)
            .collect();
        own.sort_unstable();
        own.dedup();
        // At most one key per value decoded, so within the entry's size.
        let start = u32::try_from(keys.len()).unwrap_or(u32::MAX);
        keys.extend(own);
        let end = u32::try_from(keys.len()).unwrap_or(u32::MAX);
        by_item.insert(id.call_site_off.0, (start, end));
        ranges.push((start, end));
    }
    let anomaly = left_out.map(
        |(call_site, call_sites)| Anomaly::CallSiteTargetsTruncated {
            dex,
            call_site,
            call_sites,
        },
    );
    (ranges.into_boxed_slice(), keys.into_boxed_slice(), anomaly)
}

impl Keys {
    fn new(p: &Program<'_>) -> Option<(Keys, Vec<Anomaly>)> {
        let s = &p.symbols;
        let mut end = 0u32;
        let mut take = |n: usize| -> Option<u32> {
            let base = end;
            end = end.checked_add(u32::try_from(n).ok()?)?;
            Some(base)
        };
        let _methods = take(s.method_count())?;
        let field = take(s.field_count())?;
        let ty = take(s.type_count())?;
        let string = take(s.string_count())?;
        let proto = take(s.proto_count())?;
        let mut call_site = Vec::with_capacity(p.files.len());
        for d in &p.files {
            let n = d.call_site_ids().len();
            call_site.push((take(n as usize)?, n));
        }
        let mut method_handle = Vec::with_capacity(p.files.len());
        for d in &p.files {
            let n = d.method_handles().len();
            method_handle.push((take(n as usize)?, n));
        }
        let handle_method = take(s.method_count())?;
        let handle_field = take(s.field_count())?;
        // One more for the end offset.
        end.checked_add(1)?;
        let mut handle_targets = Vec::with_capacity(p.files.len());
        let mut site_targets = Vec::with_capacity(p.files.len());
        let mut site_target_list = Vec::with_capacity(p.files.len());
        let mut anomalies = Vec::new();
        for (i, (d, map)) in p.files.iter().zip(&p.maps).enumerate() {
            let targets: Box<[u32]> = (0..d.method_handles().len())
                .map(
                    |i| match d.method_handle(MethodHandleIdx(i)).map(|h| h.target()) {
                        Ok(MethodHandleTarget::Method(m)) => {
                            map.method(m).map_or(NO_KEY, |m| handle_method + m.0)
                        }
                        Ok(MethodHandleTarget::Field(f)) => {
                            map.field(f).map_or(NO_KEY, |f| handle_field + f.0)
                        }
                        _ => NO_KEY,
                    },
                )
                .collect();
            let (ranges, keys, anomaly) = call_site_targets(d, DexId(i as u16), &targets);
            anomalies.extend(anomaly);
            handle_targets.push(targets);
            site_targets.push(ranges);
            site_target_list.push(keys);
        }
        let count = |n: usize| u32::try_from(n).ok();
        let keys = Keys {
            counts: [
                count(s.method_count())?,
                count(s.field_count())?,
                count(s.type_count())?,
                count(s.string_count())?,
                count(s.proto_count())?,
            ],
            field,
            ty,
            string,
            proto,
            call_site: call_site.into_boxed_slice(),
            method_handle: method_handle.into_boxed_slice(),
            handle_method,
            handle_field,
            end,
            handle_targets: handle_targets.into_boxed_slice(),
            site_targets: site_targets.into_boxed_slice(),
            site_target_list: site_target_list.into_boxed_slice(),
        };
        Some((keys, anomalies))
    }

    /// The handle-target keys of the method handle or call site an operand
    /// of kind `kind` with index `raw` of entry `dex` names.
    fn handle_targets(&self, dex: DexId, kind: RefKind, raw: u32) -> &[u32] {
        let d = dex.index();
        match kind {
            RefKind::MethodHandle => self
                .handle_targets
                .get(d)
                .and_then(|t| t.get(raw as usize))
                .filter(|&&k| k != NO_KEY)
                .map_or(&[], std::slice::from_ref),
            RefKind::CallSite => {
                let (Some(ranges), Some(keys)) =
                    (self.site_targets.get(d), self.site_target_list.get(d))
                else {
                    return &[];
                };
                match ranges.get(raw as usize) {
                    Some(&(s, e)) => keys.get(s as usize..e as usize).unwrap_or(&[]),
                    None => &[],
                }
            }
            _ => &[],
        }
    }

    /// The key of the symbol that an index operand of an instruction in
    /// entry `dex` names, `None` when the index is past its table.
    fn of(&self, map: &DexMap, dex: DexId, kind: RefKind, raw: u32) -> Option<u32> {
        let within = |table: &[(u32, u32)]| {
            let &(base, len) = table.get(dex.index())?;
            (raw < len).then_some(base + raw)
        };
        match kind {
            RefKind::Method => map.method(MethodIdx(raw)).map(|m| m.0),
            RefKind::Field => map.field(FieldIdx(raw)).map(|f| self.field + f.0),
            RefKind::Type => map.ty(TypeIdx(raw)).map(|t| self.ty + t.0),
            RefKind::String => map.string(StringIdx(raw)).map(|s| self.string + s.0),
            RefKind::Proto => map.proto(ProtoIdx(raw)).map(|q| self.proto + q.0),
            RefKind::CallSite => within(&self.call_site),
            RefKind::MethodHandle => within(&self.method_handle),
            RefKind::None => None,
        }
    }
}

/// The index [`Program::build_xrefs`] builds.
#[derive(Clone, Debug, Default)]
pub(crate) struct XrefIndex {
    keys: Keys,
    offsets: Box<[u32]>,
    sites: Box<[Site]>,
    stats: XrefStats,
    /// The length of the program's anomaly list before the build added its own.
    pub(crate) anomaly_mark: usize,
}

impl XrefIndex {
    fn get(&self, key: Option<u32>) -> &[Site] {
        let Some(k) = key.map(|k| k as usize) else {
            return &[];
        };
        match (self.offsets.get(k), self.offsets.get(k + 1)) {
            (Some(&s), Some(&e)) => self.sites.get(s as usize..e as usize).unwrap_or(&[]),
            _ => &[],
        }
    }

    pub(crate) fn stats(&self) -> &XrefStats {
        &self.stats
    }

    pub(crate) fn heap_bytes(&self) -> usize {
        let k = &self.keys;
        let nested = |v: &[Box<[u32]>]| v.iter().map(|x| x.len() * 4).sum::<usize>();
        self.offsets.len() * 4
            + self.sites.len() * std::mem::size_of::<Site>()
            + (k.call_site.len() + k.method_handle.len()) * 8
            + nested(&k.handle_targets)
            + k.site_targets.iter().map(|x| x.len() * 8).sum::<usize>()
            + nested(&k.site_target_list)
    }
}

/// What one sweep over a code item met.
#[derive(Clone, Debug, Default)]
struct Sweep {
    sites: u64,
    insns: u64,
    error: Option<CodeError>,
    bad_refs: u64,
    first_bad: Option<(CodeUnit, RefKind, u32)>,
}

/// Decodes the code item at `off` of `dex` and hands every site's key,
/// position and opcode to `emit`; without `emit` it only counts them, so
/// that counting costs one step per instruction however many handle
/// targets an `invoke-custom` call site has.
fn sweep(
    dex: &Dex<'_>,
    map: &DexMap,
    keys: &Keys,
    dex_id: DexId,
    off: Offset,
    mut emit: Option<&mut dyn FnMut(u32, CodeUnit, Opcode)>,
) -> Sweep {
    let mut out = Sweep::default();
    let code = match dex.code(off) {
        Ok(code) => code,
        Err(e) => {
            out.error = Some(CodeError::Format(e));
            return out;
        }
    };
    let mut record = |out: &mut Sweep, at: CodeUnit, op: Opcode, kind: RefKind, raw: u32| {
        if let Some(key) = keys.of(map, dex_id, kind, raw) {
            let targets = keys.handle_targets(dex_id, kind, raw);
            out.sites += 1 + targets.len() as u64;
            if let Some(emit) = emit.as_deref_mut() {
                emit(key, at, op);
                for &target in targets {
                    emit(target, at, op);
                }
            }
        } else {
            out.bad_refs += 1;
            out.first_bad.get_or_insert((at, kind, raw));
        }
    };
    for item in dexrs_insn::insns(code.insns) {
        let insn = match item {
            Ok(insn) => insn,
            Err(e) => {
                out.error = Some(CodeError::Insn(e));
                break;
            }
        };
        if insn.is_payload() {
            continue;
        }
        out.insns += 1;
        let Some((kind, raw)) = insn.index() else {
            continue;
        };
        record(&mut out, insn.at(), insn.opcode(), kind, raw);
        if let Some(proto) = insn.proto_index() {
            record(&mut out, insn.at(), insn.opcode(), RefKind::Proto, proto);
        }
    }
    out
}

/// A site of a code item before it is given the method whose code it is:
/// the key, the code unit and the opcode byte. Rows of zeros allocate as
/// zeroed memory.
type ItemSite = [u32; 3];

/// What sweeping one distinct code item found: its sites and instructions,
/// and, rarely, what went wrong.
#[derive(Debug, Default)]
struct ItemCount {
    /// The sites, handle targets included: up to the instructions times
    /// one more than the most handle targets of a call site, which can pass
    /// 2^32.
    sites: u64,
    insns: u32,
    trouble: Option<Box<Sweep>>,
}

/// Distinct code items swept by one task.
const CHUNK: usize = 1024;

/// One method listing with code, in load order: its method, its entry, its
/// class definition and its code item.
#[derive(Clone, Copy, Debug)]
struct Listing {
    method: MethodId,
    dex: DexId,
    def: u32,
    item: u32,
}

const NO_SITE: Site = Site {
    method: MethodId(0),
    at: CodeUnit(0),
    op: Opcode::Nop,
    dex: DexId(0),
};

/// Builds the index of `p`'s code.
pub(crate) fn build(p: &Program<'_>) -> (XrefIndex, Vec<Anomaly>) {
    build_limited(p, MAX_SITES)
}

/// What a code item that starts inside the instructions of the one before
/// it reports instead of being decoded.
const OVERLAP: &str = "the code item starts inside the instructions of the one before it";

/// The distinct code items of `p` (entry and offset, sorted) that overlap
/// the instructions of an earlier item of their entry: such items are not
/// decoded, which bounds the instructions decoded per entry by its size.
fn overlapping(p: &Program<'_>, items: &[(u16, u32)]) -> Vec<bool> {
    // Where each item's instructions end, from its header alone; an item
    // whose header cannot be read is reported by the sweep.
    let ends: Vec<Option<u64>> = items
        .par_iter()
        .map(|&(dex, off)| {
            let code = p.get_dex(DexId(dex))?.code(Offset(off)).ok()?;
            Some(u64::from(off) + 16 + 2 * u64::from(code.insns_size()))
        })
        .collect();
    let mut out = vec![false; items.len()];
    let mut reach: Option<(u16, u64)> = None;
    for ((&(dex, off), end), skip) in items.iter().zip(&ends).zip(&mut out) {
        match reach {
            Some((d, r)) if d == dex && u64::from(off) < r => *skip = true,
            _ => {
                if let Some(end) = *end {
                    reach = Some(match reach {
                        Some((d, r)) if d == dex => (dex, r.max(end)),
                        _ => (dex, end),
                    });
                }
            }
        }
    }
    out
}

/// [`build`] with at most `limit` sites.
#[allow(
    clippy::indexing_slicing,
    reason = "item positions come from a search of `items`, site positions from `starts`, \
              keys are below `keys.end`, the length of `offsets` minus one, and positions \
              within a key range are below its share of the sites"
)]
fn build_limited(p: &Program<'_>, limit: u64) -> (XrefIndex, Vec<Anomaly>) {
    let mut stats = XrefStats::default();
    let mark = p.anomalies.len();
    let Some((keys, key_anomalies)) = Keys::new(p) else {
        stats.truncated = true;
        let index = XrefIndex {
            stats,
            anomaly_mark: mark,
            ..XrefIndex::default()
        };
        return (index, Vec::new());
    };
    let defs = &p.classes.defs;

    // Every distinct code item, decoded once to count its sites and once
    // more to store them, so shared code costs nothing per method.
    let mut items: Vec<(u16, u32)> = defs
        .iter()
        .flat_map(|d| {
            d.methods
                .iter()
                .filter_map(move |m| m.code.map(|off| (d.dex.0, off.0)))
        })
        .collect();
    stats.methods_with_code = items.len() as u64;
    items.par_sort_unstable();
    items.dedup();
    stats.code_items = items.len() as u64;
    let skip = overlapping(p, &items);
    let sweep_item = |&(dex, off): &(u16, u32),
                      emit: Option<&mut dyn FnMut(u32, CodeUnit, Opcode)>| {
        let dex_id = DexId(dex);
        match (p.get_dex(dex_id), p.dex_map(dex_id)) {
            (Some(d), Some(map)) => sweep(d, map, &keys, dex_id, Offset(off), emit),
            _ => Sweep::default(),
        }
    };
    let counts: Vec<ItemCount> = items
        .par_iter()
        .zip(&skip)
        .map(|(item, &skip)| {
            if skip {
                let error = dexrs_format::Error::Malformed {
                    at: Offset(item.1),
                    what: OVERLAP,
                };
                return ItemCount {
                    trouble: Some(Box::new(Sweep {
                        error: Some(CodeError::Format(error)),
                        ..Sweep::default()
                    })),
                    ..ItemCount::default()
                };
            }
            let found = sweep_item(item, None);
            let troubled = found.error.is_some() || found.first_bad.is_some();
            ItemCount {
                sites: found.sites,
                // A code item holds fewer than 2^32 code units.
                insns: found.insns as u32,
                trouble: troubled.then(|| Box::new(found)),
            }
        })
        .collect();

    // Every method listing with code, in load order, each (method, code
    // item) pair once: a method listed again with the same code (a zero
    // delta in the class data, or a definition of the class repeated in the
    // same entry) holds the same instructions.
    let mut listings: Vec<Listing> = defs
        .par_iter()
        .enumerate()
        .flat_map_iter(|(d, def)| {
            let items = &items;
            def.methods.iter().filter_map(move |m| {
                let off = m.code?;
                let item = items.binary_search(&(def.dex.0, off.0)).ok()?;
                Some(Listing {
                    method: m.id,
                    dex: def.dex,
                    def: d as u32,
                    item: item as u32,
                })
            })
        })
        .collect();
    let mut first_item = vec![u32::MAX; p.symbols.method_count()];
    let mut pairs = std::collections::HashSet::new();
    listings.retain(|l| {
        let Some(first) = first_item.get_mut(l.method.index()) else {
            return true;
        };
        if *first == u32::MAX {
            *first = l.item;
            true
        } else if *first == l.item {
            false
        } else {
            // A method with several code items, which is rare: one per
            // entry that defines its class, or a hostile class data.
            pairs.insert((l.method, *first));
            pairs.insert((l.method, l.item))
        }
    });
    drop((first_item, pairs));

    // Which definitions fit: in load order, each one whose sites keep the
    // program within `limit` and its entry within its size in bytes. One
    // that does not is left out and the next ones are tried.
    let item_count = |l: &Listing| counts[l.item as usize].sites;
    let budgets: Vec<u64> = p.files.iter().map(|d| d.bytes().len() as u64).collect();
    let mut spent = vec![0u64; budgets.len()];
    let mut total = 0u64;
    let mut kept_def = vec![true; defs.len()];
    let mut anomalies = key_anomalies;
    let mut first = 0;
    while first < listings.len() {
        let (def, dex) = (listings[first].def, listings[first].dex.index());
        let mut end = first;
        let mut sites = 0u64;
        while end < listings.len() && listings[end].def == def {
            sites = sites.saturating_add(item_count(&listings[end]));
            end += 1;
        }
        let in_program = total.checked_add(sites).filter(|&t| t <= limit);
        let in_entry = spent
            .get(dex)
            .and_then(|&e| e.checked_add(sites))
            .filter(|&e| e <= budgets.get(dex).copied().unwrap_or(u64::MAX));
        match (in_program, in_entry) {
            _ if sites == 0 => {}
            (Some(t), Some(e)) => {
                total = t;
                spent[dex] = e;
            }
            _ => {
                kept_def[def as usize] = false;
                stats.skipped_definitions += 1;
                anomalies.push(Anomaly::XrefsTruncated {
                    definition: def as usize,
                    sites,
                });
            }
        }
        first = end;
    }
    stats.truncated = stats.skipped_definitions > 0;
    stats.definitions = defs.len() as u64 - stats.skipped_definitions;

    // What was met on the way, once per code item, under its first method
    // in load order, whether or not its definition is indexed.
    if counts.iter().any(|c| c.trouble.is_some()) {
        let mut reported = vec![false; items.len()];
        for l in &listings {
            if std::mem::replace(&mut reported[l.item as usize], true) {
                continue;
            }
            let Some(trouble) = &counts[l.item as usize].trouble else {
                continue;
            };
            let code = Offset(items[l.item as usize].1);
            if let Some(error) = &trouble.error {
                anomalies.push(Anomaly::BadCode {
                    dex: l.dex,
                    method: l.method,
                    code,
                    error: error.clone(),
                });
            }
            if let Some((at, kind, index)) = trouble.first_bad {
                anomalies.push(Anomaly::BadReference {
                    dex: l.dex,
                    method: l.method,
                    at,
                    kind,
                    index,
                });
            }
        }
    }
    let troubles = counts.iter().filter_map(|c| c.trouble.as_deref());
    stats.bad_code = troubles.clone().filter(|t| t.error.is_some()).count() as u64;
    stats.bad_references = troubles.map(|t| t.bad_refs).sum();

    listings.retain(|l| kept_def[l.def as usize]);
    let listings = &listings[..];
    stats.instructions = listings.iter().fold(0u64, |a, l| {
        a.saturating_add(u64::from(counts[l.item as usize].insns))
    });

    // The sites of the items the indexed listings use, which are at most
    // `limit` (a used item has at least one listing).
    let mut uses = vec![0u32; items.len()];
    for l in listings {
        uses[l.item as usize] = uses[l.item as usize].saturating_add(1);
    }
    let mut starts = Vec::with_capacity(items.len() + 1);
    let mut distinct = 0usize;
    for (c, &times) in counts.iter().zip(&uses) {
        starts.push(distinct);
        if times > 0 {
            distinct += c.sites as usize;
        }
    }
    starts.push(distinct);
    let mut item_sites: Vec<ItemSite> = vec![[0; 3]; distinct];
    let mut runs = Vec::with_capacity(items.len().div_ceil(CHUNK));
    let mut rest = item_sites.as_mut_slice();
    for lo in (0..items.len()).step_by(CHUNK) {
        let hi = (lo + CHUNK).min(items.len());
        let (head, tail) = rest.split_at_mut(starts[hi] - starts[lo]);
        runs.push((lo, hi, head));
        rest = tail;
    }
    runs.into_par_iter().for_each(|(lo, hi, out)| {
        let mut pos = 0usize;
        let run = items[lo..hi].iter().zip(&uses[lo..hi]).zip(&counts[lo..hi]);
        for ((item, &times), count) in run {
            // An item without sites, an overlapping one among them, is not
            // decoded again.
            if times == 0 || count.sites == 0 {
                continue;
            }
            sweep_item(
                item,
                Some(&mut |key, at, op| {
                    if let Some(slot) = out.get_mut(pos) {
                        *slot = [key, at.0, u32::from(op.byte())];
                    }
                    pos += 1;
                }),
            );
        }
    });
    let sites_of = |i: u32| &item_sites[starts[i as usize]..starts[i as usize + 1]];

    // Sites per key: every site of an item once per listing that uses it.
    let n_keys = keys.end as usize;
    let mut offsets = vec![0u32; n_keys + 1];
    for (item, &times) in uses.iter().enumerate() {
        if times > 0 {
            for site in sites_of(item as u32) {
                // The total is at most `limit`, below u32::MAX.
                offsets[site[0] as usize + 1] += times;
            }
        }
    }
    drop(uses);
    let mut sum = 0u32;
    for o in &mut offsets {
        sum += *o;
        *o = sum;
    }

    // Placed by ranges of keys with similar numbers of sites, each range
    // walking all listings in load order and taking the sites of its keys.
    let ranges = rayon::current_num_threads().clamp(1, 64);
    let mut bounds: Vec<usize> = (0..=ranges)
        .map(|r| {
            let target = (u64::from(sum) * r as u64 / ranges as u64) as u32;
            offsets.partition_point(|&o| o < target).saturating_sub(1)
        })
        .collect();
    bounds[0] = 0;
    bounds[ranges] = n_keys;
    bounds.dedup();
    let mut sites = Vec::with_capacity(sum as usize);
    sites.par_extend((0..sum as usize).into_par_iter().map(|_| NO_SITE));
    let mut parts: Vec<(usize, usize, &mut [Site])> = Vec::with_capacity(bounds.len());
    let mut rest = sites.as_mut_slice();
    for pair in bounds.windows(2) {
        let (lo, hi) = (pair[0], pair[1]);
        let (head, tail) = rest.split_at_mut((offsets[hi] - offsets[lo]) as usize);
        parts.push((lo, hi, head));
        rest = tail;
    }
    parts.into_par_iter().for_each(|(lo, hi, out)| {
        let base = offsets[lo];
        let mut cursor: Vec<u32> = offsets[lo..hi].iter().map(|&o| o - base).collect();
        for l in listings {
            for site in sites_of(l.item) {
                let k = site[0] as usize;
                if k < lo || k >= hi {
                    continue;
                }
                let at = &mut cursor[k - lo];
                out[*at as usize] = Site {
                    method: l.method,
                    at: CodeUnit(site[1]),
                    // Every indexed opcode has an index operand, so it is a
                    // defined opcode and its byte gives it back.
                    op: Opcode::from_byte(site[2] as u8),
                    dex: l.dex,
                };
                *at += 1;
            }
        }
    });
    drop(item_sites);

    let span = |from: u32, to: u32| u64::from(offsets[to as usize] - offsets[from as usize]);
    let first_cs = keys
        .call_site
        .first()
        .map_or(keys.handle_method, |&(b, _)| b);
    let first_mh = keys
        .method_handle
        .first()
        .map_or(keys.handle_method, |&(b, _)| b);
    stats.handle_target_sites = span(keys.handle_method, keys.end);
    stats.sites = sites.len() as u64 - stats.handle_target_sites;
    stats.method_sites = span(0, keys.field);
    let field_sites =
        &sites[offsets[keys.field as usize] as usize..offsets[keys.ty as usize] as usize];
    stats.field_writes = field_sites.iter().filter(|s| s.is_write()).count() as u64;
    stats.field_reads = field_sites.len() as u64 - stats.field_writes;
    stats.type_sites = span(keys.ty, keys.string);
    stats.string_sites = span(keys.string, keys.proto);
    stats.proto_sites = span(keys.proto, first_cs);
    stats.call_site_sites = span(first_cs, first_mh);
    stats.method_handle_sites = span(first_mh, keys.handle_method);

    let mut index = XrefIndex {
        keys,
        offsets: offsets.into_boxed_slice(),
        sites: sites.into_boxed_slice(),
        stats,
        anomaly_mark: mark,
    };
    index.stats.index_bytes = index.heap_bytes() as u64;
    (index, anomalies)
}

/// The calls a method's code makes, see [`Program::callees`].
#[derive(Clone, Debug)]
pub struct Callees<'p> {
    map: Option<&'p DexMap>,
    insns: Option<Insns<'p>>,
}

impl Iterator for Callees<'_> {
    type Item = (CodeUnit, MethodId, InvokeKind);

    fn next(&mut self) -> Option<Self::Item> {
        let map = self.map?;
        let insns = self.insns.as_mut()?;
        for item in insns.by_ref() {
            // The sweep stops at the first instruction that cannot be decoded.
            let insn = item.ok()?;
            let Some(kind) = InvokeKind::of(insn.opcode()) else {
                continue;
            };
            let target = match insn.index() {
                Some((RefKind::Method, raw)) => map.method(MethodIdx(raw)),
                _ => None,
            };
            if let Some(m) = target {
                return Some((insn.at(), m, kind));
            }
        }
        None
    }
}

impl std::iter::FusedIterator for Callees<'_> {}

impl Program<'_> {
    /// Builds the reverse-reference index by one parallel sweep over all
    /// code. Calling it again does nothing until an entry is added, which
    /// drops the index.
    pub fn build_xrefs(&mut self) {
        if self.xrefs.is_some() {
            return;
        }
        let (index, anomalies) = build(self);
        self.anomalies.extend(anomalies);
        self.xrefs = Some(index);
    }

    /// Whether the reverse-reference index is built.
    #[must_use]
    pub fn has_xrefs(&self) -> bool {
        self.xrefs.is_some()
    }

    /// What building the reverse-reference index swept and recorded.
    #[must_use]
    pub fn xref_stats(&self) -> Option<&XrefStats> {
        self.xrefs.as_ref().map(XrefIndex::stats)
    }

    fn sites(&self, key: impl FnOnce(&Keys) -> Option<u32>) -> &[Site] {
        match &self.xrefs {
            Some(index) => index.get(key(&index.keys)),
            None => &[],
        }
    }

    /// The invoke instructions whose method operand is `m`, of every kind.
    /// [`Site::invoke_kind`] tells the kind.
    #[must_use]
    pub fn xrefs_to_method(&self, m: MethodId) -> &[Site] {
        self.sites(|k| (m.0 < k.counts[0]).then_some(m.0))
    }

    /// The instructions that read or write field `f`; see
    /// [`field_reads`](Self::field_reads) and
    /// [`field_writes`](Self::field_writes).
    #[must_use]
    pub fn xrefs_to_field(&self, f: FieldId) -> &[Site] {
        self.sites(|k| (f.0 < k.counts[1]).then(|| k.field + f.0))
    }

    /// The instructions that read field `f`.
    pub fn field_reads(&self, f: FieldId) -> impl Iterator<Item = &Site> {
        self.xrefs_to_field(f).iter().filter(|s| s.is_read())
    }

    /// The instructions that write field `f`.
    pub fn field_writes(&self, f: FieldId) -> impl Iterator<Item = &Site> {
        self.xrefs_to_field(f).iter().filter(|s| s.is_write())
    }

    /// The instructions whose type operand is `t`: `const-class`,
    /// `check-cast`, `instance-of`, `new-instance`, `new-array` and
    /// `filled-new-array*`. Extends and implements relations are the
    /// hierarchy's ([`subclasses`](Self::subclasses),
    /// [`implementers`](Self::implementers)).
    #[must_use]
    pub fn xrefs_to_type(&self, t: TypeId) -> &[Site] {
        self.sites(|k| (t.0 < k.counts[2]).then(|| k.ty + t.0))
    }

    /// The `const-string` and `const-string/jumbo` instructions of string `s`.
    #[must_use]
    pub fn xrefs_to_string(&self, s: StringId) -> &[Site] {
        self.sites(|k| (s.0 < k.counts[3]).then(|| k.string + s.0))
    }

    /// The instructions whose prototype operand is `p`: `invoke-polymorphic*`
    /// (whose method operand is also filed under the method) and
    /// `const-method-type`.
    #[must_use]
    pub fn xrefs_to_proto(&self, p: ProtoId) -> &[Site] {
        self.sites(|k| (p.0 < k.counts[4]).then(|| k.proto + p.0))
    }

    /// The `invoke-custom*` instructions of call site `idx` of entry `dex`.
    #[must_use]
    pub fn xrefs_to_call_site(&self, dex: DexId, idx: CallSiteIdx) -> &[Site] {
        self.sites(|k| {
            let &(base, len) = k.call_site.get(dex.index())?;
            (idx.0 < len).then(|| base + idx.0)
        })
    }

    /// The `const-method-handle` instructions of method handle `idx` of
    /// entry `dex`.
    #[must_use]
    pub fn xrefs_to_method_handle(&self, dex: DexId, idx: MethodHandleIdx) -> &[Site] {
        self.sites(|k| {
            let &(base, len) = k.method_handle.get(dex.index())?;
            (idx.0 < len).then(|| base + idx.0)
        })
    }

    /// The instructions that name method `m` through a method handle: each
    /// `const-method-handle` whose handle invokes `m`, and each
    /// `invoke-custom` whose call site's bootstrap handle or a method handle
    /// among whose extra arguments invokes `m` (once per instruction). Such
    /// as a lambda body that `LambdaMetafactory` links. These are not in
    /// [`xrefs_to_method`](Self::xrefs_to_method).
    #[must_use]
    pub fn handle_refs_to_method(&self, m: MethodId) -> &[Site] {
        self.sites(|k| (m.0 < k.counts[0]).then(|| k.handle_method + m.0))
    }

    /// The instructions that name field `f` through a method handle, as
    /// [`handle_refs_to_method`](Self::handle_refs_to_method) does for
    /// methods. These are not in [`xrefs_to_field`](Self::xrefs_to_field).
    #[must_use]
    pub fn handle_refs_to_field(&self, f: FieldId) -> &[Site] {
        self.sites(|k| (f.0 < k.counts[1]).then(|| k.handle_field + f.0))
    }

    /// The strings whose text contains `needle`, in id order, over the
    /// whole interner: string literals, names and descriptors alike.
    pub fn strings_matching<'s>(&'s self, needle: &'s str) -> impl Iterator<Item = StringId> + 's {
        self.symbols.strings_matching(needle)
    }

    /// The calls in the code of method `m`'s winning definition, in code
    /// order: each invoke's position, target method and kind.
    /// `invoke-custom` names a call site rather than a method and is left
    /// out. Decoded on demand, so it needs neither
    /// [`build_xrefs`](Self::build_xrefs) nor more memory; it ends at the
    /// first instruction that cannot be decoded. Empty for a method without
    /// a definition or code (and before [`finish`](Self::finish)).
    #[must_use]
    pub fn callees(&self, m: MethodId) -> Callees<'_> {
        let found = self.method_def(m).and_then(|(def, i)| {
            let off = def.methods.get(i)?.code?;
            let code = self.get_dex(def.dex)?.code(off).ok()?;
            Some((self.dex_map(def.dex)?, dexrs_insn::insns(code.insns)))
        });
        match found {
            Some((map, insns)) => Callees {
                map: Some(map),
                insns: Some(insns),
            },
            None => Callees {
                map: None,
                insns: None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::Role;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(dexrs_testkit::fixtures_dir().join(name)).unwrap()
    }

    #[test]
    fn definitions_past_the_limit_are_left_out_and_later_ones_kept() {
        let bytes = fixture("kotlin-classes.dex");
        let mut p = Program::new();
        p.add_dex(
            "kotlin-classes.dex",
            Dex::open(&bytes).unwrap(),
            Role::Primary,
        )
        .unwrap();
        p.finish().unwrap();
        let (full, none) = build(&p);
        assert!(none.is_empty() && !full.stats.truncated);
        // The sites of each definition, from the full index.
        let defs = &p.classes.defs;
        let owner: std::collections::HashMap<MethodId, usize> = defs
            .iter()
            .enumerate()
            .flat_map(|(i, d)| d.methods.iter().map(move |m| (m.id, i)))
            .collect();
        let mut per_def = vec![0u64; defs.len()];
        for site in &full.sites {
            per_def[owner[&site.method]] += 1;
        }
        // Cut in the middle, at a definition with more sites than a later
        // one, with a limit one site short of taking it.
        let cut = (defs.len() / 2..defs.len())
            .find(|&i| per_def[i] > 1 && per_def[i + 1..].iter().any(|&n| n > 0 && n < per_def[i]))
            .unwrap();
        let before: u64 = per_def[..cut].iter().sum();
        let limit = before + per_def[cut] - 1;
        let (part, anomalies) = build_limited(&p, limit);
        // In load order, every definition that fits is kept.
        let (mut total, mut kept, mut skipped) = (0u64, vec![false; defs.len()], Vec::new());
        for (i, &n) in per_def.iter().enumerate() {
            if total + n <= limit {
                total += n;
                kept[i] = true;
            } else {
                skipped.push(Anomaly::XrefsTruncated {
                    definition: i,
                    sites: n,
                });
            }
        }
        assert!(!kept[cut]);
        assert!((cut + 1..defs.len()).any(|i| kept[i] && per_def[i] > 0));
        assert!(part.stats.truncated);
        assert_eq!(part.stats.sites, total);
        assert_eq!(part.stats.skipped_definitions as usize, skipped.len());
        assert_eq!(part.stats.definitions as usize, defs.len() - skipped.len());
        assert_eq!(anomalies, skipped);
        // Within every key the kept sites are the full index's, in its order.
        for key in 0..part.keys.end {
            let want: Vec<&Site> = full
                .get(Some(key))
                .iter()
                .filter(|s| kept[owner[&s.method]])
                .collect();
            let got: Vec<&Site> = part.get(Some(key)).iter().collect();
            assert_eq!(got, want, "key {key}");
        }
        let (empty, _) = build_limited(&p, 0);
        assert_eq!(empty.stats.sites, 0);
    }

    #[test]
    fn unreadable_code_and_bad_indices_become_anomalies() {
        let mut bytes = fixture("java-strings.dex");
        let dex = Dex::open(&bytes).unwrap();
        // The first const-string and the code item of another method.
        let mut patch_string = None;
        let mut patch_code = None;
        for def in &dex.class_defs() {
            let Some(data) = dex.class_data(&def).unwrap() else {
                continue;
            };
            for m in data.methods() {
                let Some(off) = m.unwrap().code_off else {
                    continue;
                };
                let code = dex.code(off).unwrap();
                let insns_at = off.as_usize() + 16;
                let found = dexrs_insn::real_insns(code.insns)
                    .map(Result::unwrap)
                    .find(|i| i.opcode() == Opcode::ConstString);
                match (found, patch_string, patch_code) {
                    (Some(i), None, _) => patch_string = Some(insns_at + i.at().as_usize() * 2 + 2),
                    (_, Some(_), None) => patch_code = Some(off.as_usize() + 12),
                    _ => {}
                }
            }
        }
        let (Some(string_at), Some(size_at)) = (patch_string, patch_code) else {
            panic!("the fixture has const-string and a second method");
        };
        assert!(dex.string_ids().len() < 0xFFFF);
        bytes[string_at..string_at + 2].copy_from_slice(&0xFFFFu16.to_le_bytes());
        bytes[size_at..size_at + 4].copy_from_slice(&0x00FF_FFFFu32.to_le_bytes());
        let mut p = Program::new();
        p.add_dex("patched.dex", Dex::open(&bytes).unwrap(), Role::Primary)
            .unwrap();
        p.finish().unwrap();
        p.build_xrefs();
        let stats = p.xref_stats().unwrap();
        assert_eq!((stats.bad_code, stats.bad_references), (1, 1));
        assert!(stats.sites > 0);
        let anomalies = p.anomalies();
        assert!(anomalies.iter().any(|a| matches!(
            a,
            Anomaly::BadReference {
                kind: RefKind::String,
                index: 0xFFFF,
                ..
            }
        )));
        assert!(anomalies.iter().any(|a| matches!(
            a,
            Anomaly::BadCode {
                error: CodeError::Format(_),
                ..
            }
        )));
        assert!(!format!("{anomalies:?}").is_empty());
    }

    /// The `code_off` fields of the encoded methods of a class data item:
    /// their positions, lengths and values.
    fn code_offs(bytes: &[u8], at: usize) -> Vec<(usize, usize, u32)> {
        use dexrs_format::bytes::uleb128;
        let mut pos = at;
        let next = |pos: &mut usize| {
            let (v, n) = uleb128(bytes, *pos).unwrap();
            *pos += n;
            (v, n)
        };
        let sizes: Vec<u32> = (0..4).map(|_| next(&mut pos).0).collect();
        for _ in 0..(sizes[0] + sizes[1]) * 2 {
            next(&mut pos);
        }
        let mut out = Vec::new();
        for _ in 0..sizes[2] + sizes[3] {
            next(&mut pos);
            next(&mut pos);
            let start = pos;
            let (v, n) = next(&mut pos);
            out.push((start, n, v));
        }
        out
    }

    #[test]
    fn shared_code_is_decoded_once_and_indexed_per_method() {
        let mut bytes = fixture("java-invoke.dex");
        let dex = Dex::open(&bytes).unwrap();
        // The code items that hold sites, from a build of the file as it is.
        let mut p0 = Program::new();
        p0.add_dex("invoke.dex", dex.clone(), Role::Primary)
            .unwrap();
        p0.build_xrefs();
        let with_sites: std::collections::HashSet<u32> = p0
            .definitions()
            .flat_map(|d| d.methods.iter())
            .filter(|m| {
                let index = p0.xrefs.as_ref().unwrap();
                (0..index.keys.end).any(|k| index.get(Some(k)).iter().any(|s| s.method == m.id))
            })
            .filter_map(|m| m.code.map(|o| o.0))
            .collect();
        // Two methods with code whose offsets have equally long encodings,
        // the first with sites.
        let mut pair = None;
        for def in &dex.class_defs() {
            let Some(at) = def.class_data_off else {
                continue;
            };
            let offs: Vec<_> = code_offs(&bytes, at.as_usize())
                .into_iter()
                .filter(|&(_, _, v)| v != 0)
                .collect();
            for (i, a) in offs
                .iter()
                .enumerate()
                .filter(|(_, a)| with_sites.contains(&a.2))
            {
                if let Some(b) = offs[i + 1..].iter().find(|b| b.1 == a.1) {
                    pair = Some((*a, *b));
                    break;
                }
            }
            if pair.is_some() {
                break;
            }
        }
        let ((a_at, a_len, a_off), (b_at, _, _)) = pair.expect("two methods with code");
        let encoded = bytes[a_at..a_at + a_len].to_vec();
        bytes[b_at..b_at + a_len].copy_from_slice(&encoded);
        let mut p = Program::new();
        p.add_dex("shared.dex", Dex::open(&bytes).unwrap(), Role::Primary)
            .unwrap();
        p.finish().unwrap();
        p.build_xrefs();
        let stats = p.xref_stats().unwrap().clone();
        assert_eq!(stats.code_items, stats.methods_with_code - 1);
        let def = p
            .definitions()
            .find(|d| {
                d.methods
                    .iter()
                    .filter(|m| m.code == Some(Offset(a_off)))
                    .count()
                    == 2
            })
            .expect("the class whose two methods share code");
        let sharing: Vec<MethodId> = def
            .methods
            .iter()
            .filter(|m| m.code == Some(Offset(a_off)))
            .map(|m| m.id)
            .collect();
        // Every site of the first method has a twin under the second.
        let all: Vec<&Site> = (0..p.xrefs.as_ref().unwrap().keys.end)
            .flat_map(|k| p.xrefs.as_ref().unwrap().get(Some(k)))
            .collect();
        let of = |m: MethodId| {
            let mut v: Vec<(CodeUnit, Opcode)> = all
                .iter()
                .filter(|s| s.method == m)
                .map(|s| (s.at, s.op))
                .collect();
            v.sort_unstable_by_key(|&(at, op)| (at, op.byte()));
            v
        };
        assert_eq!(of(sharing[0]), of(sharing[1]));
        assert!(!of(sharing[0]).is_empty());
        let rebuilt = build(&p).0;
        assert_eq!(
            rebuilt.sites,
            p.xrefs.as_ref().unwrap().sites,
            "deterministic"
        );
    }

    #[test]
    fn sites_tell_reads_from_writes() {
        let site = |op| Site {
            method: MethodId(0),
            at: CodeUnit(0),
            op,
            dex: DexId(0),
        };
        assert!(site(Opcode::Iget).is_read() && !site(Opcode::Iget).is_write());
        assert!(site(Opcode::SgetShort).is_read());
        assert!(site(Opcode::IputObject).is_write() && !site(Opcode::IputObject).is_read());
        assert!(site(Opcode::SputWide).is_write());
        assert!(!site(Opcode::InvokeStatic).is_read() && !site(Opcode::InvokeStatic).is_write());
        assert!(!site(Opcode::PackedSwitchPayload).is_read());
        assert_eq!(
            site(Opcode::InvokeSuperRange).invoke_kind(),
            Some(InvokeKind::Super)
        );
        assert_eq!(std::mem::size_of::<Site>(), 12);
    }

    #[test]
    fn queries_before_the_build_and_with_foreign_ids_are_empty() {
        let p = Program::new();
        assert!(p.xrefs_to_method(MethodId(0)).is_empty());
        assert!(p.xrefs_to_string(StringId(0)).is_empty());
        assert!(p.xref_stats().is_none());
        let bytes = fixture("java-arith.dex");
        let mut p = Program::new();
        p.add_dex("a", Dex::open(&bytes).unwrap(), Role::Primary)
            .unwrap();
        p.build_xrefs();
        assert!(p.xrefs_to_method(MethodId(u32::MAX)).is_empty());
        assert!(p.xrefs_to_field(FieldId(u32::MAX)).is_empty());
        assert!(p.xrefs_to_type(TypeId(u32::MAX)).is_empty());
        assert!(p.xrefs_to_proto(ProtoId(u32::MAX)).is_empty());
        assert!(p.xrefs_to_call_site(DexId(9), CallSiteIdx(0)).is_empty());
        assert!(
            p.xrefs_to_method_handle(DexId(0), MethodHandleIdx(u32::MAX))
                .is_empty()
        );
        assert_eq!(p.callees(MethodId(u32::MAX)).count(), 0);
    }
}
