//! `java.util` lists, sets, deques and their views and iterators, `Collections` and `Arrays`
//! members that work on them. The maps, which the sets are built on, are in [`super::maps`].

use dexrs_plugin::limits::limits;
use std::collections::VecDeque;

use super::builtins::make_native;
use super::maps::{JMap, NO_SUCH, map, navigate, range_view, table_float};
use super::support::{
    Handled, IAE, IOOBE, ISE, NPE, arg, int, lost_state, ret_bool, ret_int, void, with,
};
use super::{ClassDef, NativeHandle};
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ArrData, EvalValue, Obj, ObjId};

const UNSUPPORTED: &str = "Ljava/lang/UnsupportedOperationException;";
const CONCURRENT: &str = "Ljava/util/ConcurrentModificationException;";

/// A collection object.
#[derive(Debug)]
pub struct Coll {
    class: &'static str,
    kind: Kind,
    /// `modCount`, or the count of the parent a sublist last agreed with.
    mods: u32,
}

/// Where a collection's elements are.
#[derive(Clone, Debug)]
pub(crate) enum Kind {
    /// `ArrayList`, `LinkedList`, `ArrayDeque`, `Vector`, `Stack`.
    List(VecDeque<EvalValue>),
    /// `PriorityQueue`: a binary heap and its comparator.
    Heap(Vec<EvalValue>, EvalValue),
    /// `Arrays.asList`: writes go to the array, which fixes the size.
    Array(EvalValue),
    /// `List.subList`.
    Sub {
        of: EvalValue,
        from: usize,
        len: usize,
    },
    /// The keys of a map: `HashSet`, `TreeSet`, ..., or a map's key set (`view`).
    Set { map: EvalValue, view: bool },
    /// `Map.values()`.
    Values(EvalValue),
    /// `Map.entrySet()`.
    Entries(EvalValue),
    /// `Collections.unmodifiable...`: reads another collection.
    Fixed(EvalValue),
    /// `emptyList`, `singletonList`, `List.of`, `nCopies`.
    Frozen(Vec<EvalValue>),
}

native_object!(Coll, s => s.class);

impl Coll {
    pub(crate) fn new(class: &'static str, kind: Kind) -> Self {
        Self {
            class,
            kind,
            mods: 0,
        }
    }
}

fn kind(h: &NativeHandle) -> EvalResult<Kind> {
    with::<Coll, _>(h, |c| match &c.kind {
        // The elements stay where they are; only views are followed.
        Kind::List(_) => Kind::List(VecDeque::new()),
        Kind::Heap(_, cmp) => Kind::Heap(Vec::new(), cmp.clone()),
        Kind::Frozen(_) => Kind::Frozen(Vec::new()),
        other => other.clone(),
    })
}

/// Runs `f` on the elements of an `ArrayList`-like object and counts a structural change.
fn change<R>(h: &NativeHandle, f: impl FnOnce(&mut VecDeque<EvalValue>) -> R) -> EvalResult<R> {
    with::<Coll, _>(h, |c| match &mut c.kind {
        Kind::List(v) => {
            c.mods = c.mods.wrapping_add(1);
            Some(f(v))
        }
        _ => None,
    })?
    .ok_or_else(lost_state)
}

impl Evaluator<'_, '_> {
    /// An `ArrayList` of `items`.
    pub(crate) fn new_list(&mut self, items: Vec<EvalValue>) -> EvalResult<EvalValue> {
        self.new_coll("Ljava/util/ArrayList;", Kind::List(items.into()))
    }

    pub(crate) fn new_coll(&mut self, class: &'static str, kind: Kind) -> EvalResult<EvalValue> {
        self.alloc_native(make_native(Coll::new(class, kind)))
    }

    /// An `Enumeration` over `items`.
    pub(crate) fn new_enumeration(&mut self, items: Vec<EvalValue>) -> EvalResult<EvalValue> {
        self.alloc_native(make_native(Iter {
            class: "Ljava/util/Collections$Enumeration;",
            of: None,
            items: Some(items),
            pos: 0,
            last: None,
            mods: 0,
            backwards: false,
        }))
    }

    pub(crate) fn new_reverse_order(&mut self, cmp: &EvalValue) -> EvalResult<EvalValue> {
        self.alloc_native(make_native(Order::Reverse(cmp.clone())))
    }

    /// A member an app's subclass of `AbstractCollection`, `AbstractList` or `AbstractSet` inherits.
    fn skeleton_call(
        &mut self,
        id: ObjId,
        list: bool,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Handled {
        self.charge(1)?;
        let (this, a) = (EvalValue::Ref(id), arg(args, 1));
        // What the subclass has to define itself.
        if matches!(name, "size" | "get") || (name == "iterator" && !list) {
            return refuse(Reason::Unmodelled, "abstract collection member");
        }
        if matches!(name, "add" | "set") || (name == "remove" && desc.starts_with("(I)")) {
            if name == "add" && list && desc == "(Ljava/lang/Object;)Z" {
                let at = EvalValue::I32(self.java_call_int(&this, "size", "()I", &[])?);
                self.java_call(&this, "add", "(ILjava/lang/Object;)V", &[at, a])?;
                return ret_bool(true);
            }
            return self.throw_java(UNSUPPORTED, None);
        }
        if name == "addAll" && desc.starts_with("(Ljava/util/Collection;)") {
            let mut changed = false;
            for x in self.coll_items(&a)? {
                changed |= self.java_call_int(&this, "add", "(Ljava/lang/Object;)Z", &[x])? != 0;
            }
            return ret_bool(changed);
        }
        // An `iterator()` may itself ask these, so they go through the member Java's do.
        if name == "isEmpty" {
            return ret_bool(self.java_call_int(&this, "size", "()I", &[])? == 0);
        }
        if name == "containsAll" {
            for x in self.coll_items(&a)? {
                if self.java_call_int(&this, "contains", "(Ljava/lang/Object;)Z", &[x])? == 0 {
                    return ret_bool(false);
                }
            }
            return ret_bool(true);
        }
        if name == "equals" && list && a == this {
            return ret_bool(true);
        }
        if !matches!(
            name,
            "contains"
                | "toArray"
                | "forEach"
                | "toString"
                | "hashCode"
                | "equals"
                | "indexOf"
                | "lastIndexOf"
                | "iterator"
                | "listIterator"
        ) || (!list && matches!(name, "hashCode" | "equals"))
        {
            return refuse(Reason::Unmodelled, "inherited collection member");
        }
        let items = if list {
            let n = self.java_call_int(&this, "size", "()I", &[])?;
            if n as usize > limits().collection_items {
                return refuse(Reason::Budget, "collection item limit exceeded");
            }
            (0..n)
                .map(|i| {
                    let at = [EvalValue::I32(i)];
                    let x = self.java_call(&this, "get", "(I)Ljava/lang/Object;", &at)?;
                    Ok(x.unwrap_or(EvalValue::Null))
                })
                .collect::<EvalResult<Vec<_>>>()?
        } else {
            self.iterate(&this)?
        };
        // The rest reads the elements only, as any list does.
        let copy = self.new_list(items)?;
        self.java_call(&copy, name, desc, args.get(1..).unwrap_or(&[]))
    }

    /// Collection `v` with any unmodifiable wrappers taken off.
    pub(super) fn unwrapped(&mut self, v: &EvalValue) -> EvalResult<EvalValue> {
        self.object_id(v)?;
        let mut v = v.clone();
        while let Some(h) = self.native_of::<Coll>(&v) {
            let Kind::Fixed(inner) = kind(&h)? else {
                break;
            };
            self.charge(1)?;
            v = inner;
        }
        Ok(v)
    }

    /// The handle of the [`unwrapped`](Self::unwrapped) `v`, `None` for a program's own
    /// collection. A member asked of that one goes to the unwrapped value: the wrapper would
    /// ask itself.
    fn coll_of(&mut self, v: &EvalValue) -> EvalResult<Option<NativeHandle>> {
        let v = self.unwrapped(v)?;
        Ok(self.native_of::<Coll>(&v))
    }

    /// The elements of any `Collection` (or `Iterable`), in iteration order.
    pub(crate) fn coll_items(&mut self, v: &EvalValue) -> EvalResult<Vec<EvalValue>> {
        let Some(h) = self.coll_of(v)? else {
            let own = self.unwrapped(v)?;
            return self.iterate(&own);
        };
        let items = match kind(&h)? {
            Kind::List(_) => with::<Coll, _>(&h, |c| match &c.kind {
                Kind::List(v) => v.iter().cloned().collect(),
                _ => Vec::new(),
            })?,
            Kind::Heap(..) | Kind::Frozen(_) => with::<Coll, _>(&h, |c| match &c.kind {
                Kind::Heap(v, _) | Kind::Frozen(v) => v.clone(),
                _ => Vec::new(),
            })?,
            Kind::Array(a) => match self.heap.array_of(&a)?.map(|a| &a.data) {
                Some(ArrData::L(v)) => v.clone(),
                _ => return refuse(Reason::Unmodelled, "Arrays.asList array"),
            },
            Kind::Sub { of, from, len } => {
                self.sub_current(&h, &of)?;
                let all = self.nested(|ev| ev.coll_items(&of))?;
                all.into_iter().skip(from).take(len).collect()
            }
            Kind::Set { map: m, .. } => {
                let m = self.map_of(&m)?;
                map(&m, |m| m.entries())?.into_iter().map(|e| e.0).collect()
            }
            Kind::Values(m) => {
                let m = self.map_of(&m)?;
                map(&m, |m| m.entries())?.into_iter().map(|e| e.1).collect()
            }
            Kind::Entries(m) => {
                let mh = self.map_of(&m)?;
                let order = map(&mh, |m| m.order())?;
                order
                    .into_iter()
                    .map(|slot| self.map_entry_object(&m, slot))
                    .collect::<EvalResult<_>>()?
            }
            Kind::Fixed(_) => return Err(lost_state()),
        };
        self.charge(items.len() as u64)?;
        Ok(items)
    }

    /// Runs the iterator of a program's own collection.
    fn iterate(&mut self, v: &EvalValue) -> EvalResult<Vec<EvalValue>> {
        let it = self
            .java_call(v, "iterator", "()Ljava/util/Iterator;", &[])?
            .unwrap_or(EvalValue::Null);
        let mut out = Vec::new();
        while self.java_call_int(&it, "hasNext", "()Z", &[])? != 0 {
            if out.len() >= limits().collection_items {
                return refuse(Reason::Budget, "collection item limit exceeded");
            }
            let next = self.java_call(&it, "next", "()Ljava/lang/Object;", &[])?;
            out.push(next.unwrap_or(EvalValue::Null));
        }
        Ok(out)
    }

    /// The number of elements of `v`.
    pub(crate) fn coll_len(&mut self, v: &EvalValue) -> EvalResult<usize> {
        let Some(h) = self.coll_of(v)? else {
            let own = self.unwrapped(v)?;
            return Ok(self.java_call_int(&own, "size", "()I", &[])?.max(0) as usize);
        };
        match kind(&h)? {
            Kind::List(_) | Kind::Heap(..) | Kind::Frozen(_) => {
                with::<Coll, _>(&h, |c| match &c.kind {
                    Kind::List(v) => v.len(),
                    Kind::Heap(v, _) | Kind::Frozen(v) => v.len(),
                    _ => 0,
                })
            }
            Kind::Array(a) => self.array_len(&a),
            Kind::Sub { of, len, .. } => {
                self.sub_current(&h, &of)?;
                Ok(len)
            }
            Kind::Set { map: m, .. } | Kind::Values(m) | Kind::Entries(m) => {
                let m = self.map_of(&m)?;
                map(&m, |m| m.len())
            }
            Kind::Fixed(_) => Err(lost_state()),
        }
    }

    /// Checks that only this sublist changed its parent.
    fn sub_current(&mut self, h: &NativeHandle, of: &EvalValue) -> EvalResult<()> {
        let now = self.coll_mods(of)?;
        if with::<Coll, _>(h, |c| c.mods)? != now {
            return self.throw_java(CONCURRENT, None);
        }
        Ok(())
    }

    /// `modCount` of the object that holds the elements of `v`.
    pub(super) fn coll_mods(&mut self, v: &EvalValue) -> EvalResult<u32> {
        let Some(h) = self.coll_of(v)? else {
            return Ok(0);
        };
        match kind(&h)? {
            Kind::Sub { of, .. } => self.nested(|ev| ev.coll_mods(&of)),
            Kind::Set { map: m, .. } | Kind::Values(m) | Kind::Entries(m) => {
                let m = self.map_of(&m)?;
                map(&m, |m| m.mods)
            }
            _ => with::<Coll, _>(&h, |c| c.mods),
        }
    }

    /// Element `i` of list `v`, whose length the caller checked.
    fn list_at(&mut self, v: &EvalValue, i: usize) -> EvalResult<EvalValue> {
        let Some(h) = self.coll_of(v)? else {
            let own = self.unwrapped(v)?;
            let i = EvalValue::I32(i as i32);
            return Ok(self
                .java_call(&own, "get", "(I)Ljava/lang/Object;", &[i])?
                .unwrap_or(EvalValue::Null));
        };
        match kind(&h)? {
            Kind::Sub { of, from, .. } => self.nested(|ev| ev.list_at(&of, from + i)),
            Kind::Array(a) => match self.heap.array_of(&a)?.map(|a| &a.data) {
                Some(ArrData::L(v)) => Ok(v.get(i).cloned().unwrap_or(EvalValue::Null)),
                _ => refuse(Reason::Unmodelled, "Arrays.asList array"),
            },
            _ => with::<Coll, _>(&h, |c| match &c.kind {
                Kind::List(v) => v.get(i).cloned(),
                Kind::Heap(v, _) | Kind::Frozen(v) => v.get(i).cloned(),
                _ => None,
            })?
            .ok_or_else(lost_state),
        }
    }

    fn list_set(&mut self, v: &EvalValue, i: usize, x: EvalValue) -> EvalResult<EvalValue> {
        let h = self.coll_mut(v)?;
        match kind(&h)? {
            Kind::Sub { of, from, .. } => self.nested(|ev| ev.list_set(&of, from + i, x)),
            Kind::Array(a) => {
                let old = self.list_at(v, i)?;
                self.array_store(&a, i, x)?;
                Ok(old)
            }
            Kind::List(_) => with::<Coll, _>(&h, |c| match &mut c.kind {
                Kind::List(v) => v.get_mut(i).map(|s| std::mem::replace(s, x)),
                _ => None,
            })?
            .ok_or_else(lost_state),
            _ => self.throw_java(UNSUPPORTED, None),
        }
    }

    fn array_store(&mut self, a: &EvalValue, i: usize, x: EvalValue) -> EvalResult<()> {
        if let ArrData::L(v) = &mut self.heap.array_mut(a)?.data {
            if let Some(slot) = v.get_mut(i) {
                *slot = x;
            }
        }
        Ok(())
    }

    /// The handle of `v` for a change; an unmodifiable collection throws.
    fn coll_mut(&mut self, v: &EvalValue) -> EvalResult<NativeHandle> {
        self.object_id(v)?;
        let Some(h) = self.native_of::<Coll>(v) else {
            return refuse(Reason::Unmodelled, "collection of another implementation");
        };
        match kind(&h)? {
            Kind::Fixed(_) | Kind::Frozen(_) => self.throw_java(UNSUPPORTED, None),
            _ => Ok(h),
        }
    }

    fn list_insert(&mut self, v: &EvalValue, i: usize, x: EvalValue) -> EvalResult<()> {
        let h = self.coll_mut(v)?;
        match kind(&h)? {
            Kind::Sub { of, from, .. } => {
                self.nested(|ev| ev.list_insert(&of, from + i, x))?;
                self.sub_changed(&h, &of, 1)
            }
            Kind::List(_) => {
                let n = change(&h, |v| {
                    if v.len() < limits().collection_items {
                        v.insert(i.min(v.len()), x);
                        Some(v.len())
                    } else {
                        None
                    }
                })?;
                match n {
                    // What the elements after (or before) `i` cost to move.
                    Some(n) => self.charge(i.min(n - i.min(n)) as u64 / 64),
                    None => refuse(Reason::Budget, "collection item limit exceeded"),
                }
            }
            _ => self.throw_java(UNSUPPORTED, None),
        }
    }

    fn list_remove(&mut self, v: &EvalValue, i: usize) -> EvalResult<EvalValue> {
        let h = self.coll_mut(v)?;
        match kind(&h)? {
            Kind::Sub { of, from, .. } => {
                let x = self.nested(|ev| ev.list_remove(&of, from + i))?;
                self.sub_changed(&h, &of, -1)?;
                Ok(x)
            }
            Kind::List(_) => {
                let (x, n) = change(&h, |v| (v.remove(i), v.len()))?;
                self.charge(i.min(n.saturating_sub(i)) as u64 / 64)?;
                x.ok_or_else(lost_state)
            }
            _ => self.throw_java(UNSUPPORTED, None),
        }
    }

    fn sub_changed(&mut self, h: &NativeHandle, of: &EvalValue, by: isize) -> EvalResult<()> {
        let mods = self.coll_mods(of)?;
        with::<Coll, _>(h, |c| {
            c.mods = mods;
            if let Kind::Sub { len, .. } = &mut c.kind {
                *len = len.saturating_add_signed(by);
            }
        })
    }

    /// `v.add(x)` of a modelled collection.
    fn coll_add(&mut self, v: &EvalValue, x: EvalValue) -> EvalResult<bool> {
        let h = self.coll_mut(v)?;
        match kind(&h)? {
            Kind::List(_) | Kind::Sub { .. } => {
                self.deque_null(&h, &x)?;
                let n = self.coll_len(v)?;
                self.list_insert(v, n, x)?;
                Ok(true)
            }
            Kind::Heap(..) => {
                self.heap_push(&h, x)?;
                Ok(true)
            }
            Kind::Set {
                map: m,
                view: false,
            } => {
                let m = self.map_of_mut(&m)?;
                if self.map_find(&m, &x)?.is_some() {
                    return Ok(false);
                }
                self.map_put(&m, x, EvalValue::boolean(true))?;
                Ok(true)
            }
            _ => self.throw_java(UNSUPPORTED, None),
        }
    }

    /// `ArrayDeque` holds no null.
    fn deque_null(&mut self, h: &NativeHandle, x: &EvalValue) -> EvalResult<()> {
        if x.is_null() && with::<Coll, _>(h, |c| no_nulls(c.class))? {
            return self.throw_java(NPE, None);
        }
        Ok(())
    }

    /// Whether `v` contains `x`, and where in iteration order.
    fn coll_position(&mut self, v: &EvalValue, x: &EvalValue) -> EvalResult<Option<usize>> {
        for (i, y) in self.coll_items(v)?.iter().enumerate() {
            self.charge(1)?;
            if self.java_equals(x, y)? {
                return Ok(Some(i));
            }
        }
        Ok(None)
    }

    pub(crate) fn coll_contains(&mut self, v: &EvalValue, x: &EvalValue) -> EvalResult<bool> {
        let Some(h) = self.coll_of(v)? else {
            let own = self.unwrapped(v)?;
            let desc = "(Ljava/lang/Object;)Z";
            return Ok(self.java_call_int(&own, "contains", desc, std::slice::from_ref(x))? != 0);
        };
        if let Kind::Set { map: m, .. } = kind(&h)? {
            let m = self.map_of(&m)?;
            return Ok(self.map_find(&m, x)?.is_some());
        }
        Ok(self.coll_position(v, x)?.is_some())
    }

    /// Removes the element at `i` of the iteration order.
    fn remove_nth(&mut self, v: &EvalValue, i: usize) -> EvalResult<()> {
        let h = self.coll_mut(v)?;
        match kind(&h)? {
            Kind::Set { map: m, .. } | Kind::Values(m) | Kind::Entries(m) => {
                let m = self.map_of_mut(&m)?;
                if let Some(slot) = map(&m, |m| m.order().get(i).copied())? {
                    self.map_remove_slot(&m, slot)?;
                }
                Ok(())
            }
            Kind::Heap(..) => self.heap_remove(&h, i),
            _ => self.list_remove(v, i).map(|_| ()),
        }
    }

    fn coll_remove(&mut self, v: &EvalValue, x: &EvalValue) -> EvalResult<bool> {
        let h = self.coll_mut(v)?;
        if let Kind::Set { map: m, .. } = kind(&h)? {
            let m = self.map_of_mut(&m)?;
            let Some(slot) = self.map_find(&m, x)? else {
                return Ok(false);
            };
            self.map_remove_slot(&m, slot)?;
            return Ok(true);
        }
        match self.coll_position(v, x)? {
            Some(i) => {
                self.remove_nth(v, i)?;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// Sorts `items` as the stable merge sort of `List.sort` and `Arrays.sort(Object[])`.
    pub(crate) fn java_sort(
        &mut self,
        mut items: Vec<EvalValue>,
        cmp: &EvalValue,
    ) -> EvalResult<Vec<EvalValue>> {
        let mut width = 1;
        while width < items.len() {
            let mut out = Vec::with_capacity(items.len());
            for run in items.chunks(2 * width) {
                let (a, b) = run.split_at(width.min(run.len()));
                let (mut i, mut j) = (0, 0);
                while let (Some(x), Some(y)) = (a.get(i), b.get(j)) {
                    if self.java_compare(cmp, y, x)? < 0 {
                        out.push(y.clone());
                        j += 1;
                    } else {
                        out.push(x.clone());
                        i += 1;
                    }
                }
                out.extend(a.iter().skip(i).cloned());
                out.extend(b.iter().skip(j).cloned());
            }
            items = out;
            width *= 2;
        }
        Ok(items)
    }

    /// Replaces the elements of list `v`, keeping its size.
    fn list_assign(&mut self, v: &EvalValue, items: Vec<EvalValue>) -> EvalResult<()> {
        self.charge(items.len() as u64)?;
        let h = self.coll_mut(v)?;
        if matches!(kind(&h)?, Kind::List(_)) {
            return with::<Coll, _>(&h, |c| {
                if let Kind::List(v) = &mut c.kind {
                    *v = items.into();
                }
            });
        }
        for (i, x) in items.into_iter().enumerate() {
            self.list_set(v, i, x)?;
        }
        Ok(())
    }

    // PriorityQueue, with the sift order of the JDK (its iteration shows the heap).

    fn heap_push(&mut self, h: &NativeHandle, x: EvalValue) -> EvalResult<()> {
        if x.is_null() {
            return self.throw_java(NPE, None);
        }
        let (mut v, cmp) = heap_take(h)?;
        if v.len() >= limits().collection_items {
            return refuse(Reason::Budget, "collection item limit exceeded");
        }
        let at = v.len();
        v.push(x);
        let out = self.heap_up(&mut v, at, &cmp);
        heap_put(h, v)?;
        out.map(|_| ())
    }

    fn heap_up(&mut self, v: &mut [EvalValue], mut k: usize, cmp: &EvalValue) -> EvalResult<usize> {
        if k == 0 {
            if let Some(x) = v.first().cloned() {
                // The first element is compared with itself for its type.
                self.java_compare(cmp, &x, &x)?;
            }
        }
        while k > 0 {
            let parent = (k - 1) / 2;
            let (Some(x), Some(p)) = (v.get(k).cloned(), v.get(parent).cloned()) else {
                break;
            };
            if self.java_compare(cmp, &x, &p)? >= 0 {
                break;
            }
            v.swap(k, parent);
            k = parent;
        }
        Ok(k)
    }

    fn heap_down(&mut self, v: &mut [EvalValue], mut k: usize, cmp: &EvalValue) -> EvalResult<()> {
        while 2 * k + 1 < v.len() {
            let mut child = 2 * k + 1;
            if let (Some(l), Some(r)) = (v.get(child).cloned(), v.get(child + 1).cloned()) {
                if self.java_compare(cmp, &l, &r)? > 0 {
                    child += 1;
                }
            }
            let (Some(x), Some(c)) = (v.get(k).cloned(), v.get(child).cloned()) else {
                break;
            };
            if self.java_compare(cmp, &x, &c)? <= 0 {
                break;
            }
            v.swap(k, child);
            k = child;
        }
        Ok(())
    }

    fn heap_remove(&mut self, h: &NativeHandle, i: usize) -> EvalResult<()> {
        let (mut v, cmp) = heap_take(h)?;
        let out = (|| {
            if i >= v.len() {
                return Ok(());
            }
            v.swap_remove(i);
            if i < v.len() {
                self.heap_down(&mut v, i, &cmp)?;
                if i > 0 {
                    self.heap_up(&mut v, i, &cmp)?;
                }
            }
            Ok(())
        })();
        heap_put(h, v)?;
        out
    }
}

fn heap_take(h: &NativeHandle) -> EvalResult<(Vec<EvalValue>, EvalValue)> {
    with::<Coll, _>(h, |c| match &mut c.kind {
        Kind::Heap(v, cmp) => Some((std::mem::take(v), cmp.clone())),
        _ => None,
    })?
    .ok_or_else(lost_state)
}

fn heap_put(h: &NativeHandle, items: Vec<EvalValue>) -> EvalResult<()> {
    with::<Coll, _>(h, |c| {
        c.mods = c.mods.wrapping_add(1);
        if let Kind::Heap(v, _) = &mut c.kind {
            *v = items;
        }
    })
}

fn some(v: Option<EvalValue>) -> Handled {
    Ok(Some(v.unwrap_or(EvalValue::Null)))
}

// ---------------------------------------------------------------------------
// Collection
// ---------------------------------------------------------------------------

fn is_list(h: &NativeHandle) -> EvalResult<bool> {
    Ok(matches!(
        kind(h)?,
        Kind::List(_) | Kind::Array(_) | Kind::Sub { .. } | Kind::Frozen(_)
    ) && with::<Coll, _>(h, |c| {
        !matches!(
            c.class,
            "Ljava/util/ArrayDeque;"
                | "Ljava/util/Collections$EmptySet;"
                | "Ljava/util/Collections$SingletonSet;"
        )
    })?)
}

fn is_set(h: &NativeHandle) -> EvalResult<bool> {
    Ok(matches!(kind(h)?, Kind::Set { .. } | Kind::Entries(_))
        || with::<Coll, _>(h, |c| {
            matches!(
                c.class,
                "Ljava/util/Collections$EmptySet;" | "Ljava/util/Collections$SingletonSet;"
            )
        })?)
}

fn coll_basic(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    if let Ok(list) = with::<Skeleton, _>(h, |s| s.0 == "Ljava/util/AbstractList;") {
        return ev.skeleton_call(id, list, name, desc, args);
    }
    ev.charge(1)?;
    let this = EvalValue::Ref(id);
    let a = arg(args, 1);
    match name {
        "size" => ret_int(ev.coll_len(&this)? as i32),
        "isEmpty" | "empty" => ret_bool(ev.coll_len(&this)? == 0),
        "contains" => ret_bool(ev.coll_contains(&this, &a)?),
        "containsAll" => {
            for x in ev.coll_items(&a)? {
                if !ev.coll_contains(&this, &x)? {
                    return ret_bool(false);
                }
            }
            ret_bool(true)
        }
        "add" | "offer" => ret_bool(ev.coll_add(&this, a)?),
        "addAll" if desc.starts_with("(I") => {
            let items = ev.coll_items(&arg(args, 2))?;
            let at = index(ev, &this, int(args, 1)?, 1)?;
            let any = !items.is_empty();
            for (at, x) in (at..).zip(items) {
                ev.list_insert(&this, at, x)?;
            }
            ret_bool(any)
        }
        "addAll" => {
            let items = ev.coll_items(&a)?;
            ev.coll_mut(&this)?;
            // `ArrayList` copies the elements; the abstract classes call `add` for each.
            let own = !is_list(h)?
                && ev.has_program_method_override(&this, "add", "(Ljava/lang/Object;)Z");
            let mut changed = false;
            for x in items {
                changed |= if own {
                    ev.java_call_int(&this, "add", "(Ljava/lang/Object;)Z", &[x])? != 0
                } else {
                    ev.coll_add(&this, x)?
                };
            }
            ret_bool(changed)
        }
        "remove" => ret_bool(ev.coll_remove(&this, &a)?),
        "removeAll" | "retainAll" | "removeIf" => {
            let items = ev.coll_items(&this)?;
            ev.object_id(&a)?;
            ev.coll_mut(&this)?;
            let mut removed = 0;
            for (i, x) in items.iter().enumerate() {
                let drop = match name {
                    "removeIf" => {
                        let desc = "(Ljava/lang/Object;)Z";
                        ev.java_call_int(&a, "test", desc, std::slice::from_ref(x))? != 0
                    }
                    "removeAll" => ev.coll_contains(&a, x)?,
                    _ => !ev.coll_contains(&a, x)?,
                };
                if drop {
                    ev.remove_nth(&this, i - removed)?;
                    removed += 1;
                }
            }
            ret_bool(removed > 0)
        }
        "clear" | "removeAllElements" => {
            let h = ev.coll_mut(&this)?;
            match kind(&h)? {
                Kind::List(_) => change(&h, VecDeque::clear)?,
                Kind::Heap(..) => heap_put(&h, Vec::new())?,
                Kind::Set { map: m, .. } | Kind::Values(m) | Kind::Entries(m) => {
                    ev.java_call(&m, "clear", "()V", &[])?;
                }
                _ => {
                    for i in (0..ev.coll_len(&this)?).rev() {
                        ev.list_remove(&this, i)?;
                    }
                }
            }
            void()
        }
        "forEach" => {
            ev.object_id(&a)?;
            let mods = ev.coll_mods(&this)?;
            for x in ev.coll_items(&this)? {
                ev.java_call(&a, "accept", "(Ljava/lang/Object;)V", &[x])?;
                if ev.coll_mods(&this)? != mods {
                    return ev.throw_java(CONCURRENT, None);
                }
            }
            void()
        }
        "clone" => {
            let items = ev.coll_items(&this)?;
            let copy = match kind(h)? {
                Kind::Set { map: m, .. } => {
                    let m = ev
                        .java_call(&m, "clone", "()Ljava/lang/Object;", &[])?
                        .unwrap_or(EvalValue::Null);
                    Kind::Set {
                        map: m,
                        view: false,
                    }
                }
                Kind::Heap(_, cmp) => Kind::Heap(items, cmp),
                _ => Kind::List(items.into()),
            };
            let class = with::<Coll, _>(h, |c| c.class)?;
            let copy = ev.new_coll(class, copy)?;
            ev.clone_of_own_class(id, copy).map(Some)
        }
        _ => ev.throw_java(UNSUPPORTED, None),
    }
}

fn coll_to_array(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    if let Ok(list) = with::<Skeleton, _>(h, |s| s.0 == "Ljava/util/AbstractList;") {
        return ev.skeleton_call(id, list, name, desc, args);
    }
    ev.charge(1)?;
    let items = ev.coll_items(&EvalValue::Ref(id))?;
    if desc == "()[Ljava/lang/Object;" {
        return ev
            .heap
            .array("[Ljava/lang/Object;", ArrData::L(items))
            .map(Some);
    }
    let target = arg(args, 1);
    let room = ev.array_len(&target)?;
    let ty = match ev.heap.array_of(&target)? {
        Some(a) if matches!(a.data, ArrData::L(_)) => std::rc::Rc::clone(&a.ty),
        _ => return refuse(Reason::Unmodelled, "toArray target"),
    };
    let element = ty.get(1..).unwrap_or("Ljava/lang/Object;").to_owned();
    for x in &items {
        if !x.is_null() && element != "Ljava/lang/Object;" && !ev.instance_of(x, &element)? {
            return ev.throw_java("Ljava/lang/ArrayStoreException;", None);
        }
    }
    if room < items.len() {
        return ev.heap.array(&ty, ArrData::L(items)).map(Some);
    }
    let n = items.len();
    for (i, x) in items.into_iter().enumerate() {
        ev.array_store(&target, i, x)?;
    }
    if room > n {
        ev.array_store(&target, n, EvalValue::Null)?;
    }
    Ok(Some(target))
}

fn coll_object(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    if let Ok(list) = with::<Skeleton, _>(h, |s| s.0 == "Ljava/util/AbstractList;") {
        return ev.skeleton_call(id, list, name, desc, args);
    }
    ev.charge(1)?;
    let this = EvalValue::Ref(id);
    let own = ev.unwrapped(&this)?;
    let Some(target) = ev.native_of::<Coll>(&own) else {
        // The wrapper of a program's own collection asks it, except that
        // `unmodifiableCollection` keeps the `equals` and `hashCode` of `Object`.
        let same = arg(args, 1) == this;
        let class = with::<Coll, _>(h, |c| c.class)?;
        return if name != "toString" && class == "Ljava/util/Collections$UnmodifiableCollection;" {
            if name == "hashCode" {
                ret_int(crate::android_sandbox::sandbox_identity_hash(id))
            } else {
                ret_bool(same)
            }
        } else if name == "equals" && same {
            ret_bool(true)
        } else {
            ev.java_call(&own, name, desc, args.get(1..).unwrap_or(&[]))
        };
    };
    let (list, set) = (is_list(&target)?, is_set(&target)?);
    if name == "toString" {
        let items = ev.coll_items(&this)?;
        let mut out: Vec<u16> = vec![u16::from(b'[')];
        for (i, x) in items.iter().enumerate() {
            if i > 0 {
                out.extend([u16::from(b','), u16::from(b' ')]);
            }
            if *x == this {
                out.extend("(this Collection)".encode_utf16());
            } else {
                out.extend(ev.nested(|ev| ev.display(x))?);
            }
        }
        out.push(u16::from(b']'));
        return ev.new_units(out).map(Some);
    }
    if !list && !set {
        // `ArrayDeque`, `PriorityQueue` and `Map.values()` keep `Object`'s.
        return if name == "hashCode" {
            ret_int(crate::android_sandbox::sandbox_identity_hash(id))
        } else {
            ret_bool(arg(args, 1) == this)
        };
    }
    let items = ev.coll_items(&this)?;
    if name == "hashCode" {
        let mut hash = i32::from(list);
        for x in &items {
            let x = ev.java_hash(x)?;
            hash = if list {
                hash.wrapping_mul(31).wrapping_add(x)
            } else {
                hash.wrapping_add(x)
            };
        }
        return ret_int(hash);
    }
    let other = arg(args, 1);
    if other == this {
        return ret_bool(true);
    }
    if !matches!(other, EvalValue::Ref(_)) {
        return ret_bool(false);
    }
    let modelled = ev
        .native_of::<Coll>(&other)
        .map(|_| ev.coll_of(&other))
        .transpose()?
        .flatten();
    let same_kind = if let Some(o) = modelled {
        (list, set) == (is_list(&o)?, is_set(&o)?)
    } else {
        // An app's own collection, or a wrapper of one.
        let wanted = if list {
            "Ljava/util/List;"
        } else {
            "Ljava/util/Set;"
        };
        ev.instance_of(&other, wanted)?
    };
    if !same_kind {
        return ret_bool(false);
    }
    let theirs = ev.coll_items(&other)?;
    if theirs.len() != items.len() {
        return ret_bool(false);
    }
    if set {
        for x in &theirs {
            if !ev.coll_contains(&this, x)? {
                return ret_bool(false);
            }
        }
        return ret_bool(true);
    }
    for (x, y) in items.iter().zip(&theirs) {
        if !ev.java_equals(x, y)? {
            return ret_bool(false);
        }
    }
    ret_bool(true)
}

fn iterator(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    if let Ok(list) = with::<Skeleton, _>(h, |s| s.0 == "Ljava/util/AbstractList;") {
        return ev.skeleton_call(id, list, name, desc, args);
    }
    ev.charge(1)?;
    let this = EvalValue::Ref(id);
    let mods = ev.coll_mods(&this)?;
    let len = ev.coll_len(&this)?;
    let pos = if desc.starts_with("(I)") {
        index(ev, &this, int(args, 1)?, 1)?
    } else if name == "descendingIterator" {
        len
    } else {
        0
    };
    // Lists are read as they are at each step; the others iterate what the call found.
    let target = ev.coll_of(&this)?.unwrap_or_else(|| std::rc::Rc::clone(h));
    let items = if is_list(&target)? {
        None
    } else {
        Some(ev.coll_items(&this)?)
    };
    ev.alloc_native(make_native(Iter {
        class: if name == "listIterator" {
            "Ljava/util/ArrayList$ListItr;"
        } else {
            "Ljava/util/ArrayList$Itr;"
        },
        of: Some(this),
        items,
        pos,
        last: None,
        mods,
        backwards: name == "descendingIterator",
    }))
    .map(Some)
}

class! {
    ABSTRACT_COLLECTION = "Ljava/util/AbstractCollection;" extends "Ljava/lang/Object;" implements ["Ljava/util/Collection;"];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Skeleton("Ljava/util/AbstractCollection;")))
    };
    fn "size" "()I" => coll_basic;
    fn "isEmpty" "()Z" => coll_basic;
    fn "contains" | "add" | "remove" "(Ljava/lang/Object;)Z" => coll_basic;
    fn "containsAll" | "addAll" | "removeAll" | "retainAll" "(Ljava/util/Collection;)Z" => coll_basic;
    fn "removeIf" "(Ljava/util/function/Predicate;)Z" => coll_basic;
    fn "forEach" "(Ljava/util/function/Consumer;)V" => coll_basic;
    fn "clear" "()V" => coll_basic;
    fn "toArray" "()[Ljava/lang/Object;" => coll_to_array;
    fn "toArray" "([Ljava/lang/Object;)[Ljava/lang/Object;" => coll_to_array;
    fn "iterator" "()Ljava/util/Iterator;" => iterator;
    fn "toString" "()Ljava/lang/String;" => coll_object;
    fn "hashCode" "()I" => coll_object;
    fn "equals" "(Ljava/lang/Object;)Z" => coll_object;
}

/// `AbstractSet.equals` and `hashCode`, through what an app's own set defines.
fn set_object(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    if with::<Skeleton, _>(h, |_| ()).is_err() {
        return coll_object(ev, id, h, name, desc, args);
    }
    ev.charge(1)?;
    let this = EvalValue::Ref(id);
    if name == "hashCode" {
        let mut hash = 0i32;
        for x in ev.iterate(&this)? {
            hash = hash.wrapping_add(ev.java_hash(&x)?);
        }
        return ret_int(hash);
    }
    let other = arg(args, 1);
    if other == this {
        return ret_bool(true);
    }
    if !matches!(other, EvalValue::Ref(_)) || !ev.instance_of(&other, "Ljava/util/Set;")? {
        return ret_bool(false);
    }
    let theirs = ev.java_call_int(&other, "size", "()I", &[])?;
    if theirs != ev.java_call_int(&this, "size", "()I", &[])? {
        return ret_bool(false);
    }
    let all = "(Ljava/util/Collection;)Z";
    let same = ev.java_call_int(&this, "containsAll", all, std::slice::from_ref(&other));
    let same = ev
        .catch_java(same, "Ljava/lang/ClassCastException;")
        .map(|same| same.unwrap_or(0));
    ret_bool(ev.catch_java(same, NPE)?.unwrap_or(0) != 0)
}

class! {
    ABSTRACT_SET = "Ljava/util/AbstractSet;" extends "Ljava/util/AbstractCollection;" implements ["Ljava/util/Set;"];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Skeleton("Ljava/util/AbstractSet;")))
    };
    fn "hashCode" "()I" => set_object;
    fn "equals" "(Ljava/lang/Object;)Z" => set_object;
}

// ---------------------------------------------------------------------------
// List
// ---------------------------------------------------------------------------

/// Checks list index `i` against the size (`extra` 1 allows the end itself).
fn index(ev: &mut Evaluator<'_, '_>, v: &EvalValue, i: i32, extra: usize) -> EvalResult<usize> {
    let n = ev.coll_len(v)?;
    match usize::try_from(i) {
        Ok(k) if k < n + extra => Ok(k),
        _ => {
            let msg = if extra == 1 {
                format!("Index: {i}, Size: {n}")
            } else {
                format!("Index {i} out of bounds for length {n}")
            };
            ev.throw_java(IOOBE, Some(&msg))
        }
    }
}

fn list_call(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    if let Ok(list) = with::<Skeleton, _>(h, |s| s.0 == "Ljava/util/AbstractList;") {
        return ev.skeleton_call(id, list, name, desc, args);
    }
    ev.charge(1)?;
    let this = EvalValue::Ref(id);
    match name {
        "get" | "elementAt" => {
            let i = index(ev, &this, int(args, 1)?, 0)?;
            ev.list_at(&this, i).map(Some)
        }
        "set" => {
            ev.coll_mut(&this)?;
            let i = index(ev, &this, int(args, 1)?, 0)?;
            ev.list_set(&this, i, arg(args, 2)).map(Some)
        }
        "setElementAt" => {
            let i = index(ev, &this, int(args, 2)?, 0)?;
            ev.list_set(&this, i, arg(args, 1))?;
            void()
        }
        "add" => {
            ev.coll_mut(&this)?;
            let i = index(ev, &this, int(args, 1)?, 1)?;
            ev.list_insert(&this, i, arg(args, 2))?;
            void()
        }
        "insertElementAt" => {
            let i = index(ev, &this, int(args, 2)?, 1)?;
            ev.list_insert(&this, i, arg(args, 1))?;
            void()
        }
        "addElement" => {
            ev.coll_add(&this, arg(args, 1))?;
            void()
        }
        "remove" | "removeElementAt" => {
            ev.coll_mut(&this)?;
            let i = index(ev, &this, int(args, 1)?, 0)?;
            let old = ev.list_remove(&this, i)?;
            if desc.ends_with('V') {
                void()
            } else {
                Ok(Some(old))
            }
        }
        "indexOf" => {
            let i = ev.coll_position(&this, &arg(args, 1))?;
            ret_int(i.map_or(-1, |i| i as i32))
        }
        "lastIndexOf" => {
            let x = arg(args, 1);
            for (i, y) in ev.coll_items(&this)?.iter().enumerate().rev() {
                if ev.java_equals(&x, y)? {
                    return ret_int(i as i32);
                }
            }
            ret_int(-1)
        }
        "subList" => {
            let (from, to) = (int(args, 1)?, int(args, 2)?);
            let n = ev.coll_len(&this)? as i32;
            if from < 0 {
                return ev.throw_java(IOOBE, Some(&format!("fromIndex = {from}")));
            }
            if to > n {
                return ev.throw_java(IOOBE, Some(&format!("toIndex = {to}")));
            }
            if from > to {
                let msg = format!("fromIndex({from}) > toIndex({to})");
                return ev.throw_java(IAE, Some(&msg));
            }
            let mods = ev.coll_mods(&this)?;
            let mut c = Coll::new(
                "Ljava/util/ArrayList$SubList;",
                Kind::Sub {
                    of: this,
                    from: from as usize,
                    len: (to - from) as usize,
                },
            );
            c.mods = mods;
            ev.alloc_native(make_native(c)).map(Some)
        }
        "sort" => {
            ev.coll_mut(&this)?;
            let items = ev.coll_items(&this)?;
            let sorted = ev.java_sort(items, &arg(args, 1))?;
            ev.list_assign(&this, sorted)?;
            void()
        }
        "replaceAll" => {
            let f = arg(args, 1);
            let mut items = ev.coll_items(&this)?;
            for x in &mut items {
                let desc = "(Ljava/lang/Object;)Ljava/lang/Object;";
                *x = ev
                    .java_call(&f, "apply", desc, std::slice::from_ref(x))?
                    .unwrap_or(EvalValue::Null);
            }
            ev.list_assign(&this, items)?;
            void()
        }
        // `ensureCapacity`, `trimToSize`
        _ => void(),
    }
}

class! {
    ABSTRACT_LIST = "Ljava/util/AbstractList;" extends "Ljava/util/AbstractCollection;" implements ["Ljava/util/List;"];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Skeleton("Ljava/util/AbstractList;")))
    };
    fn "get" | "remove" "(I)Ljava/lang/Object;" => list_call;
    fn "set" "(ILjava/lang/Object;)Ljava/lang/Object;" => list_call;
    fn "add" "(ILjava/lang/Object;)V" => list_call;
    fn "addAll" "(ILjava/util/Collection;)Z" => coll_basic;
    fn "indexOf" | "lastIndexOf" "(Ljava/lang/Object;)I" => list_call;
    fn "subList" "(II)Ljava/util/List;" => list_call;
    fn "sort" "(Ljava/util/Comparator;)V" => list_call;
    fn "replaceAll" "(Ljava/util/function/UnaryOperator;)V" => list_call;
    fn "listIterator" "()Ljava/util/ListIterator;" => iterator;
    fn "listIterator" "(I)Ljava/util/ListIterator;" => iterator;
}

/// The constructors of the list classes: empty, sized, or the elements of a collection.
fn list_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
    class: &'static str,
) -> EvalResult<()> {
    ev.charge(1)?;
    let items = if desc == "(Ljava/util/Collection;)V" {
        let items = ev.coll_items(&arg(args, 1))?;
        if no_nulls(class) && items.iter().any(EvalValue::is_null) {
            return ev.throw_java(NPE, None);
        }
        items
    } else {
        // `ArrayDeque` takes any capacity.
        if desc != "()V" && class != "Ljava/util/ArrayDeque;" {
            let n = int(args, 1)?;
            if n < 0 {
                let msg = format!("Illegal Capacity: {n}");
                return ev.throw_java(IAE, Some(&msg));
            }
        }
        Vec::new()
    };
    ev.init_native_obj(
        recv,
        make_native(Coll::new(class, Kind::List(items.into()))),
    )
}

class! {
    ARRAY_LIST = "Ljava/util/ArrayList;" extends "Ljava/util/AbstractList;"
        implements ["Ljava/util/List;", "Ljava/util/RandomAccess;", "Ljava/lang/Cloneable;", "Ljava/io/Serializable;"];
    new "()V" => |ev, recv, desc, args| list_init(ev, recv, desc, args, "Ljava/util/ArrayList;");
    new "(I)V" => |ev, recv, desc, args| list_init(ev, recv, desc, args, "Ljava/util/ArrayList;");
    new "(Ljava/util/Collection;)V" => |ev, recv, desc, args| {
        list_init(ev, recv, desc, args, "Ljava/util/ArrayList;")
    };
    fn "ensureCapacity" "(I)V" => list_call;
    fn "trimToSize" "()V" => list_call;
    fn "clone" "()Ljava/lang/Object;" => coll_basic;
}

const LINKED_QUEUE: &str = "Ljava/util/concurrent/ConcurrentLinkedQueue;";
const LINKED_DEQUE: &str = "Ljava/util/concurrent/ConcurrentLinkedDeque;";

/// Whether adding null to a `class` throws.
fn no_nulls(class: &str) -> bool {
    matches!(
        class,
        "Ljava/util/ArrayDeque;" | LINKED_QUEUE | LINKED_DEQUE
    )
}

class! {
    CONCURRENT_LINKED_QUEUE = "Ljava/util/concurrent/ConcurrentLinkedQueue;" extends "Ljava/util/AbstractCollection;"
        implements ["Ljava/util/Queue;", "Ljava/io/Serializable;"];
    new "()V" => |ev, recv, desc, args| list_init(ev, recv, desc, args, LINKED_QUEUE);
    new "(Ljava/util/Collection;)V" => |ev, recv, desc, args| list_init(ev, recv, desc, args, LINKED_QUEUE);
    fn "offer" "(Ljava/lang/Object;)Z" => deque_call;
    fn "element" | "remove" | "poll" | "peek" "()Ljava/lang/Object;" => deque_call;
    fn "iterator" "()Ljava/util/Iterator;" => snapshot;
}

class! {
    CONCURRENT_LINKED_DEQUE = "Ljava/util/concurrent/ConcurrentLinkedDeque;" extends "Ljava/util/AbstractCollection;"
        implements ["Ljava/util/Deque;", "Ljava/io/Serializable;"];
    new "()V" => |ev, recv, desc, args| list_init(ev, recv, desc, args, LINKED_DEQUE);
    new "(Ljava/util/Collection;)V" => |ev, recv, desc, args| list_init(ev, recv, desc, args, LINKED_DEQUE);
    fn "addFirst" | "addLast" | "push" "(Ljava/lang/Object;)V" => deque_call;
    fn "offer" | "offerFirst" | "offerLast" | "removeFirstOccurrence" | "removeLastOccurrence" "(Ljava/lang/Object;)Z" => deque_call;
    fn "getFirst" | "getLast" | "element" | "remove" | "removeFirst" | "removeLast" | "pop" | "poll"
        | "pollFirst" | "pollLast" | "peek" | "peekFirst" | "peekLast" "()Ljava/lang/Object;" => deque_call;
    fn "iterator" "()Ljava/util/Iterator;" => snapshot;
}

const COW_LIST: &str = "Ljava/util/concurrent/CopyOnWriteArrayList;";
const COW_SET: &str = "Ljava/util/concurrent/CopyOnWriteArraySet;";

/// The iterator of the copy-on-write collections: over the elements there are now.
fn snapshot(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    _: &NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    let items = ev.coll_items(&EvalValue::Ref(id))?;
    let all = ev.new_coll(
        "Ljava/util/Collections$UnmodifiableRandomAccessList;",
        Kind::Frozen(items),
    )?;
    let ty = if name == "iterator" {
        "Iterator"
    } else {
        "ListIterator"
    };
    ev.java_call(&all, name, &format!("()Ljava/util/{ty};"), &[])
}

fn add_absent(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    _: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let (this, x) = (EvalValue::Ref(id), arg(args, 1));
    if ev.coll_contains(&this, &x)? {
        return ret_bool(false);
    }
    ret_bool(ev.coll_add(&this, x)?)
}

class! {
    COPY_ON_WRITE_LIST = "Ljava/util/concurrent/CopyOnWriteArrayList;" extends "Ljava/util/AbstractList;"
        implements ["Ljava/util/List;", "Ljava/util/RandomAccess;", "Ljava/lang/Cloneable;", "Ljava/io/Serializable;"];
    new "()V" => |ev, recv, desc, args| list_init(ev, recv, desc, args, COW_LIST);
    new "(Ljava/util/Collection;)V" => |ev, recv, desc, args| list_init(ev, recv, desc, args, COW_LIST);
    new "([Ljava/lang/Object;)V" => |ev, recv, _, args| {
        let a = arg(args, 1);
        ev.array_len(&a)?;
        let items = match ev.heap.array_of(&a)?.map(|a| &a.data) {
            Some(ArrData::L(v)) => v.clone(),
            _ => return refuse(Reason::Unmodelled, "CopyOnWriteArrayList array"),
        };
        ev.init_native_obj(recv, make_native(Coll::new(COW_LIST, Kind::List(items.into()))))
    };
    fn "iterator" "()Ljava/util/Iterator;" => snapshot;
    fn "listIterator" "()Ljava/util/ListIterator;" => snapshot;
    fn "addIfAbsent" "(Ljava/lang/Object;)Z" => add_absent;
    fn "clone" "()Ljava/lang/Object;" => coll_basic;
}

class! {
    COPY_ON_WRITE_SET = "Ljava/util/concurrent/CopyOnWriteArraySet;" extends "Ljava/util/AbstractSet;" implements ["Ljava/io/Serializable;"];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Coll::new(COW_SET, Kind::List(VecDeque::new()))))
    };
    new "(Ljava/util/Collection;)V" => |ev, recv, _, args| {
        let items = ev.coll_items(&arg(args, 1))?;
        ev.init_native_obj(recv, make_native(Coll::new(COW_SET, Kind::List(VecDeque::new()))))?;
        for x in items {
            if !ev.coll_contains(recv, &x)? {
                ev.coll_add(recv, x)?;
            }
        }
        Ok(())
    };
    fn "add" "(Ljava/lang/Object;)Z" => add_absent;
    fn "addAll" "(Ljava/util/Collection;)Z" => |ev, id, h, _, _, args| {
        let mut changed = false;
        for x in ev.coll_items(&arg(args, 1))? {
            let added = add_absent(ev, id, h, "", "", &[EvalValue::Null, x])?;
            changed |= matches!(added, Some(EvalValue::I32(1)));
        }
        ret_bool(changed)
    };
    fn "iterator" "()Ljava/util/Iterator;" => snapshot;
}

/// What an app's own `AbstractCollection`, `AbstractList` or `AbstractSet` answers through its overrides.
#[derive(Debug)]
pub struct Skeleton(&'static str);

native_object!(Skeleton, s => s.0);

class! {
    VECTOR = "Ljava/util/Vector;" extends "Ljava/util/AbstractList;"
        implements ["Ljava/util/List;", "Ljava/util/RandomAccess;", "Ljava/lang/Cloneable;", "Ljava/io/Serializable;"];
    new "()V" => |ev, recv, desc, args| list_init(ev, recv, desc, args, "Ljava/util/Vector;");
    new "(I)V" => |ev, recv, desc, args| list_init(ev, recv, desc, args, "Ljava/util/Vector;");
    new "(II)V" => |ev, recv, desc, args| list_init(ev, recv, desc, args, "Ljava/util/Vector;");
    new "(Ljava/util/Collection;)V" => |ev, recv, desc, args| {
        list_init(ev, recv, desc, args, "Ljava/util/Vector;")
    };
    fn "elementAt" "(I)Ljava/lang/Object;" => list_call;
    fn "addElement" "(Ljava/lang/Object;)V" => list_call;
    fn "insertElementAt" | "setElementAt" "(Ljava/lang/Object;I)V" => list_call;
    fn "removeElementAt" "(I)V" => list_call;
    fn "removeElement" "(Ljava/lang/Object;)Z" => |ev, id, _, _, _, args| {
        ev.charge(1)?;
        ret_bool(ev.coll_remove(&EvalValue::Ref(id), &arg(args, 1))?)
    };
    fn "removeAllElements" "()V" => coll_basic;
    fn "firstElement" | "lastElement" "()Ljava/lang/Object;" => deque_call;
    fn "elements" "()Ljava/util/Enumeration;" => |ev, id, _, _, _, _| {
        ev.charge(1)?;
        let items = ev.coll_items(&EvalValue::Ref(id))?;
        ev.new_enumeration(items).map(Some)
    };
    fn "clone" "()Ljava/lang/Object;" => coll_basic;
}

class! {
    STACK = "Ljava/util/Stack;" extends "Ljava/util/Vector;" implements [];
    new "()V" => |ev, recv, desc, args| list_init(ev, recv, desc, args, "Ljava/util/Stack;");
    fn "push" "(Ljava/lang/Object;)Ljava/lang/Object;" => |ev, id, _, _, _, args| {
        ev.charge(1)?;
        ev.coll_add(&EvalValue::Ref(id), arg(args, 1))?;
        Ok(Some(arg(args, 1)))
    };
    fn "pop" | "peek" "()Ljava/lang/Object;" => |ev, id, _, name, _, _| {
        ev.charge(1)?;
        let this = EvalValue::Ref(id);
        let Some(last) = ev.coll_len(&this)?.checked_sub(1) else {
            return ev.throw_java("Ljava/util/EmptyStackException;", None);
        };
        if name == "pop" {
            ev.list_remove(&this, last).map(Some)
        } else {
            ev.list_at(&this, last).map(Some)
        }
    };
    fn "empty" "()Z" => coll_basic;
    fn "search" "(Ljava/lang/Object;)I" => |ev, id, _, _, _, args| {
        ev.charge(1)?;
        let this = EvalValue::Ref(id);
        let x = arg(args, 1);
        let items = ev.coll_items(&this)?;
        for (i, y) in items.iter().enumerate().rev() {
            if ev.java_equals(&x, y)? {
                return ret_int((items.len() - i) as i32);
            }
        }
        ret_int(-1)
    };
}

// ---------------------------------------------------------------------------
// Deque and Queue
// ---------------------------------------------------------------------------

fn deque_call(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let this = EvalValue::Ref(id);
    let n = ev.coll_len(&this)?;
    if desc.starts_with("(Ljava/lang/Object;)") {
        let x = arg(args, 1);
        if name == "removeFirstOccurrence" {
            return ret_bool(ev.coll_remove(&this, &x)?);
        }
        if name == "removeLastOccurrence" {
            for (i, y) in ev.coll_items(&this)?.iter().enumerate().rev() {
                if ev.java_equals(&x, y)? {
                    ev.list_remove(&this, i)?;
                    return ret_bool(true);
                }
            }
            return ret_bool(false);
        }
        ev.deque_null(h, &x)?;
        let front = matches!(name, "addFirst" | "push" | "offerFirst");
        ev.list_insert(&this, if front { 0 } else { n }, x)?;
        return if desc.ends_with('Z') {
            ret_bool(true)
        } else {
            void()
        };
    }
    let last = name.contains("ast");
    let removes = matches!(name, "remove" | "pop" | "poll")
        || name.starts_with("remove")
        || name.starts_with("poll");
    if n == 0 {
        return if name.starts_with("poll") || name.starts_with("peek") {
            some(None)
        } else {
            ev.throw_java(NO_SUCH, None)
        };
    }
    let i = if last { n - 1 } else { 0 };
    if removes {
        ev.list_remove(&this, i).map(Some)
    } else {
        ev.list_at(&this, i).map(Some)
    }
}

class! {
    LINKED_LIST = "Ljava/util/LinkedList;" extends "Ljava/util/AbstractSequentialList;"
        implements ["Ljava/util/List;", "Ljava/util/Deque;", "Ljava/lang/Cloneable;", "Ljava/io/Serializable;"];
    new "()V" => |ev, recv, desc, args| list_init(ev, recv, desc, args, "Ljava/util/LinkedList;");
    new "(Ljava/util/Collection;)V" => |ev, recv, desc, args| {
        list_init(ev, recv, desc, args, "Ljava/util/LinkedList;")
    };
    fn "addFirst" | "addLast" | "push" "(Ljava/lang/Object;)V" => deque_call;
    fn "offer" | "offerFirst" | "offerLast" | "removeFirstOccurrence" | "removeLastOccurrence" "(Ljava/lang/Object;)Z" => deque_call;
    fn "getFirst" | "getLast" | "element" | "remove" | "removeFirst" | "removeLast" | "pop" | "poll"
        | "pollFirst" | "pollLast" | "peek" | "peekFirst" | "peekLast" "()Ljava/lang/Object;" => deque_call;
    fn "descendingIterator" "()Ljava/util/Iterator;" => iterator;
    fn "clone" "()Ljava/lang/Object;" => coll_basic;
}

class! {
    ARRAY_DEQUE = "Ljava/util/ArrayDeque;" extends "Ljava/util/AbstractCollection;"
        implements ["Ljava/util/Deque;", "Ljava/lang/Cloneable;", "Ljava/io/Serializable;"];
    new "()V" => |ev, recv, desc, args| list_init(ev, recv, desc, args, "Ljava/util/ArrayDeque;");
    new "(I)V" => |ev, recv, desc, args| list_init(ev, recv, desc, args, "Ljava/util/ArrayDeque;");
    new "(Ljava/util/Collection;)V" => |ev, recv, desc, args| {
        list_init(ev, recv, desc, args, "Ljava/util/ArrayDeque;")
    };
    fn "addFirst" | "addLast" | "push" "(Ljava/lang/Object;)V" => deque_call;
    fn "offer" | "offerFirst" | "offerLast" | "removeFirstOccurrence" | "removeLastOccurrence" "(Ljava/lang/Object;)Z" => deque_call;
    fn "getFirst" | "getLast" | "element" | "remove" | "removeFirst" | "removeLast" | "pop" | "poll"
        | "pollFirst" | "pollLast" | "peek" | "peekFirst" | "peekLast" "()Ljava/lang/Object;" => deque_call;
    fn "descendingIterator" "()Ljava/util/Iterator;" => iterator;
    fn "clone" "()Ljava/util/ArrayDeque;" => coll_basic;
}

fn heap_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    if desc.starts_with("(I") && int(args, 1)? < 1 {
        return ev.throw_java(IAE, None);
    }
    let cmp = match desc {
        "(ILjava/util/Comparator;)V" => arg(args, 2),
        "(Ljava/util/Comparator;)V" => arg(args, 1),
        _ => EvalValue::Null,
    };
    let h = make_native(Coll::new(
        "Ljava/util/PriorityQueue;",
        Kind::Heap(Vec::new(), cmp.clone()),
    ));
    if desc == "(Ljava/util/Collection;)V" {
        // `heapify`: every parent sinks, from the last to the root.
        let mut items = ev.coll_items(&arg(args, 1))?;
        if items.iter().any(EvalValue::is_null) {
            return ev.throw_java(NPE, None);
        }
        for k in (0..items.len() / 2).rev() {
            ev.heap_down(&mut items, k, &cmp)?;
        }
        heap_put(&h, items)?;
    }
    ev.init_native_obj(recv, h)
}

class! {
    PRIORITY_QUEUE = "Ljava/util/PriorityQueue;" extends "Ljava/util/AbstractCollection;"
        implements ["Ljava/util/Queue;", "Ljava/io/Serializable;"];
    new "()V" => heap_init;
    new "(I)V" => heap_init;
    new "(Ljava/util/Comparator;)V" => heap_init;
    new "(ILjava/util/Comparator;)V" => heap_init;
    new "(Ljava/util/Collection;)V" => heap_init;
    fn "offer" "(Ljava/lang/Object;)Z" => coll_basic;
    fn "poll" | "remove" | "peek" | "element" "()Ljava/lang/Object;" => |ev, id, h, name, _, _| {
        ev.charge(1)?;
        let first = ev.coll_items(&EvalValue::Ref(id))?.first().cloned();
        match first {
            None if matches!(name, "poll" | "peek") => some(None),
            None => ev.throw_java(NO_SUCH, None),
            Some(x) => {
                if matches!(name, "poll" | "remove") {
                    // The last element takes the root's place and sinks.
                    let (mut v, cmp) = heap_take(h)?;
                    v.swap_remove(0);
                    let out = ev.heap_down(&mut v, 0, &cmp);
                    heap_put(h, v)?;
                    out?;
                }
                Ok(Some(x))
            }
        }
    };
}

// ---------------------------------------------------------------------------
// Sets
// ---------------------------------------------------------------------------

fn set_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
    class: &'static str,
) -> EvalResult<()> {
    ev.charge(1)?;
    let mut items = Vec::new();
    let linked = class == "Ljava/util/LinkedHashSet;";
    let mut backing = match class {
        "Ljava/util/TreeSet;" => JMap::sorted(EvalValue::Null),
        _ if linked => JMap::linked(),
        _ => JMap::hash(),
    };
    match desc {
        "()V" => {}
        "(Ljava/util/Comparator;)V" => backing = JMap::sorted(arg(args, 1)),
        "(I)V" | "(IF)V" => {
            let n = int(args, 1)?;
            if n < 0 {
                let msg = format!("Illegal initial capacity: {n}");
                return ev.throw_java(IAE, Some(&msg));
            }
            backing = backing.with_capacity((n as usize).min(1 << 20));
        }
        _ => {
            items = ev.coll_items(&arg(args, 1))?;
            if class != "Ljava/util/TreeSet;" {
                let n = if linked {
                    (2 * items.len()).max(11)
                } else {
                    (table_float(items.len(), 0.75) as usize + 1).max(16)
                };
                backing = backing.with_capacity(n);
            }
        }
    }
    let m = make_native(backing);
    for x in items {
        if ev.map_find(&m, &x)?.is_none() {
            ev.map_put(&m, x, EvalValue::boolean(true))?;
        }
    }
    let map = ev.alloc_native(m)?;
    ev.init_native_obj(
        recv,
        make_native(Coll::new(class, Kind::Set { map, view: false })),
    )
}

class! {
    HASH_SET = "Ljava/util/HashSet;" extends "Ljava/util/AbstractSet;"
        implements ["Ljava/util/Set;", "Ljava/lang/Cloneable;", "Ljava/io/Serializable;"];
    new "()V" => |ev, recv, desc, args| set_init(ev, recv, desc, args, "Ljava/util/HashSet;");
    new "(I)V" => |ev, recv, desc, args| set_init(ev, recv, desc, args, "Ljava/util/HashSet;");
    new "(IF)V" => |ev, recv, desc, args| set_init(ev, recv, desc, args, "Ljava/util/HashSet;");
    new "(Ljava/util/Collection;)V" => |ev, recv, desc, args| {
        set_init(ev, recv, desc, args, "Ljava/util/HashSet;")
    };
    fn "clone" "()Ljava/lang/Object;" => coll_basic;
}

class! {
    LINKED_HASH_SET = "Ljava/util/LinkedHashSet;" extends "Ljava/util/HashSet;" implements ["Ljava/util/Set;"];
    new "()V" => |ev, recv, desc, args| set_init(ev, recv, desc, args, "Ljava/util/LinkedHashSet;");
    new "(I)V" => |ev, recv, desc, args| set_init(ev, recv, desc, args, "Ljava/util/LinkedHashSet;");
    new "(IF)V" => |ev, recv, desc, args| set_init(ev, recv, desc, args, "Ljava/util/LinkedHashSet;");
    new "(Ljava/util/Collection;)V" => |ev, recv, desc, args| {
        set_init(ev, recv, desc, args, "Ljava/util/LinkedHashSet;")
    };
}

fn tree_set_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let Kind::Set { map: m, .. } = kind(h)? else {
        return Err(lost_state());
    };
    if desc.ends_with("Set;") {
        let map = range_view(ev, &m, name, desc, args)?;
        return ev
            .new_coll("Ljava/util/TreeSet;", Kind::Set { map, view: false })
            .map(Some);
    }
    let mh = ev.map_of(&m)?;
    let slot = navigate(ev, &mh, name, &arg(args, 1))?;
    let key = match slot {
        Some(slot) => map(&mh, |m| m.entry(slot).map(|e| e.0))?,
        None if matches!(name, "first" | "last") => return ev.throw_java(NO_SUCH, None),
        None => None,
    };
    if let (Some(slot), true) = (slot, name.starts_with("poll")) {
        ev.map_remove_slot(&mh, slot)?;
    }
    some(key)
}

class! {
    TREE_SET = "Ljava/util/TreeSet;" extends "Ljava/util/AbstractSet;"
        implements ["Ljava/util/NavigableSet;", "Ljava/lang/Cloneable;", "Ljava/io/Serializable;"];
    new "()V" => |ev, recv, desc, args| set_init(ev, recv, desc, args, "Ljava/util/TreeSet;");
    new "(Ljava/util/Comparator;)V" => |ev, recv, desc, args| {
        set_init(ev, recv, desc, args, "Ljava/util/TreeSet;")
    };
    new "(Ljava/util/Collection;)V" => |ev, recv, desc, args| {
        set_init(ev, recv, desc, args, "Ljava/util/TreeSet;")
    };
    fn "first" | "last" | "pollFirst" | "pollLast" "()Ljava/lang/Object;" => tree_set_call;
    fn "lower" | "floor" | "ceiling" | "higher" "(Ljava/lang/Object;)Ljava/lang/Object;" => tree_set_call;
    fn "headSet" | "tailSet" "(Ljava/lang/Object;)Ljava/util/SortedSet;" => tree_set_call;
    fn "headSet" | "tailSet" "(Ljava/lang/Object;Z)Ljava/util/NavigableSet;" => tree_set_call;
    fn "subSet" "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/SortedSet;" => tree_set_call;
    fn "subSet" "(Ljava/lang/Object;ZLjava/lang/Object;Z)Ljava/util/NavigableSet;" => tree_set_call;
    fn "descendingSet" "()Ljava/util/NavigableSet;" => tree_set_call;
    fn "descendingIterator" "()Ljava/util/Iterator;" => iterator;
}

// ---------------------------------------------------------------------------
// Iterators
// ---------------------------------------------------------------------------

/// An `Iterator`, `ListIterator` or `Enumeration`.
#[derive(Debug)]
pub struct Iter {
    class: &'static str,
    /// The collection, for removal and the check for changes; none for an `Enumeration`.
    of: Option<EvalValue>,
    /// What is iterated, for all but the lists.
    items: Option<Vec<EvalValue>>,
    /// The index `next()` returns.
    pos: usize,
    /// The index the last `next()` or `previous()` returned.
    last: Option<usize>,
    mods: u32,
    backwards: bool,
}

native_object!(Iter, s => s.class);

fn iter_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let (of, pos, last, mods, backwards, held) = with::<Iter, _>(h, |i| {
        let held = i.items.as_ref().map(Vec::len);
        (i.of.clone(), i.pos, i.last, i.mods, i.backwards, held)
    })?;
    let len = match (&of, held) {
        (_, Some(n)) => n,
        (Some(c), None) => ev.coll_len(c)?,
        _ => 0,
    };
    let forward = !backwards && name != "previous";
    match name {
        "hasNext" | "hasMoreElements" => {
            // `ArrayList` compares with the size now, so a shrunk list may still have a next.
            return ret_bool(if backwards { pos > 0 } else { pos != len });
        }
        "hasPrevious" => return ret_bool(pos > 0),
        "nextIndex" => return ret_int(pos as i32),
        "previousIndex" => return ret_int(pos as i32 - 1),
        "forEachRemaining" => {
            let f = arg(args, 1);
            for i in pos..len {
                let x = iter_at(ev, h, of.as_ref(), i)?;
                ev.java_call(&f, "accept", "(Ljava/lang/Object;)V", &[x])?;
            }
            with::<Iter, _>(h, |i| i.pos = len)?;
            return void();
        }
        _ => {}
    }
    let concurrent = match &of {
        Some(c) => ev
            .heap
            .runtime_desc(c)
            .is_some_and(|d| d.contains("/concurrent/")),
        None => true,
    };
    if let (Some(c), false) = (&of, concurrent) {
        if ev.coll_mods(c)? != mods {
            return ev.throw_java(CONCURRENT, None);
        }
    }
    match name {
        "next" | "nextElement" | "previous" => {
            let at = if forward {
                (pos < len).then_some(pos)
            } else {
                pos.checked_sub(1)
            };
            let Some(at) = at else {
                return ev.throw_java(NO_SUCH, None);
            };
            let x = iter_at(ev, h, of.as_ref(), at)?;
            with::<Iter, _>(h, |i| {
                i.pos = if forward { at + 1 } else { at };
                i.last = Some(at);
            })?;
            Ok(Some(x))
        }
        _ => {
            let Some(c) = of else {
                return ev.throw_java(UNSUPPORTED, None);
            };
            if name == "add" {
                ev.list_insert(&c, pos, arg(args, 1))?;
                let mods = ev.coll_mods(&c)?;
                with::<Iter, _>(h, |i| {
                    i.pos += 1;
                    i.last = None;
                    i.mods = mods;
                })?;
                return void();
            }
            let Some(last) = last else {
                return ev.throw_java(ISE, None);
            };
            if name == "set" {
                ev.list_set(&c, last, arg(args, 1))?;
                return void();
            }
            ev.remove_nth(&c, last)?;
            let mods = ev.coll_mods(&c)?;
            with::<Iter, _>(h, |i| {
                if let Some(v) = &mut i.items {
                    if last < v.len() {
                        v.remove(last);
                    }
                }
                if i.pos > last {
                    i.pos -= 1;
                }
                i.last = None;
                i.mods = mods;
            })?;
            void()
        }
    }
}

fn iter_at(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
    of: Option<&EvalValue>,
    i: usize,
) -> EvalResult<EvalValue> {
    if let Some(x) = with::<Iter, _>(h, |it| it.items.as_ref().map(|v| v.get(i).cloned()))? {
        return x.ok_or_else(lost_state);
    }
    match of {
        Some(c) => ev.list_at(c, i),
        None => Err(lost_state()),
    }
}

class! {
    ITERATOR = "Ljava/util/ArrayList$Itr;" extends "Ljava/lang/Object;" implements ["Ljava/util/Iterator;"];
    fn "hasNext" "()Z" => iter_call;
    fn "next" "()Ljava/lang/Object;" => iter_call;
    fn "remove" "()V" => iter_call;
    fn "forEachRemaining" "(Ljava/util/function/Consumer;)V" => iter_call;
}

class! {
    LIST_ITERATOR = "Ljava/util/ArrayList$ListItr;" extends "Ljava/util/ArrayList$Itr;" implements ["Ljava/util/ListIterator;"];
    fn "hasPrevious" "()Z" => iter_call;
    fn "previous" "()Ljava/lang/Object;" => iter_call;
    fn "nextIndex" | "previousIndex" "()I" => iter_call;
    fn "set" | "add" "(Ljava/lang/Object;)V" => iter_call;
}

class! {
    ENUMERATION = "Ljava/util/Collections$Enumeration;" extends "Ljava/lang/Object;" implements ["Ljava/util/Enumeration;"];
    fn "hasMoreElements" "()Z" => iter_call;
    fn "nextElement" "()Ljava/lang/Object;" => iter_call;
    fn "asIterator" "()Ljava/util/Iterator;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let (items, pos) = with::<Iter, _>(h, |i| (i.items.clone(), i.pos))?;
        ev.alloc_native(make_native(Iter {
            class: "Ljava/util/ArrayList$Itr;",
            of: None,
            items,
            pos,
            last: None,
            mods: 0,
            backwards: false,
        }))
        .map(Some)
    };
}

// ---------------------------------------------------------------------------
// Views and constants
// ---------------------------------------------------------------------------

class! {
    AS_LIST = "Ljava/util/Arrays$ArrayList;" extends "Ljava/util/AbstractList;"
        implements ["Ljava/util/RandomAccess;", "Ljava/io/Serializable;"];
}

class! {
    SUB_LIST = "Ljava/util/ArrayList$SubList;" extends "Ljava/util/AbstractList;" implements ["Ljava/util/RandomAccess;"];
}

class! {
    KEY_SET = "Ljava/util/HashMap$KeySet;" extends "Ljava/util/AbstractSet;" implements [];
}

class! {
    TREE_KEY_SET = "Ljava/util/TreeMap$KeySet;" extends "Ljava/util/TreeSet;" implements [];
}

class! {
    VALUES = "Ljava/util/HashMap$Values;" extends "Ljava/util/AbstractCollection;" implements [];
}

class! {
    ENTRY_SET = "Ljava/util/HashMap$EntrySet;" extends "Ljava/util/AbstractSet;" implements [];
}

class! {
    UNMODIFIABLE_COLLECTION = "Ljava/util/Collections$UnmodifiableCollection;" extends "Ljava/util/AbstractCollection;"
        implements ["Ljava/io/Serializable;"];
}

class! {
    UNMODIFIABLE_SET = "Ljava/util/Collections$UnmodifiableSet;" extends "Ljava/util/AbstractSet;"
        implements ["Ljava/io/Serializable;"];
}

class! {
    UNMODIFIABLE_LIST = "Ljava/util/Collections$UnmodifiableRandomAccessList;" extends "Ljava/util/AbstractList;"
        implements ["Ljava/util/RandomAccess;", "Ljava/io/Serializable;"];
}

class! {
    EMPTY_LIST = "Ljava/util/Collections$EmptyList;" extends "Ljava/util/AbstractList;"
        implements ["Ljava/util/RandomAccess;", "Ljava/io/Serializable;"];
}

class! {
    SINGLETON_LIST = "Ljava/util/Collections$SingletonList;" extends "Ljava/util/AbstractList;"
        implements ["Ljava/util/RandomAccess;", "Ljava/io/Serializable;"];
}

class! {
    IMMUTABLE_LIST = "Ljava/util/ImmutableCollections$ListN;" extends "Ljava/util/AbstractList;"
        implements ["Ljava/util/RandomAccess;", "Ljava/io/Serializable;"];
}

class! {
    EMPTY_SET = "Ljava/util/Collections$EmptySet;" extends "Ljava/util/AbstractSet;" implements ["Ljava/io/Serializable;"];
}

class! {
    SET_FROM_MAP = "Ljava/util/Collections$SetFromMap;" extends "Ljava/util/AbstractSet;" implements ["Ljava/io/Serializable;"];
}

class! {
    SINGLETON_SET = "Ljava/util/Collections$SingletonSet;" extends "Ljava/util/AbstractSet;" implements ["Ljava/io/Serializable;"];
}

class! {
    /// `ConcurrentHashMap.newKeySet()`.
    KEY_SET_VIEW = "Ljava/util/concurrent/ConcurrentHashMap$KeySetView;" extends "Ljava/util/AbstractSet;"
        implements ["Ljava/io/Serializable;"];
}

/// A comparator `Collections` or `Comparator` makes.
#[derive(Debug)]
pub enum Order {
    /// `Comparator.naturalOrder()`.
    Natural,
    /// `Collections.reverseOrder(cmp)`, of the natural order when `cmp` is null.
    Reverse(EvalValue),
    /// `Comparator.comparing...(key, cmp)`; the key function's member and result type.
    Key(EvalValue, &'static str, &'static str, EvalValue),
    /// `first.thenComparing(second)`.
    Then(EvalValue, EvalValue),
}

native_object!(Order, _s => "Ljava/util/Comparators$Order;");

fn order_compare(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    enum Step {
        Plain(EvalValue, bool),
        Key(EvalValue, &'static str, &'static str, EvalValue),
        Then(EvalValue, EvalValue),
    }
    let (a, b) = (arg(args, 1), arg(args, 2));
    let null = EvalValue::Null;
    let step = with::<Order, _>(h, |o| match o {
        Order::Natural => Step::Plain(EvalValue::Null, false),
        Order::Reverse(c) => Step::Plain(c.clone(), true),
        Order::Key(f, name, desc, c) => Step::Key(f.clone(), name, desc, c.clone()),
        Order::Then(x, y) => Step::Then(x.clone(), y.clone()),
    })?;
    ret_int(match step {
        Step::Plain(c, true) => ev.java_compare(&c, &b, &a)?,
        Step::Plain(c, false) => {
            if a.is_null() {
                return ev.throw_java(NPE, None);
            }
            ev.java_compare(&c, &a, &b)?
        }
        Step::Then(x, y) => match ev.java_compare(&x, &a, &b)? {
            0 => ev.java_compare(&y, &a, &b)?,
            c => c,
        },
        Step::Key(f, name, desc, c) => {
            let ka = ev.java_call(&f, name, desc, &[a])?.unwrap_or(null.clone());
            let kb = ev.java_call(&f, name, desc, &[b])?.unwrap_or(null);
            match (&ka, &kb) {
                (EvalValue::I32(x), EvalValue::I32(y)) => x.cmp(y) as i32,
                (EvalValue::I64(x), EvalValue::I64(y)) => x.cmp(y) as i32,
                _ => ev.java_compare(&c, &ka, &kb)?,
            }
        }
    })
}

class! {
    ORDER = "Ljava/util/Comparators$Order;" extends "Ljava/lang/Object;"
        implements ["Ljava/util/Comparator;", "Ljava/io/Serializable;"];
    fn "compare" "(Ljava/lang/Object;Ljava/lang/Object;)I" => order_compare;
    fn "reversed" "()Ljava/util/Comparator;" => |ev, id, h, _, _, _| {
        ev.charge(1)?;
        let of = with::<Order, _>(h, |o| match o {
            Order::Reverse(c) if !c.is_null() => Some(c.clone()),
            _ => None,
        })?;
        match of {
            Some(c) => Ok(Some(c)),
            None => ev.new_reverse_order(&EvalValue::Ref(id)).map(Some),
        }
    };
    fn "thenComparing" "(Ljava/util/Comparator;)Ljava/util/Comparator;" => |ev, id, _, _, _, args| {
        ev.charge(1)?;
        let next = arg(args, 1);
        ev.object_id(&next)?;
        ev.alloc_native(make_native(Order::Then(EvalValue::Ref(id), next)))
            .map(Some)
    };
    fn "thenComparing" "(Ljava/util/function/Function;)Ljava/util/Comparator;" => |ev, id, _, _, _, args| {
        let next = key_order(ev, "comparing", args.get(1..).unwrap_or(&[]))?;
        ev.alloc_native(make_native(Order::Then(EvalValue::Ref(id), next)))
            .map(Some)
    };
}

/// `Comparator.comparing(key)` and its primitive forms.
fn key_order(ev: &mut Evaluator<'_, '_>, name: &str, args: &[EvalValue]) -> EvalResult<EvalValue> {
    ev.charge(1)?;
    let (member, desc) = match name {
        "comparingInt" => ("applyAsInt", "(Ljava/lang/Object;)I"),
        "comparingLong" => ("applyAsLong", "(Ljava/lang/Object;)J"),
        _ => ("apply", "(Ljava/lang/Object;)Ljava/lang/Object;"),
    };
    let key = arg(args, 0);
    ev.object_id(&key)?;
    ev.alloc_native(make_native(Order::Key(key, member, desc, arg(args, 1))))
}

class! {
    COMPARATOR = "Ljava/util/Comparator;" extends "" implements [];
    static "naturalOrder" "()Ljava/util/Comparator;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        ev.alloc_native(make_native(Order::Natural)).map(Some)
    };
    static "reverseOrder" "()Ljava/util/Comparator;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        ev.new_reverse_order(&EvalValue::Null).map(Some)
    };
    static "comparing" "(Ljava/util/function/Function;)Ljava/util/Comparator;" => |ev, _, name, _, args| {
        key_order(ev, name, args).map(Some)
    };
    static "comparing" "(Ljava/util/function/Function;Ljava/util/Comparator;)Ljava/util/Comparator;" => |ev, _, name, _, args| {
        key_order(ev, name, args).map(Some)
    };
    static "comparingInt" "(Ljava/util/function/ToIntFunction;)Ljava/util/Comparator;" => |ev, _, name, _, args| {
        key_order(ev, name, args).map(Some)
    };
    static "comparingLong" "(Ljava/util/function/ToLongFunction;)Ljava/util/Comparator;" => |ev, _, name, _, args| {
        key_order(ev, name, args).map(Some)
    };
}

// ---------------------------------------------------------------------------
// Collections, Arrays, List
// ---------------------------------------------------------------------------

/// `EMPTY_LIST` and its siblings, which `emptyList()` and the others return.
fn empty(ev: &mut Evaluator<'_, '_>, _: &str, name: &str, _: &str) -> EvalResult<EvalValue> {
    match name {
        "EMPTY_MAP" | "emptyMap" => ev.singleton("empty:map", super::maps::empty_map),
        "EMPTY_SET" | "emptySet" => ev.singleton("empty:set", |ev| {
            ev.new_coll("Ljava/util/Collections$EmptySet;", Kind::Frozen(Vec::new()))
        }),
        _ => ev.singleton("empty:list", |ev| {
            ev.new_coll(
                "Ljava/util/Collections$EmptyList;",
                Kind::Frozen(Vec::new()),
            )
        }),
    }
}

fn constant(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let (class, items) = match name {
        "emptyMap" | "emptyList" | "emptySet" => return empty(ev, "", name, "").map(Some),
        "singletonMap" => {
            return super::maps::singleton_map(ev, arg(args, 0), arg(args, 1)).map(Some);
        }
        "emptyIterator" | "emptyEnumeration" => {
            return ev.new_enumeration(Vec::new()).map(Some);
        }
        "singletonList" => ("Ljava/util/Collections$SingletonList;", vec![arg(args, 0)]),
        "singleton" => ("Ljava/util/Collections$SingletonSet;", vec![arg(args, 0)]),
        _ => {
            // nCopies(int, Object)
            let n = int(args, 0)?;
            if n < 0 {
                let msg = format!("List length = {n}");
                return ev.throw_java(IAE, Some(&msg));
            }
            if n as usize > limits().collection_items {
                return refuse(Reason::Budget, "collection item limit exceeded");
            }
            ev.charge(n as u64)?;
            (
                "Ljava/util/ImmutableCollections$ListN;",
                vec![arg(args, 1); n as usize],
            )
        }
    };
    ev.new_coll(class, Kind::Frozen(items)).map(Some)
}

fn wrapper(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let c = arg(args, 0);
    ev.object_id(&c)?;
    if name.starts_with("synchronized") {
        // One thread runs at a time here: the wrapper behaves as what it wraps.
        return Ok(Some(c));
    }
    if name.ends_with("Map") {
        return super::maps::unmodifiable_map(ev, &c).map(Some);
    }
    let class = if name.ends_with("List") {
        "Ljava/util/Collections$UnmodifiableRandomAccessList;"
    } else if name.ends_with("Set") {
        "Ljava/util/Collections$UnmodifiableSet;"
    } else {
        "Ljava/util/Collections$UnmodifiableCollection;"
    };
    ev.new_coll(class, Kind::Fixed(c)).map(Some)
}

fn algorithm(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let (a, b) = (arg(args, 0), arg(args, 1));
    match name {
        "sort" => {
            ev.java_call(&a, "sort", "(Ljava/util/Comparator;)V", &[b])?;
            void()
        }
        "reverse" => {
            let mut items = ev.coll_items(&a)?;
            items.reverse();
            ev.list_assign(&a, items)?;
            void()
        }
        "shuffle" => {
            // From the end, each element swaps with one of those before it.
            let mut items = ev.coll_items(&a)?;
            let rnd = if b.is_null() {
                ev.java_new("Ljava/util/Random;", "()V", &[])?
            } else {
                b
            };
            for i in (2..=items.len()).rev() {
                let n = EvalValue::I32(i as i32);
                let k = ev.java_call_int(&rnd, "nextInt", "(I)I", &[n])?;
                items.swap(i - 1, (k.max(0) as usize).min(i - 1));
            }
            ev.list_assign(&a, items)?;
            void()
        }
        "swap" => {
            let (i, j) = (
                index(ev, &a, int(args, 1)?, 0)?,
                index(ev, &a, int(args, 2)?, 0)?,
            );
            let x = ev.list_at(&a, i)?;
            let y = ev.list_set(&a, j, x)?;
            ev.list_set(&a, i, y)?;
            void()
        }
        "reverseOrder" => ev.new_reverse_order(&a).map(Some),
        "max" | "min" => {
            let mut best: Option<EvalValue> = None;
            for x in ev.coll_items(&a)? {
                let better = match &best {
                    None => true,
                    Some(y) => {
                        let c = ev.java_compare(&b, &x, y)?;
                        if name == "max" { c > 0 } else { c < 0 }
                    }
                };
                if better {
                    best = Some(x);
                }
            }
            match best {
                Some(x) => Ok(Some(x)),
                None => ev.throw_java(NO_SUCH, None),
            }
        }
        "frequency" => {
            let mut n = 0;
            for x in ev.coll_items(&a)? {
                n += i32::from(ev.java_equals(&b, &x)?);
            }
            ret_int(n)
        }
        "addAll" => {
            let items = match ev.heap.array_of(&b)?.map(|a| &a.data) {
                Some(ArrData::L(v)) => v.clone(),
                _ => return ev.throw_java(NPE, None),
            };
            let mut changed = false;
            for x in items {
                changed |= ev.java_call_int(&a, "add", "(Ljava/lang/Object;)Z", &[x])? != 0;
            }
            ret_bool(changed)
        }
        "fill" => {
            let n = ev.coll_len(&a)?;
            ev.list_assign(&a, vec![b; n])?;
            void()
        }
        "binarySearch" => {
            let cmp = arg(args, 2);
            let (mut lo, mut hi) = (0, ev.coll_len(&a)?);
            while lo < hi {
                let mid = usize::midpoint(lo, hi - 1);
                let x = ev.list_at(&a, mid)?;
                match ev.java_compare(&cmp, &x, &b)? {
                    0 => return ret_int(mid as i32),
                    c if c < 0 => lo = mid + 1,
                    _ => hi = mid,
                }
            }
            ret_int(-(lo as i32) - 1)
        }
        "enumeration" => {
            let items = ev.coll_items(&a)?;
            ev.new_enumeration(items).map(Some)
        }
        _ => {
            // list(Enumeration)
            let mut out = Vec::new();
            while ev.java_call_int(&a, "hasMoreElements", "()Z", &[])? != 0 {
                let x = ev.java_call(&a, "nextElement", "()Ljava/lang/Object;", &[])?;
                out.push(x.unwrap_or(EvalValue::Null));
            }
            debug_assert!(desc.starts_with("(Ljava/util/Enumeration;)"));
            ev.new_list(out).map(Some)
        }
    }
}

class! {
    COLLECTIONS = "Ljava/util/Collections;" extends "Ljava/lang/Object;" implements [];
    sget "EMPTY_LIST" "Ljava/util/List;" => empty;
    sget "EMPTY_SET" "Ljava/util/Set;" => empty;
    sget "EMPTY_MAP" "Ljava/util/Map;" => empty;
    static "emptyList" "()Ljava/util/List;" => constant;
    static "emptyMap" "()Ljava/util/Map;" => constant;
    static "emptySet" "()Ljava/util/Set;" => constant;
    static "emptyEnumeration" "()Ljava/util/Enumeration;" => constant;
    static "singletonList" "(Ljava/lang/Object;)Ljava/util/List;" => constant;
    static "singleton" "(Ljava/lang/Object;)Ljava/util/Set;" => constant;
    static "singletonMap" "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/Map;" => constant;
    static "nCopies" "(ILjava/lang/Object;)Ljava/util/List;" => constant;
    static "newSetFromMap" "(Ljava/util/Map;)Ljava/util/Set;" => |ev, _, _, _, args| {
        ev.charge(1)?;
        let map = arg(args, 0);
        let h = ev.map_of(&map)?;
        if self::map(&h, |m| m.len())? != 0 {
            return ev.throw_java(IAE, Some("Map is non-empty"));
        }
        ev.new_coll("Ljava/util/Collections$SetFromMap;", Kind::Set { map, view: false }).map(Some)
    };
    static "unmodifiableList" | "synchronizedList" "(Ljava/util/List;)Ljava/util/List;" => wrapper;
    static "unmodifiableMap" | "synchronizedMap" "(Ljava/util/Map;)Ljava/util/Map;" => wrapper;
    static "unmodifiableSet" | "synchronizedSet" "(Ljava/util/Set;)Ljava/util/Set;" => wrapper;
    static "unmodifiableCollection" | "synchronizedCollection" "(Ljava/util/Collection;)Ljava/util/Collection;" => wrapper;
    static "sort" "(Ljava/util/List;)V" => algorithm;
    static "sort" "(Ljava/util/List;Ljava/util/Comparator;)V" => algorithm;
    static "reverse" | "shuffle" "(Ljava/util/List;)V" => algorithm;
    static "shuffle" "(Ljava/util/List;Ljava/util/Random;)V" => algorithm;
    static "swap" "(Ljava/util/List;II)V" => algorithm;
    static "reverseOrder" "()Ljava/util/Comparator;" => algorithm;
    static "reverseOrder" "(Ljava/util/Comparator;)Ljava/util/Comparator;" => algorithm;
    static "max" | "min" "(Ljava/util/Collection;)Ljava/lang/Object;" => algorithm;
    static "max" | "min" "(Ljava/util/Collection;Ljava/util/Comparator;)Ljava/lang/Object;" => algorithm;
    static "frequency" "(Ljava/util/Collection;Ljava/lang/Object;)I" => algorithm;
    static "addAll" "(Ljava/util/Collection;[Ljava/lang/Object;)Z" => algorithm;
    static "fill" "(Ljava/util/List;Ljava/lang/Object;)V" => algorithm;
    static "binarySearch" "(Ljava/util/List;Ljava/lang/Object;)I" => algorithm;
    static "binarySearch" "(Ljava/util/List;Ljava/lang/Object;Ljava/util/Comparator;)I" => algorithm;
    static "enumeration" "(Ljava/util/Collection;)Ljava/util/Enumeration;" => algorithm;
    static "list" "(Ljava/util/Enumeration;)Ljava/util/ArrayList;" => algorithm;
}

/// `List.of(..)` and `List.copyOf(..)`.
fn list_of(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let items = if name == "copyOf" {
        ev.coll_items(&arg(args, 0))?
    } else if desc.starts_with("([") {
        match ev.heap.array_of(&arg(args, 0))?.map(|a| &a.data) {
            Some(ArrData::L(v)) => v.clone(),
            _ => return ev.throw_java(NPE, None),
        }
    } else {
        args.to_vec()
    };
    if items.iter().any(EvalValue::is_null) {
        return ev.throw_java(NPE, None);
    }
    ev.new_coll(
        "Ljava/util/ImmutableCollections$ListN;",
        Kind::Frozen(items),
    )
    .map(Some)
}

class! {
    LIST = "Ljava/util/List;" extends "" implements ["Ljava/util/Collection;"];
    static "of" "()Ljava/util/List;" => list_of;
    static "of" "(Ljava/lang/Object;)Ljava/util/List;" => list_of;
    static "of" "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/List;" => list_of;
    static "of" "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/List;" => list_of;
    static "of" "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/List;" => list_of;
    static "of" "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/List;" => list_of;
    static "of" "([Ljava/lang/Object;)Ljava/util/List;" => list_of;
    static "copyOf" "(Ljava/util/Collection;)Ljava/util/List;" => list_of;
}

impl Evaluator<'_, '_> {
    /// `Arrays.asList(array)`.
    pub(crate) fn arrays_as_list(&mut self, array: &EvalValue) -> Handled {
        self.charge(1)?;
        self.array_len(array)?;
        match self.heap.array_of(array)?.map(|a| &a.data) {
            Some(ArrData::L(_)) => {}
            _ => return refuse(Reason::Unmodelled, "Arrays.asList of a primitive array"),
        }
        self.new_coll("Ljava/util/Arrays$ArrayList;", Kind::Array(array.clone()))
            .map(Some)
    }

    /// `Arrays.sort(array[from .. to], cmp)` of an object array, `None` for a primitive one.
    pub(crate) fn arrays_sort(
        &mut self,
        array: &EvalValue,
        range: Option<(i32, i32)>,
        cmp: &EvalValue,
    ) -> Option<Handled> {
        let EvalValue::Ref(id) = array else {
            return None;
        };
        let Some(Obj::Array(a)) = self.heap.get(*id) else {
            return None;
        };
        let ArrData::L(items) = &a.data else {
            return None;
        };
        let mut items = items.clone();
        Some((|| {
            self.charge(1 + items.len() as u64)?;
            let n = items.len();
            let (from, to) = range.unwrap_or((0, n as i32));
            if from > to {
                let msg = format!("fromIndex({from}) > toIndex({to})");
                return self.throw_java(IAE, Some(&msg));
            }
            if from < 0 || to as usize > n {
                let msg = format!(
                    "Array index out of range: {}",
                    if from < 0 { from } else { to }
                );
                let class = "Ljava/lang/ArrayIndexOutOfBoundsException;";
                return self.throw_java(class, Some(&msg));
            }
            let (from, to) = (from as usize, to as usize);
            let part = items.get(from..to).unwrap_or(&[]).to_vec();
            let sorted = self.java_sort(part, cmp)?;
            if let Some(dst) = items.get_mut(from..to) {
                dst.clone_from_slice(&sorted);
            }
            if let ArrData::L(dst) = &mut self.heap.array_mut(array)?.data {
                *dst = items;
            }
            void()
        })())
    }
}

pub static ALL_CLASSES: &[&ClassDef] = &[
    &ABSTRACT_COLLECTION,
    &ABSTRACT_LIST,
    &ABSTRACT_SET,
    &ARRAY_LIST,
    &VECTOR,
    &STACK,
    &LINKED_LIST,
    &ARRAY_DEQUE,
    &PRIORITY_QUEUE,
    &HASH_SET,
    &LINKED_HASH_SET,
    &TREE_SET,
    &ITERATOR,
    &LIST_ITERATOR,
    &ENUMERATION,
    &AS_LIST,
    &SUB_LIST,
    &KEY_SET,
    &TREE_KEY_SET,
    &VALUES,
    &ENTRY_SET,
    &UNMODIFIABLE_COLLECTION,
    &UNMODIFIABLE_SET,
    &UNMODIFIABLE_LIST,
    &EMPTY_LIST,
    &SINGLETON_LIST,
    &IMMUTABLE_LIST,
    &EMPTY_SET,
    &SINGLETON_SET,
    &SET_FROM_MAP,
    &COPY_ON_WRITE_LIST,
    &CONCURRENT_LINKED_QUEUE,
    &CONCURRENT_LINKED_DEQUE,
    &COPY_ON_WRITE_SET,
    &KEY_SET_VIEW,
    &ORDER,
    &COMPARATOR,
    &COLLECTIONS,
    &LIST,
];
