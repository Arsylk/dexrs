//! `java.util.Arrays` and `System.arraycopy` (`docs/DEOBF.md` §3.2 "`Arrays` and
//! `System.arraycopy`"; the plugin's `ArraysHandler` and `PureFold`'s arraycopy): copies,
//! fills, `equals`, `hashCode`, `deepEquals`, `deepHashCode`, `binarySearch`, `toString`
//! and `deepToString` of primitive and `String` arrays.

use std::rc::Rc;

use super::{
    Host, JdkMember, arg, check_len, content_len, equals, hash_code, int, new_array, new_string,
    ok_bool, ok_int, size_arg, to_string, utf16,
};
use crate::jdk::boxes::long_to_string;
use crate::jdk::floats::decimal_text;
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{ArrData, EvalValue};

/// How deep `deepEquals`, `deepHashCode` and `deepToString` follow nested arrays before
/// refusing: a self-referential array would recurse without end (the original throws
/// `StackOverflowError`), and fuel alone does not bound the native stack.
const MAX_NESTING: usize = 64;

type R = EvalResult<Option<EvalValue>>;

/// The array argument `i`'s type descriptor and data, `None` for `null`.
fn array(host: &dyn Host, args: &[EvalValue], i: usize) -> EvalResult<Option<(Rc<str>, ArrData)>> {
    Ok(host
        .heap()
        .array_of(arg(args, i)?)?
        .map(|a| (Rc::clone(&a.ty), a.data.clone())))
}

/// The array argument `i`, non-null.
fn array_nn(host: &dyn Host, args: &[EvalValue], i: usize) -> EvalResult<(Rc<str>, ArrData)> {
    array(host, args, i)?.ok_or(Refusal::new(Reason::Throws, "null array"))
}

/// Whether reference `v` may be stored into an array whose component type is `component`,
/// decided without the program's hierarchy; `None` when only the hierarchy could tell.
fn store_fits(host: &dyn Host, component: &str, v: &EvalValue) -> Option<bool> {
    if v.is_null() || component == "Ljava/lang/Object;" {
        return Some(true);
    }
    let class = host.heap().runtime_desc(v)?;
    if *class == *component || super::is_jdk_supertype(&class, component) {
        return Some(true);
    }
    // A modelled JDK class is no subtype of any other class.
    (crate::value::BoxKind::of_class(&class).is_some() || &*class == "Ljava/lang/String;")
        .then_some(false)
}

/// The `Arrays` members whose home is Rust.
pub(crate) fn arrays_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let (params, _) = m
        .signature()
        .ok_or(Refusal::new(Reason::Unmodelled, "descriptor"))?;
    match m.name {
        "copyOf" => {
            let (ty, data) = array_nn(host, args, 0)?;
            let n = size_arg(host, args, 1)?;
            new_array(host, &ty, data.resized(n))
        }
        "copyOfRange" => {
            let (ty, data) = array_nn(host, args, 0)?;
            let (from, to) = (int(args, 1)?, int(args, 2)?);
            if from > to {
                return refuse(Reason::Throws, "from > to");
            }
            let from = usize::try_from(from)
                .ok()
                .filter(|&f| f <= data.len())
                .ok_or(Refusal::new(Reason::Throws, "from out of bounds"))?;
            let len = (to as i64 - from as i64) as usize;
            if len > super::MAX_SIZE_ARG {
                return refuse(Reason::Size, "copyOfRange");
            }
            check_len(host, len)?;
            let avail = (data.len() - from).min(len);
            let mut out = data
                .slice(from, from + avail)
                .ok_or(Refusal::new(Reason::Throws, "range"))?;
            out = out.resized(len);
            new_array(host, &ty, out)
        }
        "fill" => {
            let target = arg(args, 0)?.clone();
            let (ty, data) = array_nn(host, args, 0)?;
            let (from, to, vi) = if params.len() == 4 {
                let (from, to) = (int(args, 1)?, int(args, 2)?);
                if from > to {
                    return refuse(Reason::Throws, "from > to");
                }
                let (from, to) = super::begin_end(from, to, data.len())?;
                (from, to, 3)
            } else {
                (0, data.len(), 1)
            };
            let value = arg(args, vi)?.clone();
            if matches!(data, ArrData::L(_)) {
                let component = ty.strip_prefix('[').unwrap_or("");
                match store_fits(host, component, &value) {
                    Some(true) => {}
                    Some(false) => return refuse(Reason::Throws, "ArrayStoreException"),
                    None => return refuse(Reason::Unmodelled, "store type"),
                }
            }
            let a = host.heap_mut().array_mut(&target)?;
            for i in from..to {
                if !a.data.set(i, value.clone()) {
                    return refuse(Reason::Unmodelled, "fill value");
                }
            }
            Ok(None)
        }
        "equals" => {
            let a = array(host, args, 0)?;
            let b = array(host, args, 1)?;
            match (a, b) {
                (None, None) => ok_bool(true),
                (None, _) | (_, None) => ok_bool(false),
                (Some((_, a)), Some((_, b))) => {
                    let eq = arrays_equal(host, &a, &b, false, 0)?;
                    ok_bool(eq)
                }
            }
        }
        "deepEquals" => {
            let a = array(host, args, 0)?;
            let b = array(host, args, 1)?;
            match (a, b) {
                (None, None) => ok_bool(true),
                (None, _) | (_, None) => ok_bool(false),
                (Some((_, a)), Some((_, b))) => ok_bool(arrays_equal(host, &a, &b, true, 0)?),
            }
        }
        "hashCode" | "deepHashCode" => match array(host, args, 0)? {
            None => ok_int(0),
            Some((_, a)) => ok_int(array_hash(host, &a, m.name == "deepHashCode", 0)?),
        },
        "toString" | "deepToString" => match array(host, args, 0)? {
            None => new_string(host, utf16("null")),
            Some((_, a)) => {
                let mut out = Vec::new();
                let mut seen = vec![arg(args, 0)?.clone()];
                array_text(host, &a, m.name == "deepToString", &mut seen, &mut out)?;
                new_string(host, out)
            }
        },
        "binarySearch" => binary_search(host, &params, args),
        _ => refuse(Reason::Unmodelled, "Arrays member"),
    }
}

/// `Arrays.equals` (or `deepEquals` when `deep`) of two arrays, nested `depth` levels
/// deep. Each pair of reference elements charges one unit plus the elements it compares
/// (§3.3: a string's code units, a nested array's elements), and nesting deeper than
/// [`MAX_NESTING`] refuses.
fn arrays_equal(
    host: &mut dyn Host,
    a: &ArrData,
    b: &ArrData,
    deep: bool,
    depth: usize,
) -> EvalResult<bool> {
    if depth > MAX_NESTING {
        return refuse(Reason::Depth, "deepEquals nesting");
    }
    if !a.same_kind(b) || a.len() != b.len() {
        return Ok(false);
    }
    match (a, b) {
        (ArrData::F(x), ArrData::F(y)) => {
            Ok(x.iter().zip(y).all(|(p, q)| canon_f(*p) == canon_f(*q)))
        }
        (ArrData::D(x), ArrData::D(y)) => {
            Ok(x.iter().zip(y).all(|(p, q)| canon_d(*p) == canon_d(*q)))
        }
        (ArrData::L(x), ArrData::L(y)) => {
            for (p, q) in x.iter().zip(y) {
                let read = content_len(host.heap(), p).saturating_add(content_len(host.heap(), q));
                host.charge(1u64.saturating_add(read as u64))?;
                let eq = match (p, q) {
                    (p, q) if p.is_null() && q.is_null() => true,
                    (p, _) if p.is_null() => false,
                    (EvalValue::Ref(i), EvalValue::Ref(j)) if i == j => true,
                    (p, q) => {
                        let nested = deep.then(|| {
                            (
                                host.heap()
                                    .array_of(p)
                                    .ok()
                                    .flatten()
                                    .map(|a| a.data.clone()),
                                host.heap()
                                    .array_of(q)
                                    .ok()
                                    .flatten()
                                    .map(|a| a.data.clone()),
                            )
                        });
                        match nested {
                            Some((Some(pa), Some(qa))) => {
                                arrays_equal(host, &pa, &qa, true, depth + 1)?
                            }
                            Some((Some(_), None)) => false,
                            _ => equals(host, p, q)?,
                        }
                    }
                };
                if !eq {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        _ => Ok(a == b),
    }
}

fn canon_f(b: u32) -> u32 {
    if f32::from_bits(b).is_nan() {
        0x7fc0_0000
    } else {
        b
    }
}

fn canon_d(b: u64) -> u64 {
    if f64::from_bits(b).is_nan() {
        0x7ff8_0000_0000_0000
    } else {
        b
    }
}

/// `Arrays.hashCode` (or `deepHashCode`) of an array. Each reference element charges one
/// unit plus the elements its hash reads (§3.3).
fn array_hash(host: &mut dyn Host, a: &ArrData, deep: bool, depth: usize) -> EvalResult<i32> {
    if depth > MAX_NESTING {
        return refuse(Reason::Depth, "deepHashCode nesting");
    }
    let mix = |h: i32, e: i32| h.wrapping_mul(31).wrapping_add(e);
    let long_hash = |v: i64| (v ^ ((v as u64) >> 32) as i64) as i32;
    Ok(match a {
        ArrData::Z(v) => v
            .iter()
            .fold(1, |h, &e| mix(h, if e { 1231 } else { 1237 })),
        ArrData::B(v) => v.iter().fold(1, |h, &e| mix(h, i32::from(e))),
        ArrData::C(v) => v.iter().fold(1, |h, &e| mix(h, i32::from(e))),
        ArrData::S(v) => v.iter().fold(1, |h, &e| mix(h, i32::from(e))),
        ArrData::I(v) => v.iter().fold(1, |h, &e| mix(h, e)),
        ArrData::J(v) => v.iter().fold(1, |h, &e| mix(h, long_hash(e))),
        ArrData::F(v) => v.iter().fold(1, |h, &e| mix(h, canon_f(e) as i32)),
        ArrData::D(v) => v
            .iter()
            .fold(1, |h, &e| mix(h, long_hash(canon_d(e) as i64))),
        ArrData::L(v) => {
            let mut h = 1i32;
            for e in v {
                host.charge(1u64.saturating_add(content_len(host.heap(), e) as u64))?;
                let eh = if e.is_null() {
                    0
                } else if let (true, Ok(Some(inner))) = (deep, host.heap().array_of(e)) {
                    let inner = inner.data.clone();
                    array_hash(host, &inner, true, depth + 1)?
                } else {
                    hash_code(host, e)?
                };
                h = mix(h, eh);
            }
            h
        }
    })
}

/// `Arrays.toString` (or `deepToString`) of an array into `out`. Float and double elements
/// refuse outside the sandbox (§3.2: floating-point to decimal is not folded).
fn array_text(
    host: &mut dyn Host,
    a: &ArrData,
    deep: bool,
    seen: &mut Vec<EvalValue>,
    out: &mut Vec<u16>,
) -> EvalResult<()> {
    if seen.len() > MAX_NESTING {
        return refuse(Reason::Depth, "deepToString nesting");
    }
    let n = a.len();
    out.push(u16::from(b'['));
    if matches!(a, ArrData::F(_) | ArrData::D(_)) && !host.is_sandbox() {
        return refuse(Reason::Platform, "floating-point to decimal");
    }
    for i in 0..n {
        if i > 0 {
            out.extend(utf16(", ").iter());
        }
        check_len(host, out.len())?;
        let elem = a
            .get(i)
            .ok_or(Refusal::new(Reason::Unmodelled, "element"))?;
        let piece: Rc<[u16]> = match (a, &elem) {
            (ArrData::Z(_), EvalValue::I32(x)) => utf16(if *x != 0 { "true" } else { "false" }),
            (ArrData::C(_), EvalValue::I32(x)) => Rc::from(vec![*x as u16]),
            (ArrData::B(_) | ArrData::S(_) | ArrData::I(_), EvalValue::I32(x)) => {
                long_to_string(i64::from(*x), 10)
            }
            (ArrData::J(_), EvalValue::I64(x)) => long_to_string(*x, 10),
            (ArrData::F(_), EvalValue::I32(x)) => utf16(&decimal_text(true, i64::from(*x))),
            (ArrData::D(_), EvalValue::I64(x)) => utf16(&decimal_text(false, *x)),
            (ArrData::L(_), e) => {
                let e = e.clone();
                host.charge(content_len(host.heap(), &e) as u64)?;
                let nested = if deep {
                    host.heap()
                        .array_of(&e)
                        .ok()
                        .flatten()
                        .map(|x| x.data.clone())
                } else {
                    None
                };
                if let Some(inner) = nested {
                    if seen.contains(&e) {
                        utf16("[...]")
                    } else {
                        seen.push(e);
                        array_text(host, &inner, true, seen, out)?;
                        seen.pop();
                        continue;
                    }
                } else {
                    host.charge(1)?;
                    to_string(host, &e)?
                }
            }
            _ => return refuse(Reason::Unmodelled, "element"),
        };
        out.extend_from_slice(&piece);
    }
    out.push(u16::from(b']'));
    Ok(())
}

/// `Arrays.binarySearch`, folded only when the searched range is strictly increasing, so
/// that the answer does not depend on the algorithm (Harmony's and `OpenJDK`'s may differ on
/// duplicates).
fn binary_search(host: &mut dyn Host, params: &[&str], args: &[EvalValue]) -> R {
    let (_, data) = array_nn(host, args, 0)?;
    let (from, to, key_at) = if params.len() >= 4 {
        let (from, to) = (int(args, 1)?, int(args, 2)?);
        if from > to {
            return refuse(Reason::Throws, "from > to");
        }
        let (f, t) = super::begin_end(from, to, data.len())?;
        (f, t, 3)
    } else {
        (0, data.len(), 1)
    };
    if params.len() == 3 || params.len() == 5 {
        return refuse(Reason::Unmodelled, "binarySearch with a comparator");
    }
    // Each element as an ordering key: integers widened, floats by `Float.compare` order.
    let range = data
        .slice(from, to)
        .ok_or(Refusal::new(Reason::Throws, "range"))?;
    let keys: Vec<OrdKey> = match &range {
        ArrData::B(v) => v.iter().map(|&e| OrdKey::Int(i64::from(e))).collect(),
        ArrData::C(v) => v.iter().map(|&e| OrdKey::Int(i64::from(e))).collect(),
        ArrData::S(v) => v.iter().map(|&e| OrdKey::Int(i64::from(e))).collect(),
        ArrData::I(v) => v.iter().map(|&e| OrdKey::Int(i64::from(e))).collect(),
        ArrData::J(v) => v.iter().map(|&e| OrdKey::Int(e)).collect(),
        ArrData::F(v) => v
            .iter()
            .map(|&e| OrdKey::Float(f64::from(f32::from_bits(e))))
            .collect(),
        ArrData::D(v) => v
            .iter()
            .map(|&e| OrdKey::Float(f64::from_bits(e)))
            .collect(),
        ArrData::L(v) => {
            let mut out = Vec::with_capacity(to - from);
            for e in v {
                // Comparing a string reads its code units.
                host.charge(content_len(host.heap(), e) as u64)?;
                match host.heap().str_of(e)? {
                    Some(s) => out.push(OrdKey::Str(s)),
                    None => return refuse(Reason::Throws, "null element"),
                }
            }
            out
        }
        ArrData::Z(_) => return refuse(Reason::Unmodelled, "boolean binarySearch"),
    };
    let key = match &data {
        ArrData::J(_) => OrdKey::Int(super::long(args, key_at)?),
        ArrData::F(_) => OrdKey::Float(f64::from(super::float(args, key_at)?)),
        ArrData::D(_) => OrdKey::Float(super::double(args, key_at)?),
        ArrData::L(_) => match host.heap().str_of(arg(args, key_at)?)? {
            Some(s) => OrdKey::Str(s),
            None => return refuse(Reason::Throws, "null key"),
        },
        _ => OrdKey::Int(i64::from(int(args, key_at)?)),
    };
    host.charge(keys.len() as u64)?;
    if keys
        .iter()
        .zip(keys.iter().skip(1))
        .any(|(x, y)| x.cmp_key(y) != std::cmp::Ordering::Less)
    {
        return refuse(Reason::Platform, "binarySearch of an unsorted range");
    }
    let pos = keys.partition_point(|k| k.cmp_key(&key) == std::cmp::Ordering::Less);
    let found = keys
        .get(pos)
        .is_some_and(|k| k.cmp_key(&key) == std::cmp::Ordering::Equal);
    let at = (from + pos) as i32;
    ok_int(if found { at } else { -at - 1 })
}

/// An element of a searched range.
enum OrdKey {
    Int(i64),
    Float(f64),
    Str(Rc<[u16]>),
}

impl OrdKey {
    fn cmp_key(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        match (self, other) {
            (Self::Int(a), Self::Int(b)) => a.cmp(b),
            (Self::Float(a), Self::Float(b)) => {
                // `Float.compare`/`Double.compare` order, by `floatToIntBits`: -0.0 < 0.0,
                // and every NaN, whatever its sign bit, equal to every other and last.
                match (a.is_nan(), b.is_nan()) {
                    (true, true) => Ordering::Equal,
                    (true, false) => Ordering::Greater,
                    (false, true) => Ordering::Less,
                    (false, false) => a.total_cmp(b),
                }
            }
            (Self::Str(a), Self::Str(b)) => {
                for (x, y) in a.iter().zip(b.iter()) {
                    if x != y {
                        return x.cmp(y);
                    }
                }
                a.len().cmp(&b.len())
            }
            _ => Ordering::Equal,
        }
    }
}

/// `System.arraycopy(src, srcPos, dst, dstPos, length)` between evaluator arrays.
pub(crate) fn arraycopy(host: &mut dyn Host, _m: &JdkMember, args: &[EvalValue]) -> R {
    let (src_ty, src) = array_nn(host, args, 0)?;
    let dst_v = arg(args, 2)?.clone();
    let (dst_ty, dst) = array_nn(host, args, 2)?;
    let (sp, dp, len) = (int(args, 1)?, int(args, 3)?, int(args, 4)?);
    if !src.same_kind(&dst) {
        return refuse(Reason::Throws, "ArrayStoreException");
    }
    let (s0, s1) = super::range_of(sp, len, src.len())?;
    let (d0, _) = super::range_of(dp, len, dst.len())?;
    let piece = src
        .slice(s0, s1)
        .ok_or(Refusal::new(Reason::Throws, "range"))?;
    if let ArrData::L(items) = &piece {
        if src_ty != dst_ty {
            let component = dst_ty.strip_prefix('[').unwrap_or("");
            for v in items {
                match store_fits(host, component, v) {
                    Some(true) => {}
                    Some(false) => return refuse(Reason::Throws, "ArrayStoreException"),
                    None => return refuse(Reason::Unmodelled, "store type"),
                }
            }
        }
    }
    let n = piece.len();
    let a = host.heap_mut().array_mut(&dst_v)?;
    for i in 0..n {
        if let Some(v) = piece.get(i) {
            a.data.set(d0 + i, v);
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floating_keys_order_as_compare_does() {
        let k = |v: f64| OrdKey::Float(v);
        assert_eq!(k(-0.0).cmp_key(&k(0.0)), std::cmp::Ordering::Less);
        assert_eq!(k(1.0).cmp_key(&k(f64::NAN)), std::cmp::Ordering::Less);
        assert_eq!(k(2.0).cmp_key(&k(2.0)), std::cmp::Ordering::Equal);
        // A NaN with the sign bit set is a NaN like any other: last, equal to them.
        let neg_nan = f64::from_bits(0xfff8_0000_0000_0000);
        assert_eq!(k(neg_nan).cmp_key(&k(f64::NAN)), std::cmp::Ordering::Equal);
        assert_eq!(k(1.0).cmp_key(&k(neg_nan)), std::cmp::Ordering::Less);
        assert_eq!(
            k(neg_nan).cmp_key(&k(f64::INFINITY)),
            std::cmp::Ordering::Greater
        );
        assert_eq!(k(-0.0).cmp_key(&k(0.0)), std::cmp::Ordering::Less);
    }
}
