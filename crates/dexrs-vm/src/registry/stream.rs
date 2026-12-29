//! `java.util.stream.Stream` over object arrays and collections, `Collectors.toList` and
//! `toSet`, and `Optional`.
//!
//! A stream is lazy, as Java's is: nothing is read before a terminal member runs, and then each
//! element goes through every step before the next one is read. The primitive streams are missing.

use super::builtins::make_native;
use super::collections::Coll;
use super::maps::NO_SUCH;
use super::support::{Handled, IAE, ISE, NPE, arg, int, long, lost_state, ret_bool, void, with};
use super::{ClassDef, NativeHandle};
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ArrData, EvalValue, ObjId};

const CONCURRENT: &str = "Ljava/util/ConcurrentModificationException;";
const OBJECT_TO_OBJECT: &str = "(Ljava/lang/Object;)Ljava/lang/Object;";

/// Where the elements come from when a terminal member runs.
#[derive(Debug)]
enum Source {
    /// `array[at .. end]`.
    Array {
        array: EvalValue,
        at: usize,
        end: usize,
    },
    /// A modelled collection, which must not change meanwhile.
    Coll(EvalValue),
    /// Any other collection, read with its iterator. The concurrent ones do not know their size.
    Iterable { of: EvalValue, sized: bool },
}

#[derive(Debug)]
enum Op {
    Filter(EvalValue),
    Map(EvalValue),
    /// How many elements may still pass.
    Limit(i64),
    /// How many elements are still dropped.
    Skip(i64),
}

#[derive(Debug)]
struct Pipeline {
    source: Source,
    ops: Vec<Op>,
}

/// `None` once a member has used it.
#[derive(Debug)]
struct Stream(Option<Pipeline>);

native_object!(Stream, _s => "Ljava/util/stream/ReferencePipeline;");

fn new_stream(ev: &mut Evaluator<'_, '_>, source: Source, ops: Vec<Op>) -> Handled {
    ev.alloc_native(make_native(Stream(Some(Pipeline { source, ops }))))
        .map(Some)
}

/// The steps of stream `h`, which only one member may use.
fn take(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<Pipeline> {
    ev.charge(1)?;
    match with::<Stream, _>(h, |s| s.0.take())? {
        Some(p) => Ok(p),
        None => ev.throw_java(ISE, Some("stream has already been operated upon or closed")),
    }
}

/// Argument 1, a functional object; `null` throws.
fn function(ev: &mut Evaluator<'_, '_>, args: &[EvalValue]) -> EvalResult<EvalValue> {
    let f = arg(args, 1);
    ev.object_id(&f)?;
    Ok(f)
}

fn test(ev: &mut Evaluator<'_, '_>, f: &EvalValue, x: &EvalValue) -> EvalResult<bool> {
    let x = std::slice::from_ref(x);
    Ok(ev.java_call_int(f, "test", "(Ljava/lang/Object;)Z", x)? != 0)
}

/// What `f.name()` or `f.name(args)` returns.
fn call(
    ev: &mut Evaluator<'_, '_>,
    f: &EvalValue,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<EvalValue> {
    Ok(ev
        .java_call(f, name, desc, args)?
        .unwrap_or(EvalValue::Null))
}

/// Takes `x` through `ops`; `None` when one of them drops it.
fn push(
    ev: &mut Evaluator<'_, '_>,
    ops: &mut [Op],
    mut x: EvalValue,
) -> EvalResult<Option<EvalValue>> {
    for op in ops {
        match op {
            Op::Filter(f) => {
                if !test(ev, f, &x)? {
                    return Ok(None);
                }
            }
            Op::Map(f) => x = call(ev, f, "apply", OBJECT_TO_OBJECT, &[x])?,
            Op::Limit(n) => *n -= 1,
            Op::Skip(0) => {}
            Op::Skip(n) => {
                *n -= 1;
                return Ok(None);
            }
        }
    }
    Ok(Some(x))
}

/// Passes the elements of `p` to `sink`, which says whether it wants more. A `short` member may
/// say no.
fn run(
    ev: &mut Evaluator<'_, '_>,
    p: Pipeline,
    short: bool,
    mut sink: impl FnMut(&mut Evaluator<'_, '_>, EvalValue) -> EvalResult<bool>,
) -> EvalResult<()> {
    let Pipeline { source, mut ops } = p;
    let short = short || ops.iter().any(|op| matches!(op, Op::Limit(_)));
    let full = |ops: &[Op]| ops.iter().any(|op| matches!(op, Op::Limit(0)));
    if full(&ops) {
        return Ok(());
    }
    match source {
        Source::Array { array, at, end } => {
            for i in at..end {
                ev.charge(1)?;
                let x = match ev.heap.array_of(&array)?.map(|a| &a.data) {
                    Some(ArrData::L(v)) => v.get(i).cloned().ok_or_else(lost_state)?,
                    _ => return Err(lost_state()),
                };
                if let Some(x) = push(ev, &mut ops, x)? {
                    if !sink(ev, x)? {
                        break;
                    }
                }
                if full(&ops) {
                    break;
                }
            }
        }
        Source::Coll(of) => {
            // Java looks for changes after each element where it may stop early, else at the end.
            let mods = ev.coll_mods(&of)?;
            for x in ev.coll_items(&of)? {
                ev.charge(1)?;
                let more = match push(ev, &mut ops, x)? {
                    Some(x) => sink(ev, x)?,
                    None => true,
                };
                if short && ev.coll_mods(&of)? != mods {
                    return ev.throw_java(CONCURRENT, None);
                }
                if !more || full(&ops) {
                    break;
                }
            }
            if ev.coll_mods(&of)? != mods {
                return ev.throw_java(CONCURRENT, None);
            }
        }
        Source::Iterable { of, .. } => {
            let it = call(ev, &of, "iterator", "()Ljava/util/Iterator;", &[])?;
            while ev.java_call_int(&it, "hasNext", "()Z", &[])? != 0 {
                let x = call(ev, &it, "next", "()Ljava/lang/Object;", &[])?;
                if let Some(x) = push(ev, &mut ops, x)? {
                    if !sink(ev, x)? {
                        break;
                    }
                }
                if full(&ops) {
                    break;
                }
            }
        }
    }
    Ok(())
}

/// The elements of `p`.
fn items(ev: &mut Evaluator<'_, '_>, p: Pipeline) -> EvalResult<Vec<EvalValue>> {
    let limit = dexrs_plugin::limits::limits().collection_items;
    let mut out = Vec::new();
    run(ev, p, false, |_, x| {
        if out.len() >= limit {
            return refuse(Reason::Budget, "collection item limit exceeded");
        }
        out.push(x);
        Ok(true)
    })?;
    Ok(out)
}

/// `filter`, `map`, `limit` and `skip`.
fn step(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    let op = match name {
        "filter" => Op::Filter(function(ev, args)?),
        "map" => Op::Map(function(ev, args)?),
        _ => {
            let n = long(args, 1)?;
            if n < 0 {
                return ev.throw_java(IAE, Some(&n.to_string()));
            }
            if name == "limit" {
                Op::Limit(n)
            } else {
                Op::Skip(n)
            }
        }
    };
    let Pipeline { source, mut ops } = take(ev, h)?;
    ops.push(op);
    new_stream(ev, source, ops)
}

/// `anyMatch`, `allMatch` and `noneMatch`, which stop at the element that decides.
fn matches(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    let f = function(ev, args)?;
    let p = take(ev, h)?;
    let mut decided = false;
    run(ev, p, true, |ev, x| {
        decided = test(ev, &f, &x)? != (name == "allMatch");
        Ok(!decided)
    })?;
    ret_bool(decided == (name == "anyMatch"))
}

fn for_each(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    let f = function(ev, args)?;
    let p = take(ev, h)?;
    run(ev, p, false, |ev, x| {
        ev.java_call(&f, "accept", "(Ljava/lang/Object;)V", &[x])?;
        Ok(true)
    })?;
    void()
}

fn count(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    let mut p = take(ev, h)?;
    // From API 34 on a stream that knows its size does not run its `map` functions for this.
    if !matches!(p.source, Source::Iterable { sized: false, .. })
        && !p.ops.iter().any(|op| matches!(op, Op::Filter(_)))
    {
        p.ops.retain(|op| !matches!(op, Op::Map(_)));
    }
    let mut n = 0;
    run(ev, p, false, |_, _| {
        n += 1;
        Ok(true)
    })?;
    Ok(Some(EvalValue::I64(n)))
}

fn find_first(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    let p = take(ev, h)?;
    let mut found = None;
    run(ev, p, true, |_, x| {
        found = Some(x);
        Ok(false)
    })?;
    match found {
        Some(x) if x.is_null() => ev.throw_java(NPE, None),
        x => optional(ev, x),
    }
}

class! {
    STREAM = "Ljava/util/stream/Stream;" extends "" implements ["Ljava/util/stream/BaseStream;"];
    fn "filter" "(Ljava/util/function/Predicate;)Ljava/util/stream/Stream;" => step;
    fn "map" "(Ljava/util/function/Function;)Ljava/util/stream/Stream;" => step;
    fn "limit" | "skip" "(J)Ljava/util/stream/Stream;" => step;
    fn "anyMatch" | "allMatch" | "noneMatch" "(Ljava/util/function/Predicate;)Z" => matches;
    fn "forEach" | "forEachOrdered" "(Ljava/util/function/Consumer;)V" => for_each;
    fn "count" "()J" => count;
    fn "findFirst" | "findAny" "()Ljava/util/Optional;" => find_first;
    fn "toArray" "()[Ljava/lang/Object;" => |ev, _, h, _, _, _| {
        let p = take(ev, h)?;
        let items = items(ev, p)?;
        ev.heap.array("[Ljava/lang/Object;", ArrData::L(items)).map(Some)
    };
    fn "toArray" "(Ljava/util/function/IntFunction;)[Ljava/lang/Object;" => |ev, _, h, _, _, args| {
        let p = take(ev, h)?;
        let items = items(ev, p)?;
        let n = items.len();
        let size = [EvalValue::I32(n as i32)];
        let array = call(ev, &arg(args, 1), "apply", "(I)Ljava/lang/Object;", &size)?;
        if ev.array_len(&array)? != n {
            return refuse(Reason::Unmodelled, "toArray generator of another size");
        }
        // `Collection.toArray` checks the element type as this member does.
        let list = ev.new_list(items)?;
        ev.java_call(&list, "toArray", "([Ljava/lang/Object;)[Ljava/lang/Object;", &[array])
    };
    fn "collect" "(Ljava/util/stream/Collector;)Ljava/lang/Object;" => |ev, _, h, _, _, args| {
        let collector = function(ev, args)?;
        let Some(c) = ev.native_of::<Collector>(&collector) else {
            return refuse(Reason::Unmodelled, "an app's own Collector");
        };
        let class = with::<Collector, _>(&c, |c| c.0)?;
        let p = take(ev, h)?;
        let into = ev.java_new(class, "()V", &[])?;
        run(ev, p, false, |ev, x| {
            ev.java_call_int(&into, "add", "(Ljava/lang/Object;)Z", &[x])?;
            Ok(true)
        })?;
        Ok(Some(into))
    };
}

class! {
    PIPELINE = "Ljava/util/stream/ReferencePipeline;" extends "Ljava/lang/Object;" implements ["Ljava/util/stream/Stream;"];
}

/// A collector into a new collection of this class.
#[derive(Debug)]
struct Collector(&'static str);

native_object!(Collector, _s => "Ljava/util/stream/Collectors$CollectorImpl;");

class! {
    COLLECTOR = "Ljava/util/stream/Collectors$CollectorImpl;" extends "Ljava/lang/Object;" implements ["Ljava/util/stream/Collector;"];
}

class! {
    COLLECTORS = "Ljava/util/stream/Collectors;" extends "Ljava/lang/Object;" implements [];
    static "toList" "()Ljava/util/stream/Collector;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        ev.alloc_native(make_native(Collector("Ljava/util/ArrayList;"))).map(Some)
    };
    static "toSet" "()Ljava/util/stream/Collector;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        ev.alloc_native(make_native(Collector("Ljava/util/HashSet;"))).map(Some)
    };
}

class! {
    COLLECTION = "Ljava/util/Collection;" extends "" implements ["Ljava/lang/Iterable;"];
    fn "stream" | "parallelStream" "()Ljava/util/stream/Stream;" => |ev, id, h, name, desc, _| {
        ev.charge(1)?;
        let this = EvalValue::Ref(id);
        let of = ev.unwrapped(&this)?;
        if of != this {
            return ev.java_call(&of, name, desc, &[]);
        }
        let class = h.borrow().class_desc();
        if class.contains("/CopyOnWrite") {
            // These give the elements they have now.
            let array = call(ev, &this, "toArray", "()[Ljava/lang/Object;", &[])?;
            return ev.arrays_stream(&[array]);
        }
        let concurrent = class.contains("/concurrent/");
        let source = if !concurrent && ev.native_of::<Coll>(&this).is_some() {
            Source::Coll(this)
        } else {
            Source::Iterable { of: this, sized: !concurrent }
        };
        new_stream(ev, source, Vec::new())
    };
}

impl Evaluator<'_, '_> {
    /// `Arrays.stream(array)` and `Arrays.stream(array, from, to)` of an object array.
    pub(crate) fn arrays_stream(&mut self, args: &[EvalValue]) -> Handled {
        self.charge(1)?;
        let array = arg(args, 0);
        let len = self.array_len(&array)?;
        if !matches!(
            self.heap.array_of(&array)?.map(|a| &a.data),
            Some(ArrData::L(_))
        ) {
            return refuse(Reason::Unmodelled, "stream of a primitive array");
        }
        let (from, to) = if args.len() > 1 {
            (int(args, 1)?, int(args, 2)?)
        } else {
            (0, len as i32)
        };
        let bad = if from > to {
            Some(format!("origin({from}) > fence({to})"))
        } else if from < 0 {
            Some(format!("Array index out of range: {from}"))
        } else if to as usize > len {
            Some(format!("Array index out of range: {to}"))
        } else {
            None
        };
        if let Some(message) = bad {
            let class = "Ljava/lang/ArrayIndexOutOfBoundsException;";
            return self.throw_java(class, Some(&message));
        }
        let source = Source::Array {
            array,
            at: from as usize,
            end: to as usize,
        };
        new_stream(self, source, Vec::new())
    }
}

/// `java.util.Optional`, whose value is never `null`.
#[derive(Debug)]
struct Optional(Option<EvalValue>);

native_object!(Optional, _s => "Ljava/util/Optional;");

fn optional(ev: &mut Evaluator<'_, '_>, x: Option<EvalValue>) -> Handled {
    if x.is_some() {
        return ev.alloc_native(make_native(Optional(x))).map(Some);
    }
    ev.singleton("empty:optional", |ev| {
        ev.alloc_native(make_native(Optional(None)))
    })
    .map(Some)
}

fn optional_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let x = with::<Optional, _>(h, |o| o.0.clone())?;
    match (name, x) {
        ("isPresent", x) => ret_bool(x.is_some()),
        ("isEmpty", x) => ret_bool(x.is_none()),
        ("ifPresent", Some(x)) => {
            ev.java_call(&arg(args, 1), "accept", "(Ljava/lang/Object;)V", &[x])?;
            void()
        }
        ("ifPresent", None) => void(),
        ("orElse", None) => Ok(Some(arg(args, 1))),
        ("orElseGet", None) => {
            call(ev, &arg(args, 1), "get", "()Ljava/lang/Object;", &[]).map(Some)
        }
        ("map", x) => {
            let f = function(ev, args)?;
            let y = match x {
                Some(x) => Some(call(ev, &f, "apply", OBJECT_TO_OBJECT, &[x])?),
                None => None,
            };
            optional(ev, y.filter(|y| !y.is_null()))
        }
        (_, Some(x)) => Ok(Some(x)),
        (_, None) => ev.throw_java(NO_SUCH, Some("No value present")),
    }
}

fn optional_object(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let x = with::<Optional, _>(h, |o| o.0.clone())?;
    match name {
        "hashCode" => {
            let hash = x.map_or(Ok(0), |x| ev.java_hash(&x))?;
            Ok(Some(EvalValue::I32(hash)))
        }
        "equals" => {
            let Some(other) = ev.native_of::<Optional>(&arg(args, 1)) else {
                return ret_bool(false);
            };
            match (x, with::<Optional, _>(&other, |o| o.0.clone())?) {
                (Some(x), Some(y)) => ret_bool(ev.nested(|ev| ev.java_equals(&x, &y))?),
                (x, y) => ret_bool(x.is_none() && y.is_none()),
            }
        }
        _ => {
            let text = match x {
                Some(x) => {
                    let mut text: Vec<u16> = "Optional[".encode_utf16().collect();
                    text.extend(ev.nested(|ev| ev.display(&x))?);
                    text.push(u16::from(b']'));
                    text
                }
                None => "Optional.empty".encode_utf16().collect(),
            };
            ev.new_units(text).map(Some)
        }
    }
}

class! {
    OPTIONAL = "Ljava/util/Optional;" extends "Ljava/lang/Object;" implements [];
    static "empty" "()Ljava/util/Optional;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        optional(ev, None)
    };
    static "of" | "ofNullable" "(Ljava/lang/Object;)Ljava/util/Optional;" => |ev, _, name, _, args| {
        ev.charge(1)?;
        let x = arg(args, 0);
        if x.is_null() && name == "of" {
            return ev.throw_java(NPE, None);
        }
        optional(ev, (!x.is_null()).then_some(x))
    };
    fn "isPresent" | "isEmpty" "()Z" => optional_call;
    fn "get" | "orElseThrow" "()Ljava/lang/Object;" => optional_call;
    fn "orElse" "(Ljava/lang/Object;)Ljava/lang/Object;" => optional_call;
    fn "orElseGet" "(Ljava/util/function/Supplier;)Ljava/lang/Object;" => optional_call;
    fn "ifPresent" "(Ljava/util/function/Consumer;)V" => optional_call;
    fn "map" "(Ljava/util/function/Function;)Ljava/util/Optional;" => optional_call;
    fn "hashCode" "()I" => optional_object;
    fn "equals" "(Ljava/lang/Object;)Z" => optional_object;
    fn "toString" "()Ljava/lang/String;" => optional_object;
}

pub static ALL_CLASSES: &[&ClassDef] = &[
    &STREAM,
    &PIPELINE,
    &COLLECTOR,
    &COLLECTORS,
    &COLLECTION,
    &OPTIONAL,
];
