//! `java.util` maps. Iteration follows the JDK's own table layouts (`HashMap` bucket order,
//! `LinkedHashMap` insertion or access order, `TreeMap` key order, `Hashtable`'s reversed
//! chains, `ArrayMap`'s hash order), which programs observe through every `for` over a key set
//! and every `toString()`. Bins the JDK would turn into trees keep their insertion order here.

use dexrs_plugin::limits::limits;
use std::collections::BTreeMap;

use super::builtins::make_native;
use super::collections::{Coll, Kind};
use super::support::{Handled, IAE, NPE, arg, int, ret_bool, ret_int, void, with};
use super::{ClassDef, NativeHandle};
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{EvalValue, ObjId};

pub(crate) const NO_SUCH: &str = "Ljava/util/NoSuchElementException;";
const UNSUPPORTED: &str = "Ljava/lang/UnsupportedOperationException;";

#[derive(Clone, Debug)]
struct Slot {
    hash: i32,
    key: EvalValue,
    value: EvalValue,
    /// Insertion (or access) sequence; also tells a reused slot from the one an entry names.
    seq: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    /// `HashMap` (`linked` false), `LinkedHashMap`.
    Hash,
    /// `ConcurrentHashMap`: no nulls, and a resize one entry earlier.
    Concurrent,
    /// `Hashtable`: prime tables, chains growing at the head, iterated from the end.
    Table,
    /// `TreeMap`.
    Sorted,
    /// `android.util.ArrayMap`: sorted by hash.
    Array,
}

/// A map object.
#[derive(Clone, Debug)]
pub struct JMap {
    class: &'static str,
    layout: Layout,
    slots: Vec<Option<Slot>>,
    free: Vec<usize>,
    len: usize,
    seq: u64,
    /// The buckets of the hashed layouts (empty until the first insertion), or one list of all
    /// slots in order for the sorted ones.
    table: Vec<Vec<usize>>,
    /// The capacity the first insertion allocates, then the threshold that doubles the table.
    capacity: usize,
    load: f32,
    /// Slots by sequence, for `LinkedHashMap`.
    linked: Option<BTreeMap<u64, usize>>,
    access_order: bool,
    comparator: EvalValue,
    /// `IdentityHashMap`: a key is found by its reference.
    identity: bool,
    pub(crate) mods: u32,
    /// Changing the map throws: `Collections.unmodifiableMap`, `emptyMap`, `singletonMap`.
    frozen: bool,
    /// A range or descending view of another map, copied when it was made: the map and its
    /// modification count then.
    view_of: Option<(EvalValue, u32)>,
    /// The map an unmodifiable wrapper reads.
    delegate: Option<NativeHandle>,
}

native_object!(JMap, s => s.class);

const fn table_size_for(n: usize) -> usize {
    if n <= 1 { 1 } else { n.next_power_of_two() }
}

const fn spread(h: i32) -> usize {
    (h ^ ((h as u32) >> 16) as i32) as u32 as usize
}

/// `(float) n / load`, as `HashMap` sizes its table.
#[allow(
    clippy::cast_precision_loss,
    reason = "the JDK computes its table sizes in float"
)]
pub(crate) fn table_float(n: usize, load: f32) -> f32 {
    n as f32 / load
}

impl JMap {
    fn new(class: &'static str, layout: Layout) -> Self {
        Self {
            class,
            layout,
            slots: Vec::new(),
            free: Vec::new(),
            len: 0,
            seq: 0,
            table: Vec::new(),
            capacity: if matches!(layout, Layout::Table) {
                11
            } else {
                16
            },
            load: 0.75,
            linked: None,
            access_order: false,
            comparator: EvalValue::Null,
            identity: false,
            mods: 0,
            frozen: false,
            view_of: None,
            delegate: None,
        }
    }

    pub(crate) fn hash() -> Self {
        Self::new("Ljava/util/HashMap;", Layout::Hash)
    }

    pub(crate) fn linked() -> Self {
        let mut m = Self::new("Ljava/util/LinkedHashMap;", Layout::Hash);
        m.linked = Some(BTreeMap::new());
        m
    }

    pub(crate) fn array() -> Self {
        Self::new("Landroid/util/ArrayMap;", Layout::Array)
    }

    pub(crate) fn sorted(comparator: EvalValue) -> Self {
        let mut m = Self::new("Ljava/util/TreeMap;", Layout::Sorted);
        m.comparator = comparator;
        m
    }

    pub(crate) fn with_capacity(mut self, n: usize) -> Self {
        self.capacity = table_size_for(n);
        self
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }

    fn no_nulls(&self) -> bool {
        matches!(self.layout, Layout::Concurrent | Layout::Table)
    }

    fn ordered(&self) -> bool {
        matches!(self.layout, Layout::Sorted | Layout::Array)
    }

    fn bucket(&self, hash: i32) -> usize {
        match self.layout {
            Layout::Table => (hash & 0x7fff_ffff) as usize % self.table.len().max(1),
            _ => spread(hash) & (self.table.len().max(1) - 1),
        }
    }

    /// The slots in iteration order.
    pub(crate) fn order(&self) -> Vec<usize> {
        if let Some(l) = &self.linked {
            return l.values().copied().collect();
        }
        match self.layout {
            Layout::Table => self.table.iter().rev().flatten().copied().collect(),
            _ => self.table.iter().flatten().copied().collect(),
        }
    }

    pub(crate) fn entry(&self, slot: usize) -> Option<(EvalValue, EvalValue)> {
        let s = self.slots.get(slot)?.as_ref()?;
        Some((s.key.clone(), s.value.clone()))
    }

    pub(crate) fn entries(&self) -> Vec<(EvalValue, EvalValue)> {
        self.order().iter().filter_map(|&i| self.entry(i)).collect()
    }

    /// The slots whose hash is `hash`, in probing order.
    fn candidates(&self, hash: i32) -> Vec<(usize, EvalValue)> {
        let slots = if self.layout == Layout::Array {
            self.table.first()
        } else {
            self.table.get(self.bucket(hash))
        };
        slots
            .into_iter()
            .flatten()
            .filter_map(|&i| {
                let s = self.slots.get(i)?.as_ref()?;
                (s.hash == hash).then(|| (i, s.key.clone()))
            })
            .collect()
    }

    fn rebuild(&mut self, size: usize) {
        let old = std::mem::replace(&mut self.table, vec![Vec::new(); size]);
        let moved: Vec<usize> = match self.layout {
            Layout::Table => old.iter().rev().flatten().copied().collect(),
            _ => old.iter().flatten().copied().collect(),
        };
        for i in moved {
            let hash = self
                .slots
                .get(i)
                .and_then(Option::as_ref)
                .map_or(0, |s| s.hash);
            let b = self.bucket(hash);
            if let Some(b) = self.table.get_mut(b) {
                if self.layout == Layout::Table {
                    b.insert(0, i);
                } else {
                    b.push(i);
                }
            }
        }
    }

    fn threshold(&self) -> usize {
        (table_float(self.table.len(), 1.0) * self.load) as usize
    }

    /// Grows the table for `n` entries about to be copied in (`HashMap.putMapEntries`).
    fn reserve(&mut self, n: usize) {
        if self.layout != Layout::Hash || n == 0 {
            return;
        }
        if self.table.is_empty() {
            let want = table_size_for((table_float(n, self.load) + 1.0) as usize);
            self.capacity = self.capacity.max(want);
        } else {
            while n > self.threshold() {
                self.rebuild(self.table.len() * 2);
            }
        }
    }

    /// Adds a new entry; `at` is its position in an ordered layout.
    fn insert(&mut self, hash: i32, key: EvalValue, value: EvalValue, at: usize) {
        self.mods = self.mods.wrapping_add(1);
        self.seq += 1;
        let slot = Slot {
            hash,
            key,
            value,
            seq: self.seq,
        };
        if self.layout == Layout::Table {
            // `addEntry` rehashes before it inserts.
            if self.table.is_empty() {
                self.table = vec![Vec::new(); self.capacity.max(1)];
            }
            if self.len >= self.threshold() {
                self.rebuild(self.table.len() * 2 + 1);
            }
        } else if self.table.is_empty() {
            let n = if self.ordered() { 1 } else { self.capacity };
            self.table = vec![Vec::new(); n];
        }
        let i = if let Some(i) = self.free.pop() {
            if let Some(s) = self.slots.get_mut(i) {
                *s = Some(slot);
            }
            i
        } else {
            self.slots.push(Some(slot));
            self.slots.len() - 1
        };
        let b = if self.ordered() { 0 } else { self.bucket(hash) };
        let (ordered, front) = (self.ordered(), self.layout == Layout::Table);
        if let Some(b) = self.table.get_mut(b) {
            if ordered {
                b.insert(at.min(b.len()), i);
            } else if front {
                b.insert(0, i);
            } else {
                b.push(i);
            }
        }
        if let Some(l) = &mut self.linked {
            l.insert(self.seq, i);
        }
        self.len += 1;
        let full = match self.layout {
            Layout::Hash => self.len > self.threshold(),
            Layout::Concurrent => self.len >= self.threshold(),
            _ => false,
        };
        if full {
            self.rebuild(self.table.len() * 2);
        }
    }

    fn remove(&mut self, slot: usize) -> Option<EvalValue> {
        let s = self.slots.get_mut(slot)?.take()?;
        self.mods = self.mods.wrapping_add(1);
        self.free.push(slot);
        self.len -= 1;
        if let Some(l) = &mut self.linked {
            l.remove(&s.seq);
        }
        for b in &mut self.table {
            if let Some(p) = b.iter().position(|&i| i == slot) {
                b.remove(p);
                break;
            }
        }
        Some(s.value)
    }

    fn clear(&mut self) {
        self.mods = self.mods.wrapping_add(1);
        self.slots.clear();
        self.free.clear();
        self.len = 0;
        self.table.iter_mut().for_each(Vec::clear);
        if let Some(l) = &mut self.linked {
            l.clear();
        }
    }

    /// Moves `slot` to the end of an access-ordered map.
    fn touch(&mut self, slot: usize) {
        if !self.access_order {
            return;
        }
        self.seq += 1;
        let next = self.seq;
        if let (Some(l), Some(Some(s))) = (&mut self.linked, self.slots.get_mut(slot)) {
            l.remove(&s.seq);
            s.seq = next;
            l.insert(next, slot);
            self.mods = self.mods.wrapping_add(1);
        }
    }

    fn seq_of(&self, slot: usize) -> u64 {
        self.slots
            .get(slot)
            .and_then(Option::as_ref)
            .map_or(0, |s| s.seq)
    }
}

/// A `Map.Entry`: live while its map holds it.
#[derive(Debug)]
pub struct Entry {
    class: &'static str,
    at: Option<(EvalValue, usize, u64)>,
    key: EvalValue,
    value: EvalValue,
    frozen: bool,
}

native_object!(Entry, s => s.class);

pub(crate) fn map<R>(h: &NativeHandle, f: impl FnOnce(&mut JMap) -> R) -> EvalResult<R> {
    with::<JMap, R>(h, f)
}

impl Evaluator<'_, '_> {
    /// `v.hashCode()`, with a deterministic identity hash where the original's varies.
    pub(crate) fn java_hash(&mut self, v: &EvalValue) -> EvalResult<i32> {
        match v {
            v if v.is_null() => Ok(0),
            EvalValue::Class(c) => Ok(crate::android_sandbox::sandbox_class_identity_hash(c)),
            EvalValue::Ref(id) => match crate::jdk::hash_code(self, v) {
                Err(r)
                    if r.reason == Reason::Identity
                        && matches!(self.heap.get(*id), Some(crate::value::Obj::Locale(_))) =>
                {
                    // Equal locales hash alike; the original's value is no part of its contract.
                    let tag = self.display(v)?;
                    Ok(crate::jdk::java_hash(&tag))
                }
                Err(r) if r.reason == Reason::Identity => {
                    Ok(crate::android_sandbox::sandbox_identity_hash(*id))
                }
                out => out,
            },
            _ => crate::jdk::hash_code(self, v),
        }
    }

    /// `Objects.equals(a, b)`.
    pub(crate) fn java_equals(&mut self, a: &EvalValue, b: &EvalValue) -> EvalResult<bool> {
        if a.is_null() || b.is_null() {
            return Ok(a.is_null() && b.is_null());
        }
        if let (EvalValue::Ref(x), EvalValue::Ref(y)) = (a, b) {
            if x == y {
                return Ok(true);
            }
        }
        match crate::jdk::equals(self, a, b) {
            Err(r) if r.reason == Reason::Identity => Ok(false),
            out => out,
        }
    }

    /// `cmp.compare(a, b)`, or `a.compareTo(b)` without a comparator.
    pub(crate) fn java_compare(
        &mut self,
        cmp: &EvalValue,
        a: &EvalValue,
        b: &EvalValue,
    ) -> EvalResult<i32> {
        self.charge(1)?;
        if !cmp.is_null() {
            let desc = "(Ljava/lang/Object;Ljava/lang/Object;)I";
            return self.java_call_int(cmp, "compare", desc, &[a.clone(), b.clone()]);
        }
        if b.is_null() {
            return self.throw_java(NPE, None);
        }
        self.java_call_int(
            a,
            "compareTo",
            "(Ljava/lang/Object;)I",
            std::slice::from_ref(b),
        )
    }

    /// `String.valueOf(v)`, with a deterministic identity hash where the original's varies.
    pub(crate) fn display(&mut self, v: &EvalValue) -> EvalResult<Vec<u16>> {
        match self.string_value(v) {
            Ok(s) => Ok(s.to_vec()),
            Err(r) if r.reason == Reason::Identity => {
                let (EvalValue::Ref(id), Some(class)) = (v, self.heap.runtime_desc(v)) else {
                    return Err(r);
                };
                let hash = crate::android_sandbox::sandbox_identity_hash(*id);
                let name = crate::jdk::stack::binary_class_name(&class);
                Ok(format!("{name}@{hash:x}").encode_utf16().collect())
            }
            Err(r) => Err(r),
        }
    }

    /// The map object `v`; `null` throws, a program's own `Map` refuses.
    pub(crate) fn map_of(&mut self, v: &EvalValue) -> EvalResult<NativeHandle> {
        self.object_id(v)?;
        let Some(h) = self.native_of::<JMap>(v) else {
            return refuse(Reason::Unmodelled, "map of another implementation");
        };
        self.map_target(&h)
    }

    /// [`map_of`](Self::map_of) for a change, which an unmodifiable map does not let through.
    pub(crate) fn map_of_mut(&mut self, v: &EvalValue) -> EvalResult<NativeHandle> {
        self.object_id(v)?;
        if let Some(h) = self.native_of::<JMap>(v) {
            self.map_writable(&h)?;
        }
        self.map_of(v)
    }

    /// The map that holds the entries `h` shows.
    fn map_target(&mut self, h: &NativeHandle) -> EvalResult<NativeHandle> {
        self.map_current(h)?;
        match map(h, |m| m.delegate.clone())? {
            Some(inner) => self.nested(|ev| ev.map_target(&inner)),
            None => Ok(std::rc::Rc::clone(h)),
        }
    }

    /// Refuses a copied view whose map changed since.
    fn map_current(&mut self, h: &NativeHandle) -> EvalResult<()> {
        let Some((parent, mods)) = map(h, |m| m.view_of.clone())? else {
            return Ok(());
        };
        let now = self.native_of::<JMap>(&parent).map(|p| map(&p, |m| m.mods));
        if now.transpose()? == Some(mods) {
            return Ok(());
        }
        refuse(Reason::Unmodelled, "range view of a map changed since")
    }

    pub(crate) fn map_find(
        &mut self,
        h: &NativeHandle,
        key: &EvalValue,
    ) -> EvalResult<Option<usize>> {
        self.map_probe(h, key).map(|p| p.ok().map(|(slot, _)| slot))
    }

    /// The slot of `key`, or its hash and the position an ordered layout inserts it at.
    #[allow(clippy::type_complexity, reason = "found, or where to insert")]
    fn map_probe(
        &mut self,
        h: &NativeHandle,
        key: &EvalValue,
    ) -> EvalResult<Result<(usize, i32), (i32, usize)>> {
        self.charge(1)?;
        let (layout, cmp, none) = map(h, |m| (m.layout, m.comparator.clone(), m.no_nulls()))?;
        if key.is_null() && none {
            return self.throw_java(NPE, None);
        }
        if layout == Layout::Sorted {
            if key.is_null() && cmp.is_null() {
                return self.throw_java(NPE, None);
            }
            let order = map(h, |m| m.table.first().cloned().unwrap_or_default())?;
            if order.is_empty() {
                // `TreeMap.put` compares the first key with itself for its type and null check.
                self.java_compare(&cmp, key, key)?;
            }
            let (mut lo, mut hi) = (0, order.len());
            while lo < hi {
                let mid = usize::midpoint(lo, hi);
                let slot = order.get(mid).copied().unwrap_or(0);
                let k = map(h, |m| m.entry(slot))?.map_or(EvalValue::Null, |e| e.0);
                match self.java_compare(&cmp, key, &k)? {
                    0 => return Ok(Ok((slot, 0))),
                    c if c < 0 => hi = mid,
                    _ => lo = mid + 1,
                }
            }
            return Ok(Err((0, lo)));
        }
        let identity = map(h, |m| m.identity)?;
        let hash = match key {
            EvalValue::Ref(id) if identity => {
                if self.may_be_shared(*id) {
                    // Whether it is another key's object may not be known.
                    for (k, _) in map(h, |m| m.entries())? {
                        self.charge(1)?;
                        self.same_object(key, &k)?;
                    }
                }
                crate::android_sandbox::sandbox_identity_hash(*id)
            }
            _ => self.java_hash(key)?,
        };
        for (slot, k) in map(h, |m| m.candidates(hash))? {
            self.charge(1)?;
            let same = if identity {
                *key == k
            } else {
                self.java_equals(key, &k)?
            };
            if same {
                return Ok(Ok((slot, hash)));
            }
        }
        let at = map(h, |m| {
            m.table.first().map_or(0, |order| {
                order.partition_point(|&i| {
                    m.slots
                        .get(i)
                        .and_then(Option::as_ref)
                        .is_some_and(|s| s.hash <= hash)
                })
            })
        })?;
        Ok(Err((hash, at)))
    }

    pub(crate) fn map_writable(&mut self, h: &NativeHandle) -> EvalResult<()> {
        let (frozen, view) = map(h, |m| (m.frozen, m.view_of.is_some()))?;
        if frozen {
            return self.throw_java(UNSUPPORTED, None);
        }
        if view {
            return refuse(Reason::Unmodelled, "write through a range view of a map");
        }
        Ok(())
    }

    /// `map.put(key, value)`: the previous value, if there was one.
    pub(crate) fn map_put(
        &mut self,
        h: &NativeHandle,
        key: EvalValue,
        value: EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        self.map_writable(h)?;
        if value.is_null() && map(h, |m| m.no_nulls())? {
            return self.throw_java(NPE, None);
        }
        match self.map_probe(h, &key)? {
            Ok((slot, _)) => map(h, |m| {
                m.touch(slot);
                let s = m.slots.get_mut(slot)?.as_mut()?;
                Some(std::mem::replace(&mut s.value, value))
            }),
            Err((hash, at)) => {
                if map(h, |m| m.len)? >= limits().collection_items {
                    return refuse(Reason::Budget, "map entry limit exceeded");
                }
                map(h, |m| m.insert(hash, key, value, at))?;
                Ok(None)
            }
        }
    }

    pub(crate) fn map_remove(
        &mut self,
        h: &NativeHandle,
        key: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        match self.map_find(h, key)? {
            Some(slot) => map(h, |m| m.remove(slot)),
            None => Ok(None),
        }
    }

    pub(crate) fn map_remove_slot(&mut self, h: &NativeHandle, slot: usize) -> EvalResult<()> {
        self.map_writable(h)?;
        map(h, |m| m.remove(slot)).map(|_| ())
    }

    fn map_get(&mut self, h: &NativeHandle, key: &EvalValue) -> EvalResult<Option<EvalValue>> {
        let Some(slot) = self.map_find(h, key)? else {
            return Ok(None);
        };
        map(h, |m| {
            m.touch(slot);
            m.entry(slot).map(|e| e.1)
        })
    }

    /// The entries of any `Map`, in its iteration order.
    pub(crate) fn map_entries(&mut self, v: &EvalValue) -> EvalResult<Vec<(EvalValue, EvalValue)>> {
        self.object_id(v)?;
        if self.native_of::<JMap>(v).is_some() {
            let h = self.map_of(v)?;
            let e = map(&h, |m| m.entries())?;
            self.charge(e.len() as u64)?;
            return Ok(e);
        }
        let set = self
            .java_call(v, "entrySet", "()Ljava/util/Set;", &[])?
            .unwrap_or(EvalValue::Null);
        let mut out = Vec::new();
        for e in self.coll_items(&set)? {
            let mut part = |name: &str| {
                self.java_call(&e, name, "()Ljava/lang/Object;", &[])
                    .map(|v| v.unwrap_or(EvalValue::Null))
            };
            out.push((part("getKey")?, part("getValue")?));
        }
        Ok(out)
    }

    /// Whether the map `other` has exactly `entries`. An app's own map is asked through the
    /// members `AbstractMap.equals` calls.
    fn map_holds(
        &mut self,
        other: &EvalValue,
        entries: &[(EvalValue, EvalValue)],
    ) -> EvalResult<bool> {
        let h = if self.is_program_subclass_instance(other) {
            None
        } else {
            Some(self.map_of(other)?)
        };
        let len = match &h {
            Some(h) => map(h, |m| m.len)?,
            None => self.java_call_int(other, "size", "()I", &[])? as usize,
        };
        if len != entries.len() {
            return Ok(false);
        }
        for (k, v) in entries {
            let theirs = if let Some(h) = &h {
                self.map_get(h, k)?
            } else {
                let key = std::slice::from_ref(k);
                let get = "(Ljava/lang/Object;)Ljava/lang/Object;";
                let w = self.java_call(other, "get", get, key)?;
                let w = w.unwrap_or(EvalValue::Null);
                let has = "(Ljava/lang/Object;)Z";
                let absent = w.is_null()
                    && (!v.is_null() || self.java_call_int(other, "containsKey", has, key)? == 0);
                (!absent).then_some(w)
            };
            let Some(w) = theirs else {
                return Ok(false);
            };
            if !self.java_equals(v, &w)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// A `HashMap` (or other `map`) holding `entries`.
    pub(crate) fn new_map(
        &mut self,
        map: JMap,
        entries: Vec<(EvalValue, EvalValue)>,
    ) -> EvalResult<EvalValue> {
        let h = make_native(map);
        for (k, v) in entries {
            self.map_put(&h, k, v)?;
        }
        self.alloc_native(h)
    }

    pub(crate) fn map_entry_object(&mut self, m: &EvalValue, slot: usize) -> EvalResult<EvalValue> {
        let h = self.map_of(m)?;
        let (e, seq, frozen) = map(&h, |m| (m.entry(slot), m.seq_of(slot), m.frozen))?;
        let (key, value) = e.unwrap_or((EvalValue::Null, EvalValue::Null));
        self.alloc_native(make_native(Entry {
            class: "Ljava/util/HashMap$Node;",
            at: Some((m.clone(), slot, seq)),
            key,
            value,
            frozen,
        }))
    }

    /// `f.apply(args)` of a `Function` or `BiFunction`.
    fn apply(&mut self, f: &EvalValue, args: &[EvalValue]) -> EvalResult<EvalValue> {
        let desc = if args.len() == 1 {
            "(Ljava/lang/Object;)Ljava/lang/Object;"
        } else {
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;"
        };
        Ok(self
            .java_call(f, "apply", desc, args)?
            .unwrap_or(EvalValue::Null))
    }
}

fn some(v: Option<EvalValue>) -> Handled {
    Ok(Some(v.unwrap_or(EvalValue::Null)))
}

fn map_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
    mut m: JMap,
) -> EvalResult<()> {
    ev.charge(1)?;
    let mut copy = None;
    match desc {
        "()V" => {}
        "(I)V" | "(IF)V" | "(IFZ)V" | "(IFI)V" => {
            let n = int(args, 1)?;
            if n < 0 {
                let msg = format!("Illegal initial capacity: {n}");
                return ev.throw_java(IAE, Some(&msg));
            }
            let n = (n as usize).min(1 << 30);
            m.capacity = match m.layout {
                Layout::Table => n.max(1),
                Layout::Concurrent => table_size_for(n + (n >> 1) + 1),
                _ => table_size_for(n),
            }
            .min(1 << 20);
            if desc != "(I)V" {
                let load = f32::from_bits(int(args, 2)? as u32);
                if load.is_nan() || load <= 0.0 {
                    return ev.throw_java(IAE, Some("Illegal load factor"));
                }
                if m.layout != Layout::Concurrent {
                    m.load = load;
                }
            }
            m.access_order = desc == "(IFZ)V" && int(args, 3)? != 0;
        }
        "(Ljava/util/Comparator;)V" => m.comparator = arg(args, 1),
        _ => {
            let src = arg(args, 1);
            let entries = ev.map_entries(&src)?;
            if m.layout == Layout::Sorted {
                if let Some(h) = ev.native_of::<JMap>(&src) {
                    let (sorted, cmp) =
                        map(&h, |s| (s.layout == Layout::Sorted, s.comparator.clone()))?;
                    if sorted {
                        m.comparator = cmp;
                    }
                }
            }
            if m.layout == Layout::Table {
                m.capacity = (2 * entries.len()).max(11);
            }
            m.reserve(entries.len());
            copy = Some(entries);
        }
    }
    let h = make_native(m);
    for (k, v) in copy.unwrap_or_default() {
        ev.map_put(&h, k, v)?;
    }
    ev.init_native_obj(recv, h)
}

fn map_basic(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    if matches!(
        name,
        "put" | "putAll" | "putIfAbsent" | "remove" | "replace" | "clear"
    ) {
        ev.map_writable(h)?;
    }
    let h = &ev.map_target(h)?;
    let (a, b) = (arg(args, 1), arg(args, 2));
    match name {
        "size" => ret_int(map(h, |m| m.len)? as i32),
        "isEmpty" => ret_bool(map(h, |m| m.len)? == 0),
        "get" => some(ev.map_get(h, &a)?),
        "getOrDefault" => Ok(Some(ev.map_get(h, &a)?.unwrap_or(b))),
        "containsKey" => ret_bool(ev.map_find(h, &a)?.is_some()),
        "containsValue" | "contains" => {
            if a.is_null() && map(h, |m| m.no_nulls())? {
                return ev.throw_java(NPE, None);
            }
            for (_, v) in map(h, |m| m.entries())? {
                ev.charge(1)?;
                if ev.java_equals(&a, &v)? {
                    return ret_bool(true);
                }
            }
            ret_bool(false)
        }
        "put" => some(ev.map_put(h, a, b)?),
        "putAll" => {
            ev.map_writable(h)?;
            let entries = ev.map_entries(&a)?;
            map(h, |m| m.reserve(entries.len()))?;
            let this = EvalValue::Ref(id);
            let own = ev.has_program_method_override(&this, "put", PUT);
            for (k, v) in entries {
                if own {
                    // `AbstractMap.putAll` calls `put`; `HashMap`'s does not.
                    let hashed = map(h, |m| m.layout == Layout::Hash)?;
                    if !hashed {
                        ev.java_call(&this, "put", PUT, &[k, v])?;
                        continue;
                    }
                }
                ev.map_put(h, k, v)?;
            }
            void()
        }
        "putIfAbsent" => {
            ev.map_writable(h)?;
            match ev.map_get(h, &a)? {
                Some(v) if !v.is_null() => Ok(Some(v)),
                _ => some(ev.map_put(h, a, b)?),
            }
        }
        "remove" if desc.ends_with(")Z") => {
            ev.map_writable(h)?;
            match ev.map_find(h, &a)? {
                Some(slot) => {
                    let v = map(h, |m| m.entry(slot))?.map_or(EvalValue::Null, |e| e.1);
                    let same = ev.java_equals(&b, &v)?;
                    if same {
                        map(h, |m| m.remove(slot))?;
                    }
                    ret_bool(same)
                }
                None => ret_bool(false),
            }
        }
        "remove" => some(ev.map_remove(h, &a)?),
        "replace" => {
            ev.map_writable(h)?;
            let Some(slot) = ev.map_find(h, &a)? else {
                return if desc.ends_with(")Z") {
                    ret_bool(false)
                } else {
                    some(None)
                };
            };
            if desc.ends_with(")Z") {
                let old = map(h, |m| m.entry(slot))?.map_or(EvalValue::Null, |e| e.1);
                let same = ev.java_equals(&b, &old)?;
                if same {
                    ev.map_put(h, a, arg(args, 3))?;
                }
                return ret_bool(same);
            }
            some(ev.map_put(h, a, b)?)
        }
        "clear" => {
            ev.map_writable(h)?;
            map(h, JMap::clear)?;
            void()
        }
        _ => {
            let kind = match name {
                "keySet" | "navigableKeySet" => Kind::Set {
                    map: EvalValue::Ref(id),
                    view: true,
                },
                "values" => Kind::Values(EvalValue::Ref(id)),
                _ => Kind::Entries(EvalValue::Ref(id)),
            };
            let class = match name {
                "keySet" => "Ljava/util/HashMap$KeySet;",
                "navigableKeySet" => "Ljava/util/TreeMap$KeySet;",
                "values" => "Ljava/util/HashMap$Values;",
                _ => "Ljava/util/HashMap$EntrySet;",
            };
            ev.alloc_native(make_native(Coll::new(class, kind)))
                .map(Some)
        }
    }
}

const PUT: &str = "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;";

fn map_compute(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    if name != "forEach" {
        ev.map_writable(h)?;
    }
    let h = &ev.map_target(h)?;
    let (a, f) = (arg(args, 1), arg(args, 2));
    if name == "forEach" || name == "replaceAll" {
        ev.object_id(&a)?;
        let slots = map(h, |m| m.order())?;
        for slot in slots {
            let Some((k, v)) = map(h, |m| m.entry(slot))? else {
                return ev.throw_java("Ljava/util/ConcurrentModificationException;", None);
            };
            if name == "forEach" {
                let desc = "(Ljava/lang/Object;Ljava/lang/Object;)V";
                ev.java_call(&a, "accept", desc, &[k, v])?;
            } else {
                let new = ev.apply(&a, &[k, v])?;
                map(h, |m| {
                    if let Some(Some(s)) = m.slots.get_mut(slot) {
                        s.value = new;
                    }
                })?;
            }
        }
        return void();
    }
    ev.map_writable(h)?;
    let old = ev.map_get(h, &a)?.filter(|v| !v.is_null());
    let new = match name {
        "computeIfAbsent" => {
            if let Some(v) = old {
                return Ok(Some(v));
            }
            let v = ev.apply(&f, std::slice::from_ref(&a))?;
            if v.is_null() {
                return some(None);
            }
            v
        }
        "computeIfPresent" => {
            let Some(v) = old else {
                return some(None);
            };
            ev.apply(&f, &[a.clone(), v])?
        }
        "compute" => ev.apply(&f, &[a.clone(), old.unwrap_or(EvalValue::Null)])?,
        _ => {
            // merge(key, value, function)
            if f.is_null() {
                return ev.throw_java(NPE, None);
            }
            match old {
                Some(v) => ev.apply(&arg(args, 3), &[v, f])?,
                None => f,
            }
        }
    };
    if new.is_null() {
        ev.map_remove(h, &a)?;
        return some(None);
    }
    ev.map_put(h, a, new.clone())?;
    Ok(Some(new))
}

fn map_object(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let entries = ev.map_entries(&EvalValue::Ref(id))?;
    match name {
        "toString" => {
            let mut out: Vec<u16> = vec![u16::from(b'{')];
            for (i, (k, v)) in entries.iter().enumerate() {
                if i > 0 {
                    out.extend([u16::from(b','), u16::from(b' ')]);
                }
                for (j, part) in [k, v].into_iter().enumerate() {
                    if j > 0 {
                        out.push(u16::from(b'='));
                    }
                    if *part == EvalValue::Ref(id) {
                        out.extend("(this Map)".encode_utf16());
                    } else {
                        out.extend(ev.nested(|ev| ev.display(part))?);
                    }
                }
            }
            out.push(u16::from(b'}'));
            ev.new_units(out).map(Some)
        }
        "hashCode" => {
            let mut sum = 0i32;
            for (k, v) in &entries {
                sum = sum.wrapping_add(ev.java_hash(k)? ^ ev.java_hash(v)?);
            }
            ret_int(sum)
        }
        "equals" => {
            let other = arg(args, 1);
            if other == EvalValue::Ref(id) {
                return ret_bool(true);
            }
            if other.is_null() || !ev.instance_of(&other, "Ljava/util/Map;")? {
                return ret_bool(false);
            }
            let h = ev.map_of(&EvalValue::Ref(id))?;
            let same = ev.nested(|ev| ev.map_holds(&other, &entries));
            if map(&h, |m| m.layout == Layout::Concurrent)? {
                return ret_bool(same?);
            }
            // `AbstractMap.equals` takes a key or value the other map cannot have as a difference.
            let same = ev
                .catch_java(same, "Ljava/lang/ClassCastException;")
                .map(|same| same.unwrap_or(false));
            ret_bool(ev.catch_java(same, NPE)?.unwrap_or(false))
        }
        _ => {
            // clone(): the entries, copied into a table sized for them.
            let mut copy = map(h, |m| m.clone())?;
            let n = copy.len;
            copy.clear();
            copy.table = Vec::new();
            copy.capacity = 16;
            copy.reserve(n);
            copy.mods = 0;
            let copy = ev.new_map(copy, entries)?;
            ev.clone_of_own_class(id, copy).map(Some)
        }
    }
}

// ---------------------------------------------------------------------------
// TreeMap
// ---------------------------------------------------------------------------

/// The slot at the edge or next to `key` that navigation method `what` names.
pub(crate) fn navigate(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
    what: &str,
    key: &EvalValue,
) -> EvalResult<Option<usize>> {
    let order = map(h, |m| m.table.first().cloned().unwrap_or_default())?;
    if what.contains("irst") {
        return Ok(order.first().copied());
    }
    if what.contains("ast") {
        return Ok(order.last().copied());
    }
    let (found, at) = match ev.map_probe(h, key)? {
        Ok((slot, _)) => (true, order.iter().position(|&s| s == slot).unwrap_or(0)),
        Err((_, at)) => (false, at),
    };
    let i = if what.starts_with("lower") {
        at.checked_sub(1)
    } else if what.starts_with("floor") {
        if found { Some(at) } else { at.checked_sub(1) }
    } else if what.starts_with("higher") {
        Some(at + usize::from(found))
    } else {
        Some(at)
    };
    Ok(i.and_then(|i| order.get(i).copied()))
}

/// The bounds of a `head`, `tail` or `sub` range call: its keys, each with its inclusiveness.
type Bounds = (Option<(EvalValue, bool)>, Option<(EvalValue, bool)>);

fn bounds(name: &str, desc: &str, args: &[EvalValue]) -> EvalResult<Bounds> {
    let flags = desc.contains('Z');
    Ok(if name.starts_with("head") {
        (None, Some((arg(args, 1), flags && int(args, 2)? != 0)))
    } else if name.starts_with("tail") {
        (Some((arg(args, 1), !flags || int(args, 2)? != 0)), None)
    } else if flags {
        (
            Some((arg(args, 1), int(args, 2)? != 0)),
            Some((arg(args, 3), int(args, 4)? != 0)),
        )
    } else {
        (Some((arg(args, 1), true)), Some((arg(args, 2), false)))
    })
}

/// A copy of the entries of `m` a range or `descending` call selects, as a view of it.
pub(crate) fn range_view(
    ev: &mut Evaluator<'_, '_>,
    m: &EvalValue,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<EvalValue> {
    let h = ev.map_of(m)?;
    let (mut entries, cmp, mods) = map(&h, |m| (m.entries(), m.comparator.clone(), m.mods))?;
    let mut view = JMap::sorted(cmp.clone());
    if name.starts_with("descending") {
        entries.reverse();
        view.comparator = ev.new_reverse_order(&cmp)?;
    } else {
        let (lo, hi) = bounds(name, desc, args)?;
        let mut kept = Vec::new();
        for (k, v) in entries {
            if let Some((b, inclusive)) = &lo {
                let c = ev.java_compare(&cmp, &k, b)?;
                if c < 0 || (c == 0 && !inclusive) {
                    continue;
                }
            }
            if let Some((b, inclusive)) = &hi {
                let c = ev.java_compare(&cmp, &k, b)?;
                if c > 0 || (c == 0 && !inclusive) {
                    continue;
                }
            }
            kept.push((k, v));
        }
        entries = kept;
    }
    // The entries are in order already: each goes to the end.
    view.view_of = Some((m.clone(), mods));
    for (i, (k, v)) in entries.into_iter().enumerate() {
        view.insert(0, k, v, i);
    }
    ev.alloc_native(make_native(view))
}

fn tree_call(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    ev.map_current(h)?;
    let this = EvalValue::Ref(id);
    if desc.ends_with("Map;") {
        return range_view(ev, &this, name, desc, args).map(Some);
    }
    if name == "comparator" {
        return map(h, |m| Some(m.comparator.clone()));
    }
    let slot = navigate(ev, h, name, &arg(args, 1))?;
    if desc.ends_with("Map$Entry;") {
        let Some(slot) = slot else {
            return some(None);
        };
        let (key, value) = map(h, |m| m.entry(slot))?.unwrap_or((EvalValue::Null, EvalValue::Null));
        if name.starts_with("poll") {
            ev.map_remove_slot(h, slot)?;
        }
        let e = Entry {
            class: "Ljava/util/AbstractMap$SimpleImmutableEntry;",
            at: None,
            key,
            value,
            frozen: true,
        };
        return ev.alloc_native(make_native(e)).map(Some);
    }
    match slot {
        Some(slot) => map(h, |m| m.entry(slot).map(|e| e.0)),
        None if matches!(name, "firstKey" | "lastKey") => ev.throw_java(NO_SUCH, None),
        None => some(None),
    }
}

// ---------------------------------------------------------------------------
// ArrayMap
// ---------------------------------------------------------------------------

fn array_map_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let order = map(h, |m| m.table.first().cloned().unwrap_or_default())?;
    if name == "indexOfKey" {
        let slot = ev.map_find(h, &arg(args, 1))?;
        let at = slot.and_then(|s| order.iter().position(|&i| i == s));
        return ret_int(at.map_or(-1, |i| i as i32));
    }
    let i = int(args, 1)?;
    let Some(&slot) = usize::try_from(i).ok().and_then(|i| order.get(i)) else {
        let msg = format!("length={}; index={i}", order.len());
        return ev.throw_java("Ljava/lang/ArrayIndexOutOfBoundsException;", Some(&msg));
    };
    match name {
        "keyAt" => map(h, |m| m.entry(slot).map(|e| e.0)),
        "valueAt" => map(h, |m| m.entry(slot).map(|e| e.1)),
        "removeAt" => some(map(h, |m| m.remove(slot))?),
        _ => {
            let new = arg(args, 2);
            some(map(h, |m| {
                let s = m.slots.get_mut(slot)?.as_mut()?;
                Some(std::mem::replace(&mut s.value, new))
            })?)
        }
    }
}

// ---------------------------------------------------------------------------
// Map.Entry
// ---------------------------------------------------------------------------

/// The entry's key and its value now.
pub(crate) fn entry_parts(
    ev: &Evaluator<'_, '_>,
    h: &NativeHandle,
) -> EvalResult<(EvalValue, EvalValue)> {
    let (at, key, value) = with::<Entry, _>(h, |e| (e.at.clone(), e.key.clone(), e.value.clone()))?;
    if let Some((m, slot, seq)) = at {
        if let Some(m) = ev.native_of::<JMap>(&m) {
            let live = map(&m, |m| {
                (m.access_order || m.seq_of(slot) == seq)
                    .then(|| m.entry(slot))
                    .flatten()
            })?;
            if let Some((_, v)) = live {
                return Ok((key, v));
            }
        }
    }
    Ok((key, value))
}

fn entry_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let (key, value) = entry_parts(ev, h)?;
    match name {
        "getKey" => Ok(Some(key)),
        "getValue" => Ok(Some(value)),
        "setValue" => {
            let new = arg(args, 1);
            let (at, frozen) = with::<Entry, _>(h, |e| {
                if !e.frozen {
                    e.value = new.clone();
                }
                (e.at.clone(), e.frozen)
            })?;
            if frozen {
                return ev.throw_java(UNSUPPORTED, None);
            }
            if let Some((m, slot, seq)) = at {
                if let Some(m) = ev.native_of::<JMap>(&m) {
                    map(&m, |m| {
                        if m.seq_of(slot) == seq {
                            if let Some(Some(s)) = m.slots.get_mut(slot) {
                                s.value = new;
                            }
                        }
                    })?;
                }
            }
            Ok(Some(value))
        }
        "toString" => {
            let mut out = ev.display(&key)?;
            out.push(u16::from(b'='));
            out.extend(ev.display(&value)?);
            ev.new_units(out).map(Some)
        }
        "hashCode" => ret_int(ev.java_hash(&key)? ^ ev.java_hash(&value)?),
        _ => {
            let other = arg(args, 1);
            let (k, v) = if let Some(o) = ev.native_of::<Entry>(&other) {
                entry_parts(ev, &o)?
            } else if !other.is_null() && ev.instance_of(&other, "Ljava/util/Map$Entry;")? {
                let mut part = |name: &str| {
                    ev.java_call(&other, name, "()Ljava/lang/Object;", &[])
                        .map(|v| v.unwrap_or(EvalValue::Null))
                };
                (part("getKey")?, part("getValue")?)
            } else {
                return ret_bool(false);
            };
            ret_bool(ev.java_equals(&key, &k)? && ev.java_equals(&value, &v)?)
        }
    }
}

fn entry_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
    class: &'static str,
) -> EvalResult<()> {
    ev.charge(1)?;
    let (key, value) = if desc == "(Ljava/util/Map$Entry;)V" {
        let src = arg(args, 1);
        ev.object_id(&src)?;
        match ev.native_of::<Entry>(&src) {
            Some(h) => entry_parts(ev, &h)?,
            None => return refuse(Reason::Unmodelled, "Map.Entry of another implementation"),
        }
    } else {
        (arg(args, 1), arg(args, 2))
    };
    ev.init_native_obj(
        recv,
        make_native(Entry {
            class,
            at: None,
            key,
            value,
            frozen: class.contains("Immutable"),
        }),
    )
}

fn freeze(ev: &mut Evaluator<'_, '_>, class: &'static str, mut m: JMap) -> EvalResult<EvalValue> {
    m.class = class;
    m.frozen = true;
    ev.alloc_native(make_native(m))
}

pub(super) fn empty_map(ev: &mut Evaluator<'_, '_>) -> EvalResult<EvalValue> {
    freeze(ev, "Ljava/util/Collections$EmptyMap;", JMap::linked())
}

pub(super) fn singleton_map(
    ev: &mut Evaluator<'_, '_>,
    k: EvalValue,
    v: EvalValue,
) -> EvalResult<EvalValue> {
    let mut m = JMap::linked();
    let hash = ev.java_hash(&k)?;
    m.insert(hash, k, v, 0);
    freeze(ev, "Ljava/util/Collections$SingletonMap;", m)
}

/// `Collections.unmodifiableMap(m)`.
pub(super) fn unmodifiable_map(ev: &mut Evaluator<'_, '_>, m: &EvalValue) -> EvalResult<EvalValue> {
    let mut wrapper = JMap::linked();
    wrapper.delegate = Some(ev.map_of(m)?);
    freeze(ev, "Ljava/util/Collections$UnmodifiableMap;", wrapper)
}

// ---------------------------------------------------------------------------
// The classes
// ---------------------------------------------------------------------------

pub static ALL_CLASSES: &[&ClassDef] = &[
    &MAP,
    &ABSTRACT_MAP,
    &HASH_MAP,
    &LINKED_HASH_MAP,
    &CONCURRENT_HASH_MAP,
    &WEAK_HASH_MAP,
    &IDENTITY_HASH_MAP,
    &ENUM_MAP,
    &HASHTABLE,
    &TREE_MAP,
    &ARRAY_MAP,
    &EMPTY_MAP,
    &SINGLETON_MAP,
    &UNMODIFIABLE_MAP,
    &HASH_MAP_NODE,
    &SIMPLE_ENTRY,
    &SIMPLE_IMMUTABLE_ENTRY,
];

class! {
    /// Every modelled map answers these.
    MAP = "Ljava/util/Map;" extends "" implements [];
    fn "size" "()I" => map_basic;
    fn "isEmpty" "()Z" => map_basic;
    fn "get" | "remove" "(Ljava/lang/Object;)Ljava/lang/Object;" => map_basic;
    fn "getOrDefault" | "put" | "putIfAbsent" | "replace" "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;" => map_basic;
    fn "containsKey" | "containsValue" "(Ljava/lang/Object;)Z" => map_basic;
    fn "putAll" "(Ljava/util/Map;)V" => map_basic;
    fn "remove" "(Ljava/lang/Object;Ljava/lang/Object;)Z" => map_basic;
    fn "replace" "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Z" => map_basic;
    fn "clear" "()V" => map_basic;
    fn "keySet" | "entrySet" "()Ljava/util/Set;" => map_basic;
    fn "values" "()Ljava/util/Collection;" => map_basic;
    fn "forEach" "(Ljava/util/function/BiConsumer;)V" => map_compute;
    fn "replaceAll" "(Ljava/util/function/BiFunction;)V" => map_compute;
    fn "computeIfAbsent" "(Ljava/lang/Object;Ljava/util/function/Function;)Ljava/lang/Object;" => map_compute;
    fn "computeIfPresent" | "compute" "(Ljava/lang/Object;Ljava/util/function/BiFunction;)Ljava/lang/Object;" => map_compute;
    fn "merge" "(Ljava/lang/Object;Ljava/lang/Object;Ljava/util/function/BiFunction;)Ljava/lang/Object;" => map_compute;
    fn "toString" "()Ljava/lang/String;" => map_object;
    fn "hashCode" "()I" => map_object;
    fn "equals" "(Ljava/lang/Object;)Z" => map_object;
    fn "clone" "()Ljava/lang/Object;" => map_object;
}

class! {
    ABSTRACT_MAP = "Ljava/util/AbstractMap;" extends "Ljava/lang/Object;" implements ["Ljava/util/Map;"];
}

fn hash_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    map_init(ev, recv, desc, args, JMap::hash())
}

class! {
    HASH_MAP = "Ljava/util/HashMap;" extends "Ljava/util/AbstractMap;"
        implements ["Ljava/util/Map;", "Ljava/lang/Cloneable;", "Ljava/io/Serializable;"];
    new "()V" => hash_init;
    new "(I)V" => hash_init;
    new "(IF)V" => hash_init;
    new "(Ljava/util/Map;)V" => hash_init;
}

fn linked_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    map_init(ev, recv, desc, args, JMap::linked())
}

class! {
    LINKED_HASH_MAP = "Ljava/util/LinkedHashMap;" extends "Ljava/util/HashMap;" implements ["Ljava/util/Map;"];
    new "()V" => linked_init;
    new "(I)V" => linked_init;
    new "(IF)V" => linked_init;
    new "(IFZ)V" => linked_init;
    new "(Ljava/util/Map;)V" => linked_init;
}

fn concurrent_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let m = JMap::new(
        "Ljava/util/concurrent/ConcurrentHashMap;",
        Layout::Concurrent,
    );
    map_init(ev, recv, desc, args, m)
}

fn enumerate(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let entries = map(h, |m| m.entries())?;
    let items = entries
        .into_iter()
        .map(|(k, v)| if name == "keys" { k } else { v })
        .collect();
    ev.new_enumeration(items).map(Some)
}

class! {
    CONCURRENT_HASH_MAP = "Ljava/util/concurrent/ConcurrentHashMap;" extends "Ljava/util/AbstractMap;"
        implements ["Ljava/util/concurrent/ConcurrentMap;", "Ljava/io/Serializable;"];
    new "()V" => concurrent_init;
    new "(I)V" => concurrent_init;
    new "(IF)V" => concurrent_init;
    new "(IFI)V" => concurrent_init;
    new "(Ljava/util/Map;)V" => concurrent_init;
    fn "keySet" "()Ljava/util/concurrent/ConcurrentHashMap$KeySetView;" => map_basic;
    fn "contains" "(Ljava/lang/Object;)Z" => map_basic;
    fn "keys" | "elements" "()Ljava/util/Enumeration;" => enumerate;
}

fn weak_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let m = JMap::new("Ljava/util/WeakHashMap;", Layout::Hash);
    map_init(ev, recv, desc, args, m)
}

class! {
    /// `WeakHashMap`, in the order of a `HashMap`. No key is ever collected.
    WEAK_HASH_MAP = "Ljava/util/WeakHashMap;" extends "Ljava/util/AbstractMap;" implements ["Ljava/util/Map;"];
    new "()V" => weak_init;
    new "(I)V" => weak_init;
    new "(IF)V" => weak_init;
    new "(Ljava/util/Map;)V" => weak_init;
}

fn identity_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let mut m = JMap::new("Ljava/util/IdentityHashMap;", Layout::Hash);
    m.identity = true;
    map_init(ev, recv, desc, args, m)
}

fn by_value(
    _: &mut Evaluator<'_, '_>,
    _: ObjId,
    _: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    refuse(Reason::Unmodelled, "IdentityHashMap by its values")
}

class! {
    /// `IdentityHashMap`. Its order follows the identity hashes, which vary on a device too.
    IDENTITY_HASH_MAP = "Ljava/util/IdentityHashMap;" extends "Ljava/util/AbstractMap;"
        implements ["Ljava/util/Map;", "Ljava/io/Serializable;", "Ljava/lang/Cloneable;"];
    new "()V" => identity_init;
    new "(I)V" => identity_init;
    new "(Ljava/util/Map;)V" => identity_init;
    // These compare the values by reference as well.
    fn "containsValue" "(Ljava/lang/Object;)Z" => by_value;
    fn "equals" "(Ljava/lang/Object;)Z" => by_value;
    fn "hashCode" "()I" => by_value;
}

fn enum_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let m = JMap::new("Ljava/util/EnumMap;", Layout::Sorted);
    let desc = if desc == "(Ljava/lang/Class;)V" {
        ev.object_id_or_class(&arg(args, 1))?;
        "()V"
    } else {
        "(Ljava/util/Map;)V"
    };
    map_init(ev, recv, desc, args, m)
}

class! {
    /// `EnumMap`: the constants compare by their ordinals.
    ENUM_MAP = "Ljava/util/EnumMap;" extends "Ljava/util/AbstractMap;"
        implements ["Ljava/lang/Cloneable;", "Ljava/io/Serializable;"];
    new "(Ljava/lang/Class;)V" => enum_init;
    new "(Ljava/util/EnumMap;)V" => enum_init;
    new "(Ljava/util/Map;)V" => enum_init;
    fn "put" "(Ljava/lang/Enum;Ljava/lang/Object;)Ljava/lang/Object;" => map_basic;
    fn "clone" "()Ljava/util/EnumMap;" => map_object;
}

fn table_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let m = JMap::new("Ljava/util/Hashtable;", Layout::Table);
    map_init(ev, recv, desc, args, m)
}

class! {
    HASHTABLE = "Ljava/util/Hashtable;" extends "Ljava/util/Dictionary;"
        implements ["Ljava/util/Map;", "Ljava/lang/Cloneable;", "Ljava/io/Serializable;"];
    new "()V" => table_init;
    new "(I)V" => table_init;
    new "(IF)V" => table_init;
    new "(Ljava/util/Map;)V" => table_init;
    fn "contains" "(Ljava/lang/Object;)Z" => map_basic;
    fn "keys" | "elements" "()Ljava/util/Enumeration;" => enumerate;
}

fn tree_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    map_init(ev, recv, desc, args, JMap::sorted(EvalValue::Null))
}

class! {
    TREE_MAP = "Ljava/util/TreeMap;" extends "Ljava/util/AbstractMap;"
        implements ["Ljava/util/NavigableMap;", "Ljava/lang/Cloneable;", "Ljava/io/Serializable;"];
    new "()V" => tree_init;
    new "(Ljava/util/Comparator;)V" => tree_init;
    new "(Ljava/util/Map;)V" => tree_init;
    new "(Ljava/util/SortedMap;)V" => tree_init;
    fn "comparator" "()Ljava/util/Comparator;" => tree_call;
    fn "firstKey" | "lastKey" "()Ljava/lang/Object;" => tree_call;
    fn "lowerKey" | "floorKey" | "ceilingKey" | "higherKey" "(Ljava/lang/Object;)Ljava/lang/Object;" => tree_call;
    fn "firstEntry" | "lastEntry" | "pollFirstEntry" | "pollLastEntry" "()Ljava/util/Map$Entry;" => tree_call;
    fn "lowerEntry" | "floorEntry" | "ceilingEntry" | "higherEntry" "(Ljava/lang/Object;)Ljava/util/Map$Entry;" => tree_call;
    fn "headMap" | "tailMap" "(Ljava/lang/Object;)Ljava/util/SortedMap;" => tree_call;
    fn "headMap" | "tailMap" "(Ljava/lang/Object;Z)Ljava/util/NavigableMap;" => tree_call;
    fn "subMap" "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/SortedMap;" => tree_call;
    fn "subMap" "(Ljava/lang/Object;ZLjava/lang/Object;Z)Ljava/util/NavigableMap;" => tree_call;
    fn "descendingMap" "()Ljava/util/NavigableMap;" => tree_call;
    fn "navigableKeySet" "()Ljava/util/NavigableSet;" => map_basic;
}

fn array_map_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    map_init(ev, recv, desc, args, JMap::array())
}

class! {
    ARRAY_MAP = "Landroid/util/ArrayMap;" extends "Ljava/lang/Object;" implements ["Ljava/util/Map;"];
    new "()V" => array_map_init;
    new "(I)V" => array_map_init;
    new "(Landroid/util/ArrayMap;)V" => array_map_init;
    fn "keyAt" | "valueAt" | "removeAt" "(I)Ljava/lang/Object;" => array_map_call;
    fn "setValueAt" "(ILjava/lang/Object;)Ljava/lang/Object;" => array_map_call;
    fn "indexOfKey" "(Ljava/lang/Object;)I" => array_map_call;
    fn "putAll" "(Landroid/util/ArrayMap;)V" => map_basic;
    fn "ensureCapacity" "(I)V" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        void()
    };
}

class! {
    EMPTY_MAP = "Ljava/util/Collections$EmptyMap;" extends "Ljava/util/AbstractMap;" implements ["Ljava/io/Serializable;"];
}

class! {
    SINGLETON_MAP = "Ljava/util/Collections$SingletonMap;" extends "Ljava/util/AbstractMap;" implements ["Ljava/io/Serializable;"];
}

class! {
    UNMODIFIABLE_MAP = "Ljava/util/Collections$UnmodifiableMap;" extends "Ljava/util/AbstractMap;" implements ["Ljava/io/Serializable;"];
}

class! {
    HASH_MAP_NODE = "Ljava/util/HashMap$Node;" extends "Ljava/lang/Object;" implements ["Ljava/util/Map$Entry;"];
    fn "getKey" | "getValue" "()Ljava/lang/Object;" => entry_call;
    fn "setValue" "(Ljava/lang/Object;)Ljava/lang/Object;" => entry_call;
    fn "toString" "()Ljava/lang/String;" => entry_call;
    fn "hashCode" "()I" => entry_call;
    fn "equals" "(Ljava/lang/Object;)Z" => entry_call;
}

class! {
    SIMPLE_ENTRY = "Ljava/util/AbstractMap$SimpleEntry;" extends "Ljava/util/HashMap$Node;" implements ["Ljava/util/Map$Entry;"];
    new "(Ljava/lang/Object;Ljava/lang/Object;)V" => |ev, recv, desc, args| {
        entry_init(ev, recv, desc, args, "Ljava/util/AbstractMap$SimpleEntry;")
    };
    new "(Ljava/util/Map$Entry;)V" => |ev, recv, desc, args| {
        entry_init(ev, recv, desc, args, "Ljava/util/AbstractMap$SimpleEntry;")
    };
}

class! {
    SIMPLE_IMMUTABLE_ENTRY = "Ljava/util/AbstractMap$SimpleImmutableEntry;" extends "Ljava/util/HashMap$Node;" implements ["Ljava/util/Map$Entry;"];
    new "(Ljava/lang/Object;Ljava/lang/Object;)V" => |ev, recv, desc, args| {
        entry_init(ev, recv, desc, args, "Ljava/util/AbstractMap$SimpleImmutableEntry;")
    };
    new "(Ljava/util/Map$Entry;)V" => |ev, recv, desc, args| {
        entry_init(ev, recv, desc, args, "Ljava/util/AbstractMap$SimpleImmutableEntry;")
    };
}
