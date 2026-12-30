//! `java.lang.String`, `StringBuilder` and `StringBuffer` over UTF-16 code units
//! (`docs/DEOBF.md` §3.2 "Strings and builders"; the plugin's `StringHandler` and
//! `StringBuilderHandler`), and the case conversions of §3.5.

use std::rc::Rc;

use super::{
    Host, JdkMember, arg, begin_end, char_seq, char_seq_arg, chars, check_len, hash_code, int,
    locale_language, long, new_array, new_string, ok_bool, ok_int, range_of, size_arg, string,
    to_string, utf16,
};
use crate::jdk::boxes::{int_to_string, long_to_string};
use crate::jdk::charset::{decode, encode};
use crate::jdk::floats::decimal_text;
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{ArrData, BoxKind, CharsetKind, EvalValue, Obj, ObjId};

type R = EvalResult<Option<EvalValue>>;

/// `String.hashCode()`: `s[0]*31^(n-1) + ... + s[n-1]`, wrapping.
#[must_use]
pub fn java_hash(s: &[u16]) -> i32 {
    s.iter()
        .fold(0i32, |h, &c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

fn is_high(c: u16) -> bool {
    (0xD800..=0xDBFF).contains(&c)
}

fn is_low(c: u16) -> bool {
    (0xDC00..=0xDFFF).contains(&c)
}

/// `Character.codePointAt(seq, index)` over `s`, `index` in range.
pub(crate) fn code_point_at(s: &[u16], i: usize) -> i32 {
    let c1 = s.get(i).copied().unwrap_or(0);
    if is_high(c1) {
        if let Some(&c2) = s.get(i + 1) {
            if is_low(c2) {
                return to_code_point(c1, c2);
            }
        }
    }
    i32::from(c1)
}

/// `Character.codePointBefore(seq, index)` over `s`, `index` in `1..=len`.
pub(crate) fn code_point_before(s: &[u16], i: usize) -> i32 {
    let c2 = s.get(i - 1).copied().unwrap_or(0);
    if is_low(c2) && i >= 2 {
        if let Some(&c1) = s.get(i - 2) {
            if is_high(c1) {
                return to_code_point(c1, c2);
            }
        }
    }
    i32::from(c2)
}

fn to_code_point(high: u16, low: u16) -> i32 {
    ((i32::from(high) - 0xD800) << 10) + (i32::from(low) - 0xDC00) + 0x10000
}

/// `Character.codePointCount(seq, begin, end)`.
pub(crate) fn code_point_count(s: &[u16], begin: usize, end: usize) -> usize {
    let mut n = end - begin;
    let mut i = begin;
    while i < end {
        if s.get(i).copied().is_some_and(is_high)
            && i + 1 < end
            && s.get(i + 1).copied().is_some_and(is_low)
        {
            n -= 1;
            i += 1;
        }
        i += 1;
    }
    n
}

/// `Character.offsetByCodePoints(seq, index, offset)`; `None` where it throws.
pub(crate) fn offset_by_code_points(s: &[u16], index: i32, offset: i32) -> Option<i32> {
    let len = s.len();
    let mut x = usize::try_from(index).ok().filter(|&x| x <= len)?;
    if offset >= 0 {
        for _ in 0..offset {
            if x >= len {
                return None;
            }
            let hi = *s.get(x)?;
            x += 1;
            if is_high(hi) && x < len && s.get(x).copied().is_some_and(is_low) {
                x += 1;
            }
        }
    } else {
        for _ in offset..0 {
            if x == 0 {
                return None;
            }
            x -= 1;
            let lo = *s.get(x)?;
            if is_low(lo) && x > 0 && s.get(x - 1).copied().is_some_and(is_high) {
                x -= 1;
            }
        }
    }
    i32::try_from(x).ok()
}

/// The UTF-16 encoding of code point `cp`, `None` for an invalid code point.
pub(crate) fn code_point_units(cp: i32) -> Option<Vec<u16>> {
    match cp {
        0..=0xFFFF => Some(vec![cp as u16]),
        0x1_0000..=0x10_FFFF => {
            let v = cp - 0x1_0000;
            Some(vec![
                (0xD800 + (v >> 10)) as u16,
                (0xDC00 + (v & 0x3FF)) as u16,
            ])
        }
        _ => None,
    }
}

/// `String.indexOf(int ch, int from)`.
fn index_of_char(s: &[u16], ch: i32, from: i32) -> i32 {
    let from = from.max(0) as usize;
    if from >= s.len() {
        return -1;
    }
    if ch < 0x1_0000 {
        if ch < 0 {
            return -1;
        }
        return s
            .get(from..)
            .unwrap_or(&[])
            .iter()
            .position(|&c| i32::from(c) == ch)
            .map_or(-1, |p| (from + p) as i32);
    }
    match code_point_units(ch) {
        Some(needle) => index_of(s, &needle, from as i32),
        None => -1,
    }
}

/// `String.lastIndexOf(int ch, int from)`.
fn last_index_of_char(s: &[u16], ch: i32, from: i32) -> i32 {
    if from < 0 || s.is_empty() {
        return -1;
    }
    let from = (from as usize).min(s.len() - 1);
    if ch < 0x1_0000 {
        if ch < 0 {
            return -1;
        }
        return s
            .get(..=from)
            .unwrap_or(&[])
            .iter()
            .rposition(|&c| i32::from(c) == ch)
            .map_or(-1, |p| p as i32);
    }
    match code_point_units(ch) {
        Some(needle) => last_index_of(s, &needle, from as i32),
        None => -1,
    }
}

/// A linear-time search for one needle (Knuth-Morris-Pratt over code units): the work of
/// a search is bounded by the lengths of the text and the needle, which §3.3 charges.
struct Finder<'t> {
    t: &'t [u16],
    /// For each prefix of `t`, the length of its longest proper border.
    fail: Vec<usize>,
}

impl<'t> Finder<'t> {
    fn new(t: &'t [u16]) -> Self {
        let mut fail = vec![0usize; t.len()];
        let mut k = 0usize;
        for (i, &c) in t.iter().enumerate().skip(1) {
            while k > 0 && t.get(k) != Some(&c) {
                k = fail.get(k - 1).copied().unwrap_or(0);
            }
            if t.get(k) == Some(&c) {
                k += 1;
            }
            if let Some(f) = fail.get_mut(i) {
                *f = k;
            }
        }
        Self { t, fail }
    }

    /// The first occurrence of the needle in `s` starting at or after `from`.
    fn find(&self, s: &[u16], from: usize) -> Option<usize> {
        let n = self.t.len();
        if n == 0 {
            return (from <= s.len()).then_some(from);
        }
        let mut k = 0usize;
        for (i, &c) in s.iter().enumerate().skip(from) {
            while k > 0 && self.t.get(k) != Some(&c) {
                k = self.fail.get(k - 1).copied().unwrap_or(0);
            }
            if self.t.get(k) == Some(&c) {
                k += 1;
            }
            if k == n {
                return Some(i + 1 - n);
            }
        }
        None
    }
}

/// `String.indexOf(String str, int from)`.
pub(crate) fn index_of(s: &[u16], t: &[u16], from: i32) -> i32 {
    let from = from.max(0) as usize;
    if from >= s.len() {
        return if t.is_empty() { s.len() as i32 } else { -1 };
    }
    if t.is_empty() {
        return from as i32;
    }
    if t.len() > s.len() - from {
        return -1;
    }
    Finder::new(t).find(s, from).map_or(-1, |i| i as i32)
}

/// `String.lastIndexOf(String str, int from)`: the first occurrence in the reversed text
/// before `from + t.len()`, found as forwards.
pub(crate) fn last_index_of(s: &[u16], t: &[u16], from: i32) -> i32 {
    if t.len() > s.len() || from < 0 {
        return -1;
    }
    let right = s.len() - t.len();
    let from = (from as usize).min(right);
    if t.is_empty() {
        return from as i32;
    }
    let end = from + t.len();
    let rev_s: Vec<u16> = s.get(..end).unwrap_or(&[]).iter().rev().copied().collect();
    let rev_t: Vec<u16> = t.iter().rev().copied().collect();
    Finder::new(&rev_t)
        .find(&rev_s, 0)
        .map_or(-1, |j| (end - j - t.len()) as i32)
}

/// `String.compareTo`.
pub(crate) fn compare(a: &[u16], b: &[u16]) -> i32 {
    for (x, y) in a.iter().zip(b) {
        if x != y {
            return i32::from(*x) - i32::from(*y);
        }
    }
    a.len() as i32 - b.len() as i32
}

/// `String.regionMatches(toffset, other, ooffset, len)` without case folding.
fn region_matches(s: &[u16], to: i32, other: &[u16], oo: i32, len: i32) -> bool {
    if to < 0 || oo < 0 {
        return false;
    }
    let (to, oo) = (to as usize, oo as usize);
    if i64::from(len) > s.len() as i64 - to as i64
        || i64::from(len) > other.len() as i64 - oo as i64
    {
        return false;
    }
    if len <= 0 {
        return true;
    }
    let len = len as usize;
    s.get(to..to + len) == other.get(oo..oo + len)
}

/// `s[b..e]`, refused (the original throws) when out of bounds.
fn sub(s: &[u16], b: usize, e: usize) -> EvalResult<&[u16]> {
    s.get(b..e)
        .ok_or(Refusal::new(Reason::Throws, "range out of bounds"))
}

/// The receiver as a non-null string.
fn this(host: &dyn Host, args: &[EvalValue]) -> EvalResult<Rc<[u16]>> {
    string(host, args, 0)
}

/// The `String` instance and static members whose home is Rust.
pub(crate) fn string_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let d = m.descriptor;
    match m.name {
        "<init>" => string_init(host, m, args),
        "length" => ok_int(this(host, args)?.len() as i32),
        "isEmpty" => ok_bool(this(host, args)?.is_empty()),
        "charAt" => {
            let s = this(host, args)?;
            let i = int(args, 1)?;
            usize::try_from(i).ok().and_then(|i| s.get(i)).map_or_else(
                || refuse(Reason::Throws, "charAt index"),
                |&c| ok_int(i32::from(c)),
            )
        }
        "codePointAt" => {
            let s = this(host, args)?;
            let i = int(args, 1)?;
            match usize::try_from(i).ok().filter(|&i| i < s.len()) {
                Some(i) => ok_int(code_point_at(&s, i)),
                None => refuse(Reason::Throws, "codePointAt index"),
            }
        }
        "codePointBefore" => {
            let s = this(host, args)?;
            let i = int(args, 1)?;
            match usize::try_from(i).ok().filter(|&i| i >= 1 && i <= s.len()) {
                Some(i) => ok_int(code_point_before(&s, i)),
                None => refuse(Reason::Throws, "codePointBefore index"),
            }
        }
        "codePointCount" => {
            let s = this(host, args)?;
            let (b, e) = begin_end(int(args, 1)?, int(args, 2)?, s.len())?;
            ok_int(code_point_count(&s, b, e) as i32)
        }
        "offsetByCodePoints" => {
            let s = this(host, args)?;
            match offset_by_code_points(&s, int(args, 1)?, int(args, 2)?) {
                Some(x) => ok_int(x),
                None => refuse(Reason::Throws, "offsetByCodePoints"),
            }
        }
        "substring" | "subSequence" => {
            let s = this(host, args)?;
            let end = if args.len() == 3 {
                int(args, 2)?
            } else {
                s.len() as i32
            };
            let (b, e) = begin_end(int(args, 1)?, end, s.len())?;
            new_string(host, sub(&s, b, e)?)
        }
        "concat" => {
            let s = this(host, args)?;
            let t = string(host, args, 1)?;
            let mut out = s.to_vec();
            out.extend_from_slice(&t);
            new_string(host, out)
        }
        "indexOf" | "lastIndexOf" => {
            let s = this(host, args)?;
            let last = m.name == "lastIndexOf";
            let from = if args.len() == 3 {
                int(args, 2)?
            } else if last {
                i32::MAX
            } else {
                0
            };
            if d.starts_with("(I") {
                let ch = int(args, 1)?;
                if ch > 0xFFFF && host.opts().min_sdk < crate::platform::STRING_SUPPLEMENTARY_FROM {
                    return refuse(Reason::Platform, "indexOf of a supplementary code point");
                }
                ok_int(if last {
                    last_index_of_char(&s, ch, from)
                } else {
                    index_of_char(&s, ch, from)
                })
            } else {
                let t = string(host, args, 1)?;
                ok_int(if last {
                    last_index_of(&s, &t, from)
                } else {
                    index_of(&s, &t, from)
                })
            }
        }
        "equals" => {
            let s = this(host, args)?;
            let other = arg(args, 1)?;
            match other {
                o if o.is_null() => ok_bool(false),
                EvalValue::Ref(id) => match host.heap().get(*id) {
                    Some(Obj::Str(t)) => ok_bool(*s == **t),
                    _ => ok_bool(false),
                },
                EvalValue::Opaque(_) => refuse(Reason::Opaque, "equals with opaque"),
                _ => ok_bool(false),
            }
        }
        "equalsIgnoreCase" => {
            let s = this(host, args)?;
            let other = arg(args, 1)?;
            match other {
                o if o.is_null() => ok_bool(false),
                EvalValue::Ref(id) => match host.heap().get(*id) {
                    Some(Obj::Str(t)) => {
                        if s.len() != t.len() {
                            return ok_bool(false);
                        }
                        let eq = s.iter().zip(t.iter()).all(|(&a, &b)| {
                            if a == b {
                                return true;
                            }
                            if a < 128 && b < 128 {
                                return (a as u8).eq_ignore_ascii_case(&(b as u8));
                            }
                            match (char::from_u32(u32::from(a)), char::from_u32(u32::from(b))) {
                                (Some(ca), Some(cb)) => {
                                    ca.to_uppercase().eq(cb.to_uppercase())
                                        || ca.to_lowercase().eq(cb.to_lowercase())
                                }
                                _ => false,
                            }
                        });
                        ok_bool(eq)
                    }
                    _ => ok_bool(false),
                },
                EvalValue::Opaque(_) => refuse(Reason::Opaque, "equalsIgnoreCase with opaque"),
                _ => ok_bool(false),
            }
        }
        "hashCode" => ok_int(java_hash(&this(host, args)?)),
        "compareTo" => {
            let s = this(host, args)?;
            let t = match host.heap().str_of(arg(args, 1)?) {
                Ok(Some(t)) => t,
                Ok(None) => return refuse(Reason::Throws, "compareTo null"),
                Err(e) if e.reason == Reason::Unmodelled => {
                    return refuse(Reason::Throws, "compareTo of another class");
                }
                Err(e) => return Err(e),
            };
            ok_int(compare(&s, &t))
        }
        "compareToIgnoreCase" => {
            let s = this(host, args)?;
            let t = match host.heap().str_of(arg(args, 1)?) {
                Ok(Some(t)) => t,
                Ok(None) => return refuse(Reason::Throws, "compareToIgnoreCase null"),
                Err(e) => return Err(e),
            };
            for (&a, &b) in s.iter().zip(t.iter()) {
                if a != b {
                    let au = char::from_u32(u32::from(a))
                        .and_then(|c| c.to_uppercase().next())
                        .and_then(|c| c.to_lowercase().next())
                        .map_or(u32::from(a), u32::from);
                    let bu = char::from_u32(u32::from(b))
                        .and_then(|c| c.to_uppercase().next())
                        .and_then(|c| c.to_lowercase().next())
                        .map_or(u32::from(b), u32::from);
                    if au != bu {
                        return ok_int(au as i32 - bu as i32);
                    }
                }
            }
            ok_int(s.len() as i32 - t.len() as i32)
        }
        "isBlank" => {
            let s = this(host, args)?;
            let blank = s
                .iter()
                .all(|&u| char::from_u32(u32::from(u)).is_some_and(char::is_whitespace));
            ok_bool(blank)
        }
        "strip" | "stripLeading" | "stripTrailing" => {
            let s = this(host, args)?;
            let is_ws = |&u: &u16| char::from_u32(u32::from(u)).is_some_and(char::is_whitespace);
            let start = if m.name == "stripTrailing" {
                0
            } else {
                s.iter().position(|u| !is_ws(u)).unwrap_or(s.len())
            };
            let end = if m.name == "stripLeading" {
                s.len()
            } else {
                s.iter()
                    .rposition(|u| !is_ws(u))
                    .map_or(0, |p| p + 1)
                    .max(start)
            };
            if start == 0 && end == s.len() {
                return Ok(Some(arg(args, 0)?.clone()));
            }
            new_string(host, sub(&s, start, end)?)
        }
        "startsWith" => {
            let s = this(host, args)?;
            let p = string(host, args, 1)?;
            let off = if args.len() == 3 { int(args, 2)? } else { 0 };
            ok_bool(
                usize::try_from(off)
                    .ok()
                    .and_then(|o| s.get(o..o.checked_add(p.len())?))
                    .is_some_and(|w| *w == *p),
            )
        }
        "endsWith" => {
            let s = this(host, args)?;
            let p = string(host, args, 1)?;
            ok_bool(s.ends_with(&p))
        }
        "contains" => {
            let s = this(host, args)?;
            let t = char_seq_arg(host, args, 1)?;
            ok_bool(index_of(&s, &t, 0) >= 0)
        }
        "contentEquals" => {
            let s = this(host, args)?;
            let t = char_seq_arg(host, args, 1)?;
            ok_bool(*s == *t)
        }
        "regionMatches" => {
            let s = this(host, args)?;
            if d.starts_with("(Z") {
                if int(args, 1)? != 0 {
                    return refuse(Reason::HelperAbsent, "regionMatches ignoring case");
                }
                let other = string(host, args, 3)?;
                ok_bool(region_matches(
                    &s,
                    int(args, 2)?,
                    &other,
                    int(args, 4)?,
                    int(args, 5)?,
                ))
            } else {
                let other = string(host, args, 2)?;
                ok_bool(region_matches(
                    &s,
                    int(args, 1)?,
                    &other,
                    int(args, 3)?,
                    int(args, 4)?,
                ))
            }
        }
        "replace" => {
            let s = this(host, args)?;
            if d == "(CC)Ljava/lang/String;" {
                let (from, to) = (int(args, 1)? as u16, int(args, 2)? as u16);
                if !s.contains(&from) {
                    // Both implementations return the receiver itself.
                    return Ok(Some(arg(args, 0)?.clone()));
                }
                let out: Vec<u16> = s.iter().map(|&c| if c == from { to } else { c }).collect();
                return new_string(host, out);
            }
            let target = char_seq_arg(host, args, 1)?;
            let repl = char_seq_arg(host, args, 2)?;
            if target.is_empty() && host.opts().min_sdk < crate::platform::STRING_SUPPLEMENTARY_FROM
            {
                // android-1.6_r1 loops without end on an empty target.
                return refuse(Reason::Platform, "replace with an empty target");
            }
            // The result's length is known before it is built, and bounded first (§3.3).
            let limit = super::MAX_RESULT_LEN.min(host.opts().max_table_size as usize);
            let out = replace_all_literal(&s, &target, &repl, limit)
                .ok_or(Refusal::new(Reason::Size, "replace result"))?;
            new_string(host, out)
        }
        "toCharArray" => {
            let s = this(host, args)?;
            new_array(host, "[C", ArrData::C(s.to_vec()))
        }
        "getBytes" => {
            let s = this(host, args)?;
            let cs = match d {
                "()[B" => default_charset(host)?,
                "(Ljava/lang/String;)[B" => named_charset(host, args, 1)?,
                _ => super::charset_of(host, arg(args, 1)?)?,
            };
            utf16_bom_check(host, cs)?;
            let bytes = encode(&s, cs)?;
            new_array(host, "[B", ArrData::B(bytes))
        }
        "trim" => {
            let s = this(host, args)?;
            let start = s.iter().position(|&c| c > 0x20).unwrap_or(s.len());
            let end = s.iter().rposition(|&c| c > 0x20).map_or(start, |p| p + 1);
            if start == 0 && end == s.len() {
                return Ok(Some(arg(args, 0)?.clone()));
            }
            new_string(host, sub(&s, start, end)?)
        }
        "intern" => {
            let s = this(host, args)?;
            new_string(host, s)
        }
        "toString" => {
            this(host, args)?;
            Ok(Some(arg(args, 0)?.clone()))
        }
        "valueOf" | "copyValueOf" => value_of(host, m, args),
        "split" => split(host, args),
        "join" => {
            let delim = char_seq_arg(host, args, 0)?;
            let items = match host.heap().array_of(arg(args, 1)?)? {
                Some(a) => match &a.data {
                    ArrData::L(v) => v.clone(),
                    _ => return refuse(Reason::Unmodelled, "join elements"),
                },
                None => return refuse(Reason::Throws, "join null array"),
            };
            let mut out = Vec::new();
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.extend_from_slice(&delim);
                }
                match char_seq(host, item)? {
                    Some(t) => out.extend_from_slice(&t),
                    None => out.extend_from_slice(&utf16("null")),
                }
                check_len(host, out.len())?;
            }
            new_string(host, out)
        }
        "repeat" => {
            let s = this(host, args)?;
            let n = int(args, 1)?;
            if n < 0 {
                return refuse(Reason::Throws, "repeat count");
            }
            let total = s
                .len()
                .checked_mul(n as usize)
                .ok_or(Refusal::new(Reason::Size, "repeat"))?;
            check_len(host, total)?;
            if n == 1 {
                return Ok(Some(arg(args, 0)?.clone()));
            }
            new_string(host, s.repeat(n as usize))
        }
        "toUpperCase" | "toLowerCase" => case_convert(host, m, args),
        "format" => string_format(host, m, args),
        _ => refuse(Reason::Unmodelled, "String member"),
    }
}

/// `String.replace(CharSequence, CharSequence)`: every non-overlapping occurrence of
/// `target`, left to right, replaced; an empty target inserts the replacement before every
/// code unit and at the end. `None`, before anything is built, when the result would be
/// longer than `limit`.
pub(crate) fn replace_all_literal(
    s: &[u16],
    target: &[u16],
    repl: &[u16],
    limit: usize,
) -> Option<Vec<u16>> {
    if target.is_empty() {
        let total = s
            .len()
            .checked_add(s.len().checked_add(1)?.checked_mul(repl.len())?)?;
        if total > limit {
            return None;
        }
        let mut out = Vec::with_capacity(total);
        for &c in s {
            out.extend_from_slice(repl);
            out.push(c);
        }
        out.extend_from_slice(repl);
        return Some(out);
    }
    let finder = Finder::new(target);
    let mut matches = Vec::new();
    let mut at = 0;
    while let Some(p) = finder.find(s, at) {
        matches.push(p);
        at = p + target.len();
    }
    let removed = matches.len().checked_mul(target.len())?;
    let added = matches.len().checked_mul(repl.len())?;
    let total = s.len().checked_sub(removed)?.checked_add(added)?;
    if total > limit {
        return None;
    }
    let mut out = Vec::with_capacity(total);
    let mut from = 0;
    for p in matches {
        out.extend_from_slice(s.get(from..p).unwrap_or(&[]));
        out.extend_from_slice(repl);
        from = p + target.len();
    }
    out.extend_from_slice(s.get(from..).unwrap_or(&[]));
    Some(out)
}

/// The default charset: UTF-8 on Android (§3.2; §3.6 P3).
fn default_charset(host: &dyn Host) -> EvalResult<CharsetKind> {
    if host.opts().min_sdk < crate::platform::DEFAULT_CHARSET_FROM {
        return refuse(Reason::Platform, "default charset");
    }
    Ok(CharsetKind::Utf8)
}

/// `UTF-16` with its byte-order mark folds only from API 24, where libcore's converter is
/// `OpenJDK`'s (the ICU-based converters of earlier releases were not compared).
fn utf16_bom_check(host: &dyn Host, cs: CharsetKind) -> EvalResult<()> {
    if cs == CharsetKind::Utf16 && host.opts().min_sdk < crate::platform::UTF16_BOM_FROM {
        return refuse(Reason::Platform, "UTF-16 with a byte-order mark");
    }
    Ok(())
}

/// The charset named by string argument `i` (`UnsupportedEncodingException` refuses).
fn named_charset(host: &dyn Host, args: &[EvalValue], i: usize) -> EvalResult<CharsetKind> {
    let name = string(host, args, i)?;
    super::charset_by_name(&name, host.opts().min_sdk)
        .ok_or(Refusal::new(Reason::Unmodelled, "charset name"))
}

/// The `String` constructors §3.2 models.
fn string_init(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let units: Rc<[u16]> = match m.descriptor {
        "()V" => Rc::from(Vec::new()),
        "(Ljava/lang/String;)V" => string(host, args, 1)?,
        "(Ljava/lang/StringBuilder;)V" | "(Ljava/lang/StringBuffer;)V" => {
            char_seq_arg(host, args, 1)?
        }
        "([C)V" => chars(host, args, 1)?.into(),
        "([CII)V" => {
            let c = chars(host, args, 1)?;
            let (b, e) = range_of(int(args, 2)?, int(args, 3)?, c.len())?;
            Rc::from(sub(&c, b, e)?)
        }
        "([BI)V" => {
            let b = super::bytes(host, args, 1)?;
            let hi = ((int(args, 2)? as u32 & 0xFF) << 8) as u16;
            check_len(host, b.len())?;
            host.charge(b.len() as u64)?;
            b.iter()
                .map(|&x| hi | u16::from(x as u8))
                .collect::<Vec<u16>>()
                .into()
        }
        "([BIII)V" => {
            let b = super::bytes(host, args, 1)?;
            let hi = ((int(args, 2)? as u32 & 0xFF) << 8) as u16;
            let (from, to) = range_of(int(args, 3)?, int(args, 4)?, b.len())?;
            check_len(host, to - from)?;
            host.charge((to - from) as u64)?;
            b.get(from..to)
                .unwrap_or(&[])
                .iter()
                .map(|&x| hi | u16::from(x as u8))
                .collect::<Vec<u16>>()
                .into()
        }
        d if d.starts_with("([B") => {
            let b = super::bytes(host, args, 1)?;
            let (from, to, cs_at) = if d.starts_with("([BII") {
                let (from, to) = range_of(int(args, 2)?, int(args, 3)?, b.len())?;
                (from, to, 4)
            } else {
                (0, b.len(), 2)
            };
            let cs = if d.contains("Ljava/lang/String;") {
                named_charset(host, args, cs_at)?
            } else if d.contains("Charset;") {
                super::charset_of(host, arg(args, cs_at)?)?
            } else {
                default_charset(host)?
            };
            utf16_bom_check(host, cs)?;
            decode(b.get(from..to).unwrap_or(&[]), cs)?.into()
        }
        _ => return refuse(Reason::Unmodelled, "String constructor"),
    };
    check_len(host, units.len())?;
    construct(host, args, Obj::Str(units))
}

/// Replaces the uninitialised receiver of a constructor with the constructed object.
pub(crate) fn construct(host: &mut dyn Host, args: &[EvalValue], obj: Obj) -> R {
    let EvalValue::Ref(id) = arg(args, 0)? else {
        return refuse(Reason::Unmodelled, "constructor receiver");
    };
    let id = *id;
    match host.heap().get(id) {
        Some(Obj::Uninit(c)) if **c == *obj.class() => {}
        _ => return refuse(Reason::Unmodelled, "constructor receiver"),
    }
    let n = match &obj {
        Obj::Str(s) => s.len(),
        Obj::Builder { text, .. } => text.len(),
        _ => 0,
    };
    host.heap_mut().charge(n)?;
    if let Some(slot) = host.heap_mut().get_mut(id) {
        *slot = obj;
    }
    Ok(None)
}

/// `String.valueOf` and `copyValueOf`.
fn value_of(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let units: Rc<[u16]> = match m.descriptor {
        "(Z)Ljava/lang/String;" => utf16(if int(args, 0)? != 0 { "true" } else { "false" }),
        "(C)Ljava/lang/String;" => Rc::from(vec![int(args, 0)? as u16]),
        "(I)Ljava/lang/String;" => int_to_string(i64::from(int(args, 0)?), 10),
        "(J)Ljava/lang/String;" => long_to_string(long(args, 0)?, 10),
        "([C)Ljava/lang/String;" => chars(host, args, 0)?.into(),
        "([CII)Ljava/lang/String;" => {
            let c = chars(host, args, 0)?;
            let (b, e) = range_of(int(args, 1)?, int(args, 2)?, c.len())?;
            Rc::from(sub(&c, b, e)?)
        }
        "(Ljava/lang/Object;)Ljava/lang/String;" => {
            let v = arg(args, 0)?.clone();
            let s = to_string(host, &v)?;
            // `String.valueOf(s)` of a string returns the string itself.
            if let EvalValue::Ref(id) = &v {
                if matches!(host.heap().get(*id), Some(Obj::Str(_))) {
                    return Ok(Some(v));
                }
            }
            s
        }
        _ => return refuse(Reason::Unmodelled, "valueOf"),
    };
    new_string(host, units)
}

/// `String.split` with a pattern of one literal character, or a backslash and a
/// metacharacter (§3.2; §3.6 P9); every other pattern goes to the helper.
fn split(host: &mut dyn Host, args: &[EvalValue]) -> R {
    let s = this(host, args)?;
    let regex = string(host, args, 1)?;
    let limit = if args.len() == 3 { int(args, 2)? } else { 0 };
    let Some(ch) = split_literal(&regex) else {
        return refuse(Reason::HelperAbsent, "split pattern");
    };
    if host.opts().min_sdk < crate::platform::SPLIT_FROM {
        return refuse(Reason::Platform, "split");
    }
    let parts = split_on(&s, ch, limit);
    let mut items = Vec::with_capacity(parts.len());
    // Every part is a new string, even the receiver's own text when nothing matched (the
    // releases differ on that identity, and distinct strings never compare equal here).
    for (b, e) in parts {
        items.push(host.heap_mut().string(sub(&s, b, e)?)?);
    }
    new_array(host, "[Ljava/lang/String;", ArrData::L(items))
}

/// The metacharacters of `String.split`'s fast paths: `OpenJDK`'s (`.$|()[{^?*+\\`) and
/// Harmony's `Splitter.METACHARACTERS` (which adds `]` and `}`), so that a pattern both take
/// as one literal character is one here.
const META: &[u8] = b".$|()[]{}^?*+\\";

/// The literal character a `split` pattern stands for, when it is one literal character
/// or a backslash and a metacharacter.
pub(crate) fn split_literal(regex: &[u16]) -> Option<u16> {
    match *regex {
        [c] if !((0xD800..=0xDFFF).contains(&c) || c < 0x80 && META.contains(&(c as u8))) => {
            Some(c)
        }
        [0x5C, c] if c < 0x80 && META.contains(&(c as u8)) => Some(c),
        _ => None,
    }
}

/// The JDK's `String.split` fast path over the literal `ch`: the parts as ranges of `s`.
pub(crate) fn split_on(s: &[u16], ch: u16, limit: i32) -> Vec<(usize, usize)> {
    let limited = limit > 0;
    let mut list = Vec::new();
    let mut off = 0usize;
    let mut found = false;
    while let Some(p) = s.get(off..).unwrap_or(&[]).iter().position(|&c| c == ch) {
        found = true;
        let next = off + p;
        if !limited || (list.len() as i64) < i64::from(limit) - 1 {
            list.push((off, next));
            off = next + 1;
        } else {
            list.push((off, s.len()));
            off = s.len();
            break;
        }
        if off > s.len() {
            break;
        }
    }
    if !found {
        return vec![(0, s.len())];
    }
    if !limited || (list.len() as i64) < i64::from(limit) {
        list.push((off, s.len()));
    }
    if limit == 0 {
        while list.last().is_some_and(|(b, e)| b == e) {
            list.pop();
        }
    }
    list
}

/// Case conversion in the sandbox, whose default locale is `en_US`: the full Unicode mapping,
/// `None` for a locale with rules of its own (or an unpaired surrogate).
fn sandbox_case(host: &dyn Host, args: &[EvalValue], s: &[u16], upper: bool) -> Option<Rc<[u16]>> {
    if let Some(EvalValue::Ref(id)) = args.get(1) {
        match host.heap().get(*id) {
            Some(Obj::Locale(l))
                if crate::platform::ascii_case_locale(super::locale_language(l)) => {}
            _ => return None,
        }
    } else if args.len() > 1 {
        return None;
    }
    let text = String::from_utf16(s).ok()?;
    let out = if upper {
        text.to_uppercase()
    } else {
        text.to_lowercase()
    };
    Some(out.encode_utf16().collect())
}

/// `toUpperCase` and `toLowerCase` under §3.5: without a locale only for ASCII strings with
/// no `I` or `i`; with a modelled constant locale for any ASCII string.
fn case_convert(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let s = this(host, args)?;
    let upper = m.name == "toUpperCase";
    if host.is_sandbox() {
        if let Some(out) = sandbox_case(host, args, &s, upper) {
            return new_string(host, out);
        }
    }
    if !s.iter().all(|&c| c < 0x80) {
        return refuse(Reason::HelperAbsent, "case conversion of non-ASCII");
    }
    if m.descriptor.starts_with("()") {
        if s.iter().any(|&c| c == 0x49 || c == 0x69) {
            return refuse(Reason::Locale, "default-locale case conversion of I or i");
        }
        if host.opts().min_sdk < crate::platform::DEFAULT_LOCALE_CASE_FROM {
            return refuse(Reason::Locale, "default-locale case conversion");
        }
    } else {
        let lang = match arg(args, 1)? {
            EvalValue::Ref(id) => match host.heap().get(*id) {
                Some(Obj::Locale(l)) => Rc::clone(l),
                _ => return refuse(Reason::Locale, "locale"),
            },
            v if v.is_null() => return refuse(Reason::Throws, "null locale"),
            _ => return refuse(Reason::Locale, "locale"),
        };
        if !crate::platform::ascii_case_locale(super::locale_language(&lang)) {
            return refuse(Reason::Locale, "locale");
        }
    }
    let out: Vec<u16> = s
        .iter()
        .map(|&c| {
            let b = c as u8;
            u16::from(if upper {
                b.to_ascii_uppercase()
            } else {
                b.to_ascii_lowercase()
            })
        })
        .collect();
    if *out == *s {
        return Ok(Some(arg(args, 0)?.clone()));
    }
    new_string(host, out)
}

/// Maximum field width `String.format` accepts before refusing with [`Reason::Size`].
const MAX_FORMAT_WIDTH: usize = 4096;

/// What `String.format` may assume about its locale. A conversion that needs more refuses.
#[derive(Clone, Copy, Default)]
struct FmtLocale {
    /// `%d` prints ASCII digits.
    ascii_digits: bool,
    /// `%S` and `%C` map ASCII letters as English does (`'i'` to `'I'`).
    ascii_upper: bool,
    /// The decimal separator, where it is known.
    decimal: Option<char>,
}

impl FmtLocale {
    /// The locale with `Locale.toString()` text `tag`. Only the languages here are known to
    /// format with ASCII digits; Arabic, Persian and others have digits of their own.
    fn of_tag(tag: &str) -> Self {
        let ascii_upper = matches!(
            locale_language(tag),
            "" | "en"
                | "cs"
                | "da"
                | "de"
                | "es"
                | "fi"
                | "fr"
                | "hu"
                | "it"
                | "ja"
                | "ko"
                | "nb"
                | "nl"
                | "pl"
                | "pt"
                | "ro"
                | "ru"
                | "sk"
                | "sv"
                | "uk"
                | "zh"
        );
        let decimal = match tag {
            "" | "en" | "en_US" | "en_GB" | "en_CA" | "ja" | "ja_JP" | "ko" | "ko_KR" | "zh"
            | "zh_CN" | "zh_TW" => Some('.'),
            "de" | "de_DE" | "es" | "es_ES" | "fr" | "fr_FR" | "it" | "it_IT" | "pl" | "pl_PL"
            | "tr" | "tr_TR" => Some(','),
            _ => None,
        };
        Self {
            ascii_digits: ascii_upper || locale_language(tag) == "tr",
            ascii_upper,
            decimal,
        }
    }
}

/// The varargs `Object[]` passed to `String.format`.
enum FmtArgs {
    Null,
    Opaque,
    Slice(Vec<EvalValue>),
}

/// Parsed flags of a `java.util.Formatter` format specifier.
#[derive(Clone, Copy, Default)]
struct FmtFlags {
    left_justify: bool,
    alternate: bool,
    plus: bool,
    leading_space: bool,
    zero_pad: bool,
    group: bool,
    parentheses: bool,
    previous: bool,
}

impl FmtFlags {
    fn any(self) -> bool {
        self.left_justify
            || self.alternate
            || self.plus
            || self.leading_space
            || self.zero_pad
            || self.group
            || self.parentheses
            || self.previous
    }

    fn any_except_left(self) -> bool {
        self.alternate
            || self.plus
            || self.leading_space
            || self.zero_pad
            || self.group
            || self.parentheses
            || self.previous
    }

    fn any_general_illegal(self) -> bool {
        self.plus || self.leading_space || self.zero_pad || self.group || self.parentheses
    }

    fn parse_one(&mut self, c: u16) -> EvalResult<bool> {
        let slot = match c {
            0x2D => &mut self.left_justify,  // '-'
            0x23 => &mut self.alternate,     // '#'
            0x2B => &mut self.plus,          // '+'
            0x20 => &mut self.leading_space, // ' '
            0x30 => &mut self.zero_pad,      // '0'
            0x2C => &mut self.group,         // ','
            0x28 => &mut self.parentheses,   // '('
            0x3C => &mut self.previous,      // '<'
            _ => return Ok(false),
        };
        if *slot {
            return refuse(Reason::Throws, "duplicate format flag");
        }
        *slot = true;
        Ok(true)
    }
}

/// Classifies the `Locale` argument of `String.format(Locale, String, Object[])`.
fn classify_format_locale(host: &dyn Host, v: &EvalValue) -> EvalResult<FmtLocale> {
    if v.is_null() {
        return Ok(FmtLocale::of_tag(""));
    }
    match v {
        EvalValue::Opaque(_) => Ok(FmtLocale::default()),
        EvalValue::Ref(id) => match host.heap().get(*id) {
            Some(Obj::Locale(tag)) => Ok(FmtLocale::of_tag(tag)),
            Some(Obj::Recipe { ty, .. }) if &**ty == "Ljava/util/Locale;" => {
                Ok(FmtLocale::default())
            }
            Some(Obj::Remote { class, .. }) if &**class == "Ljava/util/Locale;" => {
                Ok(FmtLocale::default())
            }
            _ => refuse(Reason::Unmodelled, "format locale"),
        },
        _ => refuse(Reason::Unmodelled, "format locale"),
    }
}

/// Parses an optional `argument_index$` (1-based) starting at `*i`.
fn parse_format_arg_index(fmt: &[u16], i: &mut usize) -> EvalResult<Option<usize>> {
    let mut j = *i;
    while let Some(&c) = fmt.get(j) {
        if (0x30..=0x39).contains(&c) {
            j += 1;
        } else {
            break;
        }
    }
    if j > *i && fmt.get(j) == Some(&u16::from(b'$')) {
        let mut idx: u32 = 0;
        for &c in fmt.get(*i..j).unwrap_or(&[]) {
            let d = u32::from(c - 0x30);
            idx = idx
                .checked_mul(10)
                .and_then(|v| v.checked_add(d))
                .ok_or(Refusal::new(Reason::Throws, "format argument index"))?;
        }
        if idx == 0 || idx > i32::MAX as u32 {
            return refuse(Reason::Throws, "format argument index");
        }
        *i = j + 1;
        return Ok(Some(idx as usize));
    }
    Ok(None)
}

/// Parses an optional field width starting at `*i`, refusing widths above [`MAX_FORMAT_WIDTH`].
fn parse_format_width(fmt: &[u16], i: &mut usize) -> EvalResult<Option<usize>> {
    let start = *i;
    let mut w: usize = 0;
    while let Some(&c) = fmt.get(*i) {
        if (0x30..=0x39).contains(&c) {
            let d = usize::from(c - 0x30);
            w = w.saturating_mul(10).saturating_add(d);
            *i += 1;
        } else {
            break;
        }
    }
    if *i == start {
        return Ok(None);
    }
    if w > MAX_FORMAT_WIDTH {
        return refuse(Reason::Size, "format width");
    }
    Ok(Some(w))
}

/// Parses an optional `.precision` starting at `*i`.
fn parse_format_precision(fmt: &[u16], i: &mut usize) -> EvalResult<Option<usize>> {
    if fmt.get(*i) != Some(&u16::from(b'.')) {
        return Ok(None);
    }
    *i += 1;
    let start = *i;
    let mut p: u32 = 0;
    while let Some(&c) = fmt.get(*i) {
        if (0x30..=0x39).contains(&c) {
            let d = u32::from(c - 0x30);
            p = p
                .checked_mul(10)
                .and_then(|v| v.checked_add(d))
                .ok_or(Refusal::new(Reason::Throws, "format precision"))?;
            *i += 1;
        } else {
            break;
        }
    }
    if *i == start || p > i32::MAX as u32 {
        return refuse(Reason::Throws, "format precision");
    }
    Ok(Some(p as usize))
}

/// Resolves the argument for one format specifier, updating sequential/previous index state.
fn resolve_format_arg(
    varargs: &FmtArgs,
    arg_index: Option<usize>,
    previous: bool,
    last_ordinary: &mut usize,
    last_index: &mut Option<usize>,
) -> EvalResult<EvalValue> {
    let idx = if previous {
        let Some(prev) = *last_index else {
            return refuse(Reason::Throws, "missing format argument");
        };
        prev
    } else if let Some(explicit) = arg_index {
        *last_index = Some(explicit);
        explicit
    } else {
        *last_ordinary = last_ordinary
            .checked_add(1)
            .ok_or(Refusal::new(Reason::Throws, "format argument index"))?;
        *last_index = Some(*last_ordinary);
        *last_ordinary
    };
    match varargs {
        FmtArgs::Null => Ok(EvalValue::Null),
        FmtArgs::Opaque => refuse(Reason::Opaque, "opaque format args"),
        FmtArgs::Slice(items) => items
            .get(idx - 1)
            .cloned()
            .ok_or(Refusal::new(Reason::Throws, "missing format argument")),
    }
}

/// Uppercases ASCII UTF-16 code units for `%S` and `%C`, refusing non-ASCII or locale-sensitive
/// `'i'` when the locale is not known to map ASCII by the root/English rules.
fn uppercase_format_units(units: &[u16], locale: FmtLocale) -> EvalResult<Vec<u16>> {
    let mut out = Vec::with_capacity(units.len());
    for &c in units {
        if c >= 0x80 {
            return refuse(Reason::Locale, "non-ASCII uppercase format");
        }
        if !locale.ascii_upper && c == u16::from(b'i') {
            return refuse(Reason::Locale, "locale-dependent uppercase of i");
        }
        out.push(u16::from((c as u8).to_ascii_uppercase()));
    }
    Ok(out)
}

/// Appends raw UTF-16 code units to `out`, enforcing size caps and fuel charges beforehand.
fn push_format_units(host: &mut dyn Host, out: &mut Vec<u16>, units: &[u16]) -> EvalResult<()> {
    let new_len = out
        .len()
        .checked_add(units.len())
        .ok_or(Refusal::new(Reason::Size, "format result"))?;
    check_len(host, new_len)?;
    host.charge(units.len() as u64)?;
    out.extend_from_slice(units);
    Ok(())
}

/// Appends space-padded UTF-16 code units to `out`, enforcing size caps and fuel charges first.
fn push_format_padded(
    host: &mut dyn Host,
    out: &mut Vec<u16>,
    units: &[u16],
    width: Option<usize>,
    left_justify: bool,
) -> EvalResult<()> {
    let pad = width.map_or(0, |w| w.saturating_sub(units.len()));
    let total = units
        .len()
        .checked_add(pad)
        .ok_or(Refusal::new(Reason::Size, "format result"))?;
    let new_len = out
        .len()
        .checked_add(total)
        .ok_or(Refusal::new(Reason::Size, "format result"))?;
    check_len(host, new_len)?;
    host.charge(total as u64)?;
    if left_justify {
        out.extend_from_slice(units);
        out.resize(out.len() + pad, u16::from(b' '));
    } else {
        out.resize(out.len() + pad, u16::from(b' '));
        out.extend_from_slice(units);
    }
    Ok(())
}

/// Appends a formatted integer with prefix, optional zero/space padding, and width/fuel caps.
fn push_format_number(
    host: &mut dyn Host,
    out: &mut Vec<u16>,
    prefix: &str,
    digits: &str,
    width: Option<usize>,
    flags: FmtFlags,
) -> EvalResult<()> {
    let content_len = prefix.len() + digits.len();
    let pad = width.map_or(0, |w| w.saturating_sub(content_len));
    let total = content_len
        .checked_add(pad)
        .ok_or(Refusal::new(Reason::Size, "format result"))?;
    let new_len = out
        .len()
        .checked_add(total)
        .ok_or(Refusal::new(Reason::Size, "format result"))?;
    check_len(host, new_len)?;
    host.charge(total as u64)?;
    if flags.zero_pad {
        for b in prefix.bytes() {
            out.push(u16::from(b));
        }
        out.resize(out.len() + pad, u16::from(b'0'));
        for b in digits.bytes() {
            out.push(u16::from(b));
        }
    } else if flags.left_justify {
        for b in prefix.bytes() {
            out.push(u16::from(b));
        }
        for b in digits.bytes() {
            out.push(u16::from(b));
        }
        out.resize(out.len() + pad, u16::from(b' '));
    } else {
        out.resize(out.len() + pad, u16::from(b' '));
        for b in prefix.bytes() {
            out.push(u16::from(b));
        }
        for b in digits.bytes() {
            out.push(u16::from(b));
        }
    }
    Ok(())
}

/// `v`, finite and not negative, with `prec` digits after the point. `java.util.Formatter`
/// rounds the shortest decimal digits of the value half up, not its exact binary value:
/// `%.2f` of 1.005 is `1.01`.
pub(super) fn fixed_half_up(v: f64, prec: usize) -> Option<String> {
    let text = format!("{v:e}");
    let (mantissa, exp) = text.split_once('e')?;
    let mut digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).collect();
    // The value is 0.DIGITS * 10^point.
    let mut point = exp.parse::<i64>().ok()? + 1;
    let keep = point + i64::try_from(prec).ok()?;
    match usize::try_from(keep) {
        Ok(keep) if keep < digits.len() => {
            let up = digits.get(keep).is_some_and(|d| *d >= b'5');
            digits.truncate(keep);
            if up {
                let nines = digits.iter().rev().take_while(|d| **d == b'9').count();
                digits.truncate(keep - nines);
                if let Some(d) = digits.last_mut() {
                    *d += 1;
                } else {
                    digits.push(b'1');
                    point += 1;
                }
            }
        }
        Ok(_) => {}
        Err(_) => digits.clear(),
    }
    let digit = |at: i64| {
        let known = usize::try_from(at).ok().and_then(|at| digits.get(at));
        known.map_or('0', |d| char::from(*d))
    };
    let mut out = String::new();
    if point < 1 {
        out.push('0');
    }
    out.extend((0..point).map(digit));
    if prec > 0 {
        out.push('.');
        out.extend((point..point + i64::try_from(prec).ok()?).map(digit));
    }
    Some(out)
}

/// Formatting options for a single `%s` / `%S` specifier on an `Obj::Builder`.
#[derive(Clone, Copy)]
struct FmtBuilderSpec {
    width: Option<usize>,
    precision: Option<usize>,
    left_justify: bool,
    upper: bool,
    locale: FmtLocale,
}

/// Formats an `Obj::Builder` for `%s` / `%S` by slicing its UTF-16 buffer directly (capped
/// to `precision`), enforcing size bounds and fuel charges before reading or copying.
fn push_format_builder(
    host: &mut dyn Host,
    out: &mut Vec<u16>,
    id: ObjId,
    spec: FmtBuilderSpec,
) -> EvalResult<()> {
    let take = match host.heap().get(id) {
        Some(Obj::Builder { text, .. }) => spec.precision.map_or(text.len(), |p| text.len().min(p)),
        _ => return refuse(Reason::Unmodelled, "format builder"),
    };
    let pad = spec.width.map_or(0, |w| w.saturating_sub(take));
    let total = take
        .checked_add(pad)
        .ok_or(Refusal::new(Reason::Size, "format result"))?;
    let new_len = out
        .len()
        .checked_add(total)
        .ok_or(Refusal::new(Reason::Size, "format result"))?;
    check_len(host, new_len)?;
    host.charge(total as u64)?;
    let Some(Obj::Builder { text, .. }) = host.heap().get(id) else {
        return refuse(Reason::Unmodelled, "format builder");
    };
    let slice = text.get(..take).unwrap_or(&[]);
    if spec.upper {
        let up = uppercase_format_units(slice, spec.locale)?;
        if spec.left_justify {
            out.extend_from_slice(&up);
            out.resize(out.len() + pad, u16::from(b' '));
        } else {
            out.resize(out.len() + pad, u16::from(b' '));
            out.extend_from_slice(&up);
        }
    } else if spec.left_justify {
        out.extend_from_slice(slice);
        out.resize(out.len() + pad, u16::from(b' '));
    } else {
        out.resize(out.len() + pad, u16::from(b' '));
        out.extend_from_slice(slice);
    }
    Ok(())
}

/// Deterministic, locale-independent `String.format(String, Object[])` and
/// `String.format(Locale, String, Object[])`.
fn string_format(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let (fmt_idx, varargs_idx, has_locale) = if m.descriptor.starts_with("(Ljava/util/Locale;") {
        (1, 2, true)
    } else {
        (0, 1, false)
    };
    let fmt = string(host, args, fmt_idx)?;
    let locale = if has_locale {
        classify_format_locale(host, arg(args, 0)?)?
    } else {
        // Outside the sandbox `Locale.getDefault()` is not known.
        host.default_locale()
            .map_or_else(FmtLocale::default, |tag| FmtLocale::of_tag(&tag))
    };
    let varargs = match arg(args, varargs_idx)? {
        v if v.is_null() => FmtArgs::Null,
        EvalValue::Opaque(_) => FmtArgs::Opaque,
        v => match host.heap().array_of(v)? {
            Some(a) => match &a.data {
                ArrData::L(items) => FmtArgs::Slice(items.clone()),
                _ => return refuse(Reason::Unmodelled, "format args not Object[]"),
            },
            None => FmtArgs::Null,
        },
    };

    host.charge(fmt.len() as u64)?;
    let mut out: Vec<u16> = Vec::with_capacity(fmt.len().min(MAX_FORMAT_WIDTH));
    let mut last_ordinary: usize = 0;
    let mut last_index: Option<usize> = None;
    let mut i: usize = 0;

    while i < fmt.len() {
        let start = i;
        while let Some(&c) = fmt.get(i) {
            if c == u16::from(b'%') {
                break;
            }
            i += 1;
        }
        if i > start {
            let lit = fmt.get(start..i).unwrap_or(&[]);
            push_format_units(host, &mut out, lit)?;
        }
        if i >= fmt.len() {
            break;
        }
        // Consume '%'.
        i += 1;
        host.charge(1)?;
        if i >= fmt.len() {
            return refuse(Reason::Throws, "format trailing percent");
        }

        let arg_index = parse_format_arg_index(&fmt, &mut i)?;
        let mut flags = FmtFlags::default();
        while let Some(&c) = fmt.get(i) {
            if flags.parse_one(c)? {
                i += 1;
            } else {
                break;
            }
        }
        let width = parse_format_width(&fmt, &mut i)?;
        let precision = parse_format_precision(&fmt, &mut i)?;
        let Some(&conv) = fmt.get(i) else {
            return refuse(Reason::Throws, "format missing conversion");
        };
        i += 1;

        match conv {
            0x25 => {
                // '%%'
                if flags.any_except_left() {
                    return refuse(Reason::Throws, "illegal format flags");
                }
                if flags.left_justify && width.is_none() {
                    return refuse(Reason::Throws, "missing format width");
                }
                if precision.is_some() {
                    return refuse(Reason::Throws, "illegal format precision");
                }
                push_format_padded(
                    host,
                    &mut out,
                    &[u16::from(b'%')],
                    width,
                    flags.left_justify,
                )?;
            }
            0x6E => {
                // '%n' (System.lineSeparator() is always "\n" on Android)
                if flags.any() {
                    return refuse(Reason::Throws, "illegal format flags");
                }
                if width.is_some() {
                    return refuse(Reason::Throws, "illegal format width");
                }
                if precision.is_some() {
                    return refuse(Reason::Throws, "illegal format precision");
                }
                push_format_units(host, &mut out, &[u16::from(b'\n')])?;
            }
            0x73 | 0x53 => {
                // '%s' / '%S'
                let upper = conv == 0x53;
                if flags.any_general_illegal() {
                    return refuse(Reason::Throws, "format flags mismatch");
                }
                if flags.left_justify && width.is_none() {
                    return refuse(Reason::Throws, "missing format width");
                }
                let val = resolve_format_arg(
                    &varargs,
                    arg_index,
                    flags.previous,
                    &mut last_ordinary,
                    &mut last_index,
                )?;
                if flags.alternate {
                    return match &val {
                        EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque Formattable"),
                        EvalValue::Ref(id)
                            if matches!(
                                host.heap().get(*id),
                                Some(Obj::Scratch(_) | Obj::Recipe { .. } | Obj::Remote { .. })
                            ) =>
                        {
                            refuse(Reason::Unmodelled, "format Formattable")
                        }
                        _ => refuse(Reason::Throws, "format flags mismatch"),
                    };
                }
                if let EvalValue::Ref(id) = &val {
                    match host.heap().get(*id) {
                        Some(Obj::Scratch(_) | Obj::Recipe { .. } | Obj::Remote { .. }) => {
                            // `java.util.Formatter` checks `arg instanceof Formattable` even
                            // without `#` and invokes `formatTo` instead of `toString`.
                            return refuse(Reason::Unmodelled, "format Formattable");
                        }
                        Some(Obj::Builder { .. }) => {
                            push_format_builder(
                                host,
                                &mut out,
                                *id,
                                FmtBuilderSpec {
                                    width,
                                    precision,
                                    left_justify: flags.left_justify,
                                    upper,
                                    locale,
                                },
                            )?;
                            continue;
                        }
                        _ => {}
                    }
                }
                let raw = if val.is_null() {
                    utf16("null")
                } else {
                    host.charge(super::content_len(host.heap(), &val) as u64)?;
                    to_string(host, &val)?
                };
                let truncated = match precision {
                    Some(p) if p < raw.len() => raw.get(..p).unwrap_or(&[]),
                    _ => &raw,
                };
                if upper {
                    let up = uppercase_format_units(truncated, locale)?;
                    push_format_padded(host, &mut out, &up, width, flags.left_justify)?;
                } else {
                    push_format_padded(host, &mut out, truncated, width, flags.left_justify)?;
                }
            }
            0x62 | 0x42 => {
                // '%b' / '%B'
                let upper = conv == 0x42;
                if flags.alternate || flags.any_general_illegal() {
                    return refuse(Reason::Throws, "format flags mismatch");
                }
                if flags.left_justify && width.is_none() {
                    return refuse(Reason::Throws, "missing format width");
                }
                let val = resolve_format_arg(
                    &varargs,
                    arg_index,
                    flags.previous,
                    &mut last_ordinary,
                    &mut last_index,
                )?;
                let b = if val.is_null() {
                    false
                } else {
                    match val {
                        EvalValue::Opaque(_) => {
                            return refuse(Reason::Opaque, "opaque boolean format");
                        }
                        EvalValue::Ref(id) => match host.heap().get(id) {
                            Some(Obj::Boxed(BoxKind::Boolean, bits)) => *bits != 0,
                            Some(Obj::Remote { .. } | Obj::Recipe { .. }) => {
                                return refuse(Reason::Unmodelled, "format boolean");
                            }
                            _ => true,
                        },
                        _ => true,
                    }
                };
                let text = match (b, upper) {
                    (true, false) => "true",
                    (false, false) => "false",
                    (true, true) => "TRUE",
                    (false, true) => "FALSE",
                };
                let raw = utf16(text);
                let truncated = match precision {
                    Some(p) if p < raw.len() => raw.get(..p).unwrap_or(&[]),
                    _ => &raw,
                };
                push_format_padded(host, &mut out, truncated, width, flags.left_justify)?;
            }
            0x68 | 0x48 => {
                // '%h' / '%H'
                let upper = conv == 0x48;
                if flags.alternate || flags.any_general_illegal() {
                    return refuse(Reason::Throws, "format flags mismatch");
                }
                if flags.left_justify && width.is_none() {
                    return refuse(Reason::Throws, "missing format width");
                }
                let val = resolve_format_arg(
                    &varargs,
                    arg_index,
                    flags.previous,
                    &mut last_ordinary,
                    &mut last_index,
                )?;
                let text = if val.is_null() {
                    if upper {
                        "NULL".to_owned()
                    } else {
                        "null".to_owned()
                    }
                } else {
                    host.charge(super::content_len(host.heap(), &val) as u64)?;
                    let h = hash_code(host, &val)? as u32;
                    if upper {
                        format!("{h:X}")
                    } else {
                        format!("{h:x}")
                    }
                };
                let raw = utf16(&text);
                let truncated = match precision {
                    Some(p) if p < raw.len() => raw.get(..p).unwrap_or(&[]),
                    _ => &raw,
                };
                push_format_padded(host, &mut out, truncated, width, flags.left_justify)?;
            }
            0x63 | 0x43 => {
                // '%c' / '%C'
                let upper = conv == 0x43;
                if flags.alternate || flags.any_general_illegal() {
                    return refuse(Reason::Throws, "format flags mismatch");
                }
                if flags.left_justify && width.is_none() {
                    return refuse(Reason::Throws, "missing format width");
                }
                if precision.is_some() {
                    return refuse(Reason::Throws, "illegal format precision");
                }
                let val = resolve_format_arg(
                    &varargs,
                    arg_index,
                    flags.previous,
                    &mut last_ordinary,
                    &mut last_index,
                )?;
                if val.is_null() {
                    let s = if upper { "NULL" } else { "null" };
                    push_format_padded(host, &mut out, &utf16(s), width, flags.left_justify)?;
                } else {
                    let cp = match val {
                        EvalValue::Opaque(_) => {
                            return refuse(Reason::Opaque, "opaque char format");
                        }
                        EvalValue::Ref(id) => match host.heap().get(id) {
                            Some(Obj::Boxed(BoxKind::Char, bits)) => i32::from(*bits as u16),
                            Some(Obj::Boxed(BoxKind::Byte, bits)) => i32::from(*bits as i8),
                            Some(Obj::Boxed(BoxKind::Short, bits)) => i32::from(*bits as i16),
                            Some(Obj::Boxed(BoxKind::Int, bits)) => *bits as i32,
                            _ => return refuse(Reason::Throws, "format conversion mismatch"),
                        },
                        _ => return refuse(Reason::Throws, "format conversion mismatch"),
                    };
                    let Some(units) = code_point_units(cp) else {
                        return refuse(Reason::Throws, "illegal format code point");
                    };
                    if upper {
                        let up = uppercase_format_units(&units, locale)?;
                        push_format_padded(host, &mut out, &up, width, flags.left_justify)?;
                    } else {
                        push_format_padded(host, &mut out, &units, width, flags.left_justify)?;
                    }
                }
            }
            0x64 => {
                // '%d'
                if flags.group || flags.parentheses {
                    return refuse(Reason::Unmodelled, "format grouping or parentheses flag");
                }
                if flags.alternate {
                    return refuse(Reason::Throws, "format flags mismatch");
                }
                if precision.is_some() {
                    return refuse(Reason::Throws, "illegal format precision");
                }
                if flags.plus && flags.leading_space {
                    return refuse(Reason::Throws, "illegal format flags");
                }
                if flags.left_justify && flags.zero_pad {
                    return refuse(Reason::Throws, "illegal format flags");
                }
                if (flags.left_justify || flags.zero_pad) && width.is_none() {
                    return refuse(Reason::Throws, "missing format width");
                }
                let val = resolve_format_arg(
                    &varargs,
                    arg_index,
                    flags.previous,
                    &mut last_ordinary,
                    &mut last_index,
                )?;
                if val.is_null() {
                    push_format_padded(host, &mut out, &utf16("null"), width, flags.left_justify)?;
                } else {
                    let v = match val {
                        EvalValue::Opaque(_) => {
                            return refuse(Reason::Opaque, "opaque int format");
                        }
                        EvalValue::Ref(id) => match host.heap().get(id) {
                            Some(Obj::Boxed(BoxKind::Byte, bits)) => i64::from(*bits as i8),
                            Some(Obj::Boxed(BoxKind::Short, bits)) => i64::from(*bits as i16),
                            Some(Obj::Boxed(BoxKind::Int, bits)) => i64::from(*bits as i32),
                            Some(Obj::Boxed(BoxKind::Long, bits)) => *bits,
                            Some(Obj::Recipe { .. } | Obj::Remote { .. } | Obj::Scratch(_)) => {
                                return refuse(Reason::Unmodelled, "format BigInteger");
                            }
                            _ => return refuse(Reason::Throws, "format conversion mismatch"),
                        },
                        _ => return refuse(Reason::Throws, "format conversion mismatch"),
                    };
                    if !locale.ascii_digits {
                        return refuse(
                            Reason::Locale,
                            "format decimal requires explicit ASCII locale",
                        );
                    }
                    let prefix = if v < 0 {
                        "-"
                    } else if flags.plus {
                        "+"
                    } else if flags.leading_space {
                        " "
                    } else {
                        ""
                    };
                    let digits = v.unsigned_abs().to_string();
                    push_format_number(host, &mut out, prefix, &digits, width, flags)?;
                }
            }
            0x6F | 0x78 | 0x58 => {
                // '%o' / '%x' / '%X'
                if flags.group {
                    return refuse(Reason::Throws, "format flags mismatch");
                }
                if flags.parentheses {
                    return refuse(Reason::Unmodelled, "format parentheses flag");
                }
                if precision.is_some() {
                    return refuse(Reason::Throws, "illegal format precision");
                }
                if flags.plus && flags.leading_space {
                    return refuse(Reason::Throws, "illegal format flags");
                }
                if flags.left_justify && flags.zero_pad {
                    return refuse(Reason::Throws, "illegal format flags");
                }
                if (flags.left_justify || flags.zero_pad) && width.is_none() {
                    return refuse(Reason::Throws, "missing format width");
                }
                let val = resolve_format_arg(
                    &varargs,
                    arg_index,
                    flags.previous,
                    &mut last_ordinary,
                    &mut last_index,
                )?;
                if val.is_null() {
                    let s = if conv == 0x58 { "NULL" } else { "null" };
                    push_format_padded(host, &mut out, &utf16(s), width, flags.left_justify)?;
                } else {
                    let u = match val {
                        EvalValue::Opaque(_) => {
                            return refuse(Reason::Opaque, "opaque int format");
                        }
                        EvalValue::Ref(id) => match host.heap().get(id) {
                            Some(Obj::Boxed(BoxKind::Byte, bits)) => {
                                if flags.plus || flags.leading_space {
                                    return refuse(Reason::Throws, "format flags mismatch");
                                }
                                u64::from(*bits as u8)
                            }
                            Some(Obj::Boxed(BoxKind::Short, bits)) => {
                                if flags.plus || flags.leading_space {
                                    return refuse(Reason::Throws, "format flags mismatch");
                                }
                                u64::from(*bits as u16)
                            }
                            Some(Obj::Boxed(BoxKind::Int, bits)) => {
                                if flags.plus || flags.leading_space {
                                    return refuse(Reason::Throws, "format flags mismatch");
                                }
                                u64::from(*bits as u32)
                            }
                            Some(Obj::Boxed(BoxKind::Long, bits)) => {
                                if flags.plus || flags.leading_space {
                                    return refuse(Reason::Throws, "format flags mismatch");
                                }
                                *bits as u64
                            }
                            Some(Obj::Recipe { .. } | Obj::Remote { .. } | Obj::Scratch(_)) => {
                                return refuse(Reason::Unmodelled, "format BigInteger");
                            }
                            _ => return refuse(Reason::Throws, "format conversion mismatch"),
                        },
                        _ => return refuse(Reason::Throws, "format conversion mismatch"),
                    };
                    let (prefix, digits) = if conv == 0x6F {
                        (if flags.alternate { "0" } else { "" }, format!("{u:o}"))
                    } else if conv == 0x58 {
                        (if flags.alternate { "0X" } else { "" }, format!("{u:X}"))
                    } else {
                        (if flags.alternate { "0x" } else { "" }, format!("{u:x}"))
                    };
                    push_format_number(host, &mut out, prefix, &digits, width, flags)?;
                }
            }
            0x66 if host.is_sandbox() => {
                // '%f'
                if flags.group || flags.parentheses {
                    return refuse(Reason::Unmodelled, "format grouping or parentheses flag");
                }
                if (flags.plus && flags.leading_space) || (flags.left_justify && flags.zero_pad) {
                    return refuse(Reason::Throws, "illegal format flags");
                }
                if (flags.left_justify || flags.zero_pad) && width.is_none() {
                    return refuse(Reason::Throws, "missing format width");
                }
                let prec = precision.unwrap_or(6);
                if prec > MAX_FORMAT_WIDTH {
                    return refuse(Reason::Size, "format precision");
                }
                let val = resolve_format_arg(
                    &varargs,
                    arg_index,
                    flags.previous,
                    &mut last_ordinary,
                    &mut last_index,
                )?;
                let v = match &val {
                    v if v.is_null() => None,
                    EvalValue::Opaque(_) => {
                        return refuse(Reason::Opaque, "opaque float format");
                    }
                    EvalValue::Ref(id) => match host.heap().get(*id) {
                        Some(Obj::Boxed(BoxKind::Float, bits)) => {
                            Some(f64::from(f32::from_bits(*bits as u32)))
                        }
                        Some(Obj::Boxed(BoxKind::Double, bits)) => {
                            Some(f64::from_bits(*bits as u64))
                        }
                        Some(Obj::Recipe { .. } | Obj::Remote { .. } | Obj::Scratch(_)) => {
                            return refuse(Reason::Unmodelled, "format BigDecimal");
                        }
                        _ => return refuse(Reason::Throws, "format conversion mismatch"),
                    },
                    _ => return refuse(Reason::Throws, "format conversion mismatch"),
                };
                let sign = match v {
                    Some(v) if v.is_nan() => "",
                    Some(v) if v.is_sign_negative() => "-",
                    Some(_) if flags.plus => "+",
                    Some(_) if flags.leading_space => " ",
                    _ => "",
                };
                match v {
                    Some(v) if v.is_finite() => {
                        let Some(point) = locale.decimal else {
                            return refuse(Reason::Locale, "decimal separator of the locale");
                        };
                        let mut text = fixed_half_up(v.abs(), prec)
                            .ok_or(Refusal::new(Reason::Unmodelled, "format float digits"))?;
                        if prec == 0 && flags.alternate {
                            text.push('.');
                        }
                        let text = text.replace('.', point.encode_utf8(&mut [0; 4]));
                        push_format_number(host, &mut out, sign, &text, width, flags)?;
                    }
                    other => {
                        let text = match other {
                            None => "null".get(..precision.unwrap_or(4)).unwrap_or("null"),
                            Some(v) if v.is_nan() => "NaN",
                            Some(_) => "Infinity",
                        };
                        let units = utf16(&format!("{sign}{text}"));
                        push_format_padded(host, &mut out, &units, width, flags.left_justify)?;
                    }
                }
            }
            0x66 | 0x65 | 0x45 | 0x67 | 0x47 | 0x61 | 0x41 => {
                // Floating-point conversions: 'f', 'e', 'E', 'g', 'G', 'a', 'A'
                return refuse(Reason::Unmodelled, "format floating-point conversion");
            }
            0x74 | 0x54 => {
                // Date/time conversions: 't', 'T' (require a second suffix character)
                if i >= fmt.len() {
                    return refuse(Reason::Throws, "unknown format conversion");
                }
                return refuse(Reason::Unmodelled, "format date/time conversion");
            }
            _ => return refuse(Reason::Throws, "unknown format conversion"),
        }
    }

    new_string(host, out)
}

// StringBuilder and StringBuffer.

/// The receiver builder's contents, mutably.
fn builder<'h>(host: &'h mut dyn Host, args: &[EvalValue]) -> EvalResult<&'h mut Vec<u16>> {
    match arg(args, 0)? {
        EvalValue::Ref(id) => match host.heap_mut().get_mut(*id) {
            Some(Obj::Builder { text, .. }) => Ok(text),
            _ => refuse(Reason::Unmodelled, "not a builder"),
        },
        v if v.is_null() => refuse(Reason::Throws, "null builder"),
        EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque builder"),
        _ => refuse(Reason::Unmodelled, "not a builder"),
    }
}

/// The receiver builder's contents, read in place (never copied).
fn builder_ref<'h>(host: &'h dyn Host, args: &[EvalValue]) -> EvalResult<&'h [u16]> {
    match arg(args, 0)? {
        EvalValue::Ref(id) => match host.heap().get(*id) {
            Some(Obj::Builder { text, .. }) => Ok(text),
            _ => refuse(Reason::Unmodelled, "not a builder"),
        },
        v if v.is_null() => refuse(Reason::Throws, "null builder"),
        EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque builder"),
        _ => refuse(Reason::Unmodelled, "not a builder"),
    }
}

/// Charges the receiver builder's length, the work of a member that reads or moves all of
/// it (§3.3 charges a JDK call per element it reads); the length.
fn charge_text(host: &mut dyn Host, args: &[EvalValue]) -> EvalResult<usize> {
    let n = builder_ref(host, args)?.len();
    host.charge(n as u64)?;
    Ok(n)
}

/// Checks that the receiver builder may become `new_len` long (§3.3's bounds) and counts
/// its growth against the heap, before the change is made.
fn resize_to(host: &mut dyn Host, args: &[EvalValue], new_len: usize) -> EvalResult<()> {
    let old = builder_ref(host, args)?.len();
    check_len(host, new_len)?;
    if new_len > old {
        host.heap_mut().charge(new_len - old)?;
    }
    Ok(())
}

/// The receiver itself, the result of the members that return their builder.
fn this_builder(args: &[EvalValue]) -> R {
    Ok(Some(arg(args, 0)?.clone()))
}

/// The text `append` and `insert` add for argument `i` of a member with parameter
/// descriptor `p`.
fn appended(host: &mut dyn Host, p: &str, args: &[EvalValue], i: usize) -> EvalResult<Vec<u16>> {
    Ok(match p {
        "Ljava/lang/String;" | "Ljava/lang/StringBuffer;" | "Ljava/lang/CharSequence;" => {
            match char_seq(host, arg(args, i)?)? {
                Some(t) => t.to_vec(),
                None => utf16("null").to_vec(),
            }
        }
        "C" => vec![int(args, i)? as u16],
        "I" | "S" | "B" => int_to_string(i64::from(int(args, i)?), 10).to_vec(),
        "J" => long_to_string(long(args, i)?, 10).to_vec(),
        "Z" => utf16(if int(args, i)? != 0 { "true" } else { "false" }).to_vec(),
        "[C" => chars(host, args, i)?,
        "Ljava/lang/Object;" => {
            let v = arg(args, i)?.clone();
            to_string(host, &v)?.to_vec()
        }
        "F" if host.is_sandbox() => utf16(&decimal_text(true, i64::from(int(args, i)?))).to_vec(),
        "D" if host.is_sandbox() => utf16(&decimal_text(false, long(args, i)?)).to_vec(),
        "F" | "D" => return refuse(Reason::Platform, "floating-point to decimal"),
        _ => return refuse(Reason::Unmodelled, "append argument"),
    })
}

/// The `StringBuilder` and `StringBuffer` members whose home is Rust.
pub(crate) fn builder_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let (params, _) = m
        .signature()
        .ok_or(Refusal::new(Reason::Unmodelled, "descriptor"))?;
    match m.name {
        "<init>" => {
            let text = match m.descriptor {
                "()V" => Vec::new(),
                "(I)V" => {
                    size_arg(host, args, 1)?;
                    Vec::new()
                }
                "(Ljava/lang/String;)V" => string(host, args, 1)?.to_vec(),
                _ => char_seq_arg(host, args, 1)?.to_vec(),
            };
            check_len(host, text.len())?;
            let buffer = m.class == "Ljava/lang/StringBuffer;";
            construct(host, args, Obj::Builder { buffer, text })
        }
        // The members work on the builder in place: an `append` is amortised O(1) plus its
        // piece, and a member that reads or moves the whole text charges its length.
        "append" => {
            builder_ref(host, args)?;
            let piece: Vec<u16> = match params.as_slice() {
                ["[C", "I", "I"] => {
                    let c = chars(host, args, 1)?;
                    let (b, e) = range_of(int(args, 2)?, int(args, 3)?, c.len())?;
                    sub(&c, b, e)?.to_vec()
                }
                ["Ljava/lang/CharSequence;", "I", "I"] => {
                    let t = char_seq(host, arg(args, 1)?)?.unwrap_or_else(|| utf16("null"));
                    let (b, e) = begin_end(int(args, 2)?, int(args, 3)?, t.len())?;
                    sub(&t, b, e)?.to_vec()
                }
                [p] => appended(host, p, args, 1)?,
                _ => return refuse(Reason::Unmodelled, "append"),
            };
            let old = builder_ref(host, args)?.len();
            let new_len = old
                .checked_add(piece.len())
                .ok_or(Refusal::new(Reason::Size, "append"))?;
            resize_to(host, args, new_len)?;
            builder(host, args)?.extend_from_slice(&piece);
            this_builder(args)
        }
        "appendCodePoint" => {
            builder_ref(host, args)?;
            let units = super::strings::code_point_units(int(args, 1)?)
                .ok_or(Refusal::new(Reason::Throws, "invalid code point"))?;
            let old = builder_ref(host, args)?.len();
            resize_to(host, args, old + units.len())?;
            builder(host, args)?.extend(units);
            this_builder(args)
        }
        "insert" => {
            let len = builder_ref(host, args)?.len();
            let at = usize::try_from(int(args, 1)?)
                .ok()
                .filter(|&a| a <= len)
                .ok_or(Refusal::new(Reason::Throws, "insert offset"))?;
            let piece = match params.as_slice() {
                ["I", "[C", "I", "I"] => {
                    let c = chars(host, args, 2)?;
                    let (b, e) = range_of(int(args, 3)?, int(args, 4)?, c.len())?;
                    sub(&c, b, e)?.to_vec()
                }
                ["I", "Ljava/lang/CharSequence;", "I", "I"] => {
                    let t = char_seq(host, arg(args, 2)?)?.unwrap_or_else(|| utf16("null"));
                    let (b, e) = begin_end(int(args, 3)?, int(args, 4)?, t.len())?;
                    sub(&t, b, e)?.to_vec()
                }
                ["I", p] => appended(host, p, args, 2)?,
                _ => return refuse(Reason::Unmodelled, "insert"),
            };
            charge_text(host, args)?;
            let new_len = len
                .checked_add(piece.len())
                .ok_or(Refusal::new(Reason::Size, "insert"))?;
            resize_to(host, args, new_len)?;
            let text = builder(host, args)?;
            let at = at.min(text.len());
            text.splice(at..at, piece);
            this_builder(args)
        }
        "reverse" => {
            charge_text(host, args)?;
            let below = host.opts().min_sdk < crate::platform::REVERSE_SURROGATES_FROM;
            if below
                && builder_ref(host, args)?
                    .iter()
                    .any(|&c| (0xD800..=0xDFFF).contains(&c))
            {
                return refuse(Reason::Platform, "reverse with surrogates");
            }
            reverse(builder(host, args)?);
            this_builder(args)
        }
        "toString" => {
            let text: Rc<[u16]> = Rc::from(builder_ref(host, args)?);
            new_string(host, text)
        }
        "length" => ok_int(builder_ref(host, args)?.len() as i32),
        "isEmpty" => ok_bool(builder_ref(host, args)?.is_empty()),
        "charAt" => {
            let text = builder_ref(host, args)?;
            let i = int(args, 1)?;
            usize::try_from(i)
                .ok()
                .and_then(|i| text.get(i))
                .map_or_else(
                    || refuse(Reason::Throws, "charAt index"),
                    |&c| ok_int(i32::from(c)),
                )
        }
        "codePointAt" => {
            let text = builder_ref(host, args)?;
            let i = int(args, 1)?;
            match usize::try_from(i).ok().filter(|&i| i < text.len()) {
                Some(i) => ok_int(code_point_at(text, i)),
                None => refuse(Reason::Throws, "codePointAt index"),
            }
        }
        "indexOf" | "lastIndexOf" => {
            let len = charge_text(host, args)?;
            let t = string(host, args, 1)?;
            let last = m.name == "lastIndexOf";
            let from = if args.len() == 3 {
                int(args, 2)?
            } else if last {
                len as i32
            } else {
                0
            };
            let text = builder_ref(host, args)?;
            ok_int(if last {
                last_index_of(text, &t, from)
            } else {
                index_of(text, &t, from)
            })
        }
        "substring" | "subSequence" => {
            let len = builder_ref(host, args)?.len();
            let end = if args.len() == 3 {
                int(args, 2)?
            } else {
                len as i32
            };
            let (b, e) = begin_end(int(args, 1)?, end, len)?;
            let piece: Rc<[u16]> = Rc::from(sub(builder_ref(host, args)?, b, e)?);
            new_string(host, piece)
        }
        "delete" => {
            let len = charge_text(host, args)?;
            let start = int(args, 1)?;
            let end = int(args, 2)?.min(len as i32);
            let (b, e) = begin_end(start, end, len)?;
            builder(host, args)?.drain(b..e);
            this_builder(args)
        }
        "deleteCharAt" => {
            let len = charge_text(host, args)?;
            let i = usize::try_from(int(args, 1)?)
                .ok()
                .filter(|&i| i < len)
                .ok_or(Refusal::new(Reason::Throws, "deleteCharAt index"))?;
            builder(host, args)?.remove(i);
            this_builder(args)
        }
        "replace" => {
            let len = charge_text(host, args)?;
            let start = int(args, 1)?;
            let end = int(args, 2)?;
            let s = string(host, args, 3)?;
            if start < 0 || start as usize > len || start > end {
                return refuse(Reason::Throws, "replace range");
            }
            let (b, e) = (start as usize, (end as usize).min(len));
            resize_to(host, args, len - (e - b) + s.len())?;
            builder(host, args)?.splice(b..e, s.iter().copied());
            this_builder(args)
        }
        "setCharAt" => {
            let len = builder_ref(host, args)?.len();
            let i = usize::try_from(int(args, 1)?)
                .ok()
                .filter(|&i| i < len)
                .ok_or(Refusal::new(Reason::Throws, "setCharAt index"))?;
            let c = int(args, 2)? as u16;
            if let Some(slot) = builder(host, args)?.get_mut(i) {
                *slot = c;
            }
            Ok(None)
        }
        "setLength" => {
            let old = builder_ref(host, args)?.len();
            let n = size_arg(host, args, 1)?;
            resize_to(host, args, n)?;
            host.charge(n.saturating_sub(old) as u64)?;
            builder(host, args)?.resize(n, 0);
            Ok(None)
        }
        "ensureCapacity" => {
            builder_ref(host, args)?;
            let n = int(args, 1)?;
            if usize::try_from(n).is_ok_and(|n| n > super::MAX_SIZE_ARG) {
                return refuse(Reason::Size, "ensureCapacity");
            }
            Ok(None)
        }
        "trimToSize" => {
            builder_ref(host, args)?;
            Ok(None)
        }
        "compareTo" => {
            charge_text(host, args)?;
            let heap = host.heap();
            let other = match arg(args, 1)? {
                EvalValue::Ref(id) => match heap.get(*id) {
                    Some(Obj::Builder { text, .. }) => text,
                    _ => return refuse(Reason::Throws, "compareTo of another class"),
                },
                _ => return refuse(Reason::Throws, "compareTo null"),
            };
            ok_int(compare(builder_ref(host, args)?, other))
        }
        _ => refuse(Reason::Unmodelled, "builder member"),
    }
}

/// `AbstractStringBuilder.reverse()`: the code units reversed, each surrogate pair kept in
/// order (`reverseAllValidSurrogatePairs`).
pub(crate) fn reverse(text: &mut [u16]) {
    text.reverse();
    let mut i = 0;
    while i + 1 < text.len() {
        if text.get(i).copied().is_some_and(is_low) && text.get(i + 1).copied().is_some_and(is_high)
        {
            text.swap(i, i + 1);
            i += 2;
        } else {
            i += 1;
        }
    }
}

/// `CharSequence` members on a receiver whose class is not modelled refuse; this handles
/// `CharSequence.toString()` and friends after dispatch reached a modelled class.
#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn searches_follow_the_jdk() {
        let s = u("hello world");
        assert_eq!(index_of(&s, &u("o"), 0), 4);
        assert_eq!(index_of(&s, &u("o"), 5), 7);
        assert_eq!(index_of(&s, &u(""), 3), 3);
        assert_eq!(index_of(&s, &u(""), 99), 11);
        assert_eq!(index_of(&s, &u("x"), -5), -1);
        assert_eq!(last_index_of(&s, &u("o"), i32::MAX), 7);
        assert_eq!(last_index_of(&s, &u("o"), 6), 4);
        assert_eq!(last_index_of(&s, &u(""), 99), 11);
        assert_eq!(last_index_of(&s, &u("o"), -1), -1);
        assert_eq!(index_of_char(&s, i32::from(b'l'), -3), 2);
        assert_eq!(index_of_char(&s, -1, 0), -1);
        assert_eq!(last_index_of_char(&s, i32::from(b'l'), 100), 9);
        let smile = u("a\u{1F600}b");
        assert_eq!(index_of_char(&smile, 0x1F600, 0), 1);
        assert_eq!(last_index_of_char(&smile, 0x1F600, 9), 1);
        assert_eq!(index_of_char(&smile, 0x11_0000, 0), -1);
        assert_eq!(code_point_at(&smile, 1), 0x1F600);
        assert_eq!(code_point_before(&smile, 3), 0x1F600);
        assert_eq!(code_point_count(&smile, 0, 4), 3);
        assert_eq!(offset_by_code_points(&smile, 0, 2), Some(3));
        assert_eq!(offset_by_code_points(&smile, 4, -2), Some(1));
        assert_eq!(offset_by_code_points(&smile, 0, 5), None);
        assert_eq!(java_hash(&u("hello")), 99_162_322);
        assert_eq!(compare(&u("a"), &u("ab")), -1);
        assert_eq!(compare(&u("b"), &u("a")), 1);
        assert!(region_matches(&s, 6, &u("world"), 0, 5));
        assert!(!region_matches(&s, 7, &u("world"), 0, 5));
        assert!(region_matches(&s, 0, &u("x"), 0, -3));
    }

    #[test]
    fn replace_and_split_follow_the_jdk() {
        assert_eq!(
            replace_all_literal(&u("abc"), &u(""), &u("-"), 100),
            Some(u("-a-b-c-"))
        );
        assert_eq!(
            replace_all_literal(&u("aaa"), &u("aa"), &u("b"), 100),
            Some(u("ba"))
        );
        assert_eq!(
            replace_all_literal(&u("xaay"), &u("a"), &u(""), 100),
            Some(u("xy"))
        );
        // The bound applies before anything is built: exactly at it, and one past it.
        assert_eq!(
            replace_all_literal(&u("abc"), &u(""), &u("-"), 7),
            Some(u("-a-b-c-"))
        );
        assert_eq!(replace_all_literal(&u("abc"), &u(""), &u("-"), 6), None);
        assert_eq!(replace_all_literal(&u("aa"), &u("a"), &u("bbb"), 5), None);
        let huge = vec![u16::from(b'a'); 1 << 20];
        let repl = vec![u16::from(b'b'); 1 << 20];
        assert_eq!(
            replace_all_literal(&huge, &u("a"), &repl, 1 << 22),
            None,
            "2^40 units are refused without being built"
        );
        assert_eq!(replace_all_literal(&huge, &[], &repl, 1 << 22), None);
        let parts = |s: &str, c: char, limit: i32| -> Vec<String> {
            let units = u(s);
            split_on(&units, c as u16, limit)
                .into_iter()
                .map(|(b, e)| String::from_utf16(&units[b..e]).unwrap())
                .collect()
        };
        assert_eq!(parts("a,b,,c,,", ',', 0), ["a", "b", "", "c"]);
        assert_eq!(parts("a,b,,c,,", ',', -1), ["a", "b", "", "c", "", ""]);
        assert_eq!(parts("a,b,c", ',', 2), ["a", "b,c"]);
        assert_eq!(parts(",a", ',', 0), ["", "a"]);
        assert_eq!(parts(",,,", ',', 0), Vec::<String>::new());
        assert_eq!(parts("abc", ',', 0), ["abc"]);
        assert_eq!(parts("", ',', 0), [""]);
        assert_eq!(split_literal(&u(",")), Some(u16::from(b',')));
        assert_eq!(split_literal(&u("\\.")), Some(u16::from(b'.')));
        assert_eq!(split_literal(&u(".")), None);
        assert_eq!(split_literal(&u("\\d")), None);
        assert_eq!(split_literal(&u("ab")), None);
    }

    /// The quadratic searches the linear ones replace, as the reference.
    fn naive_index_of(s: &[u16], t: &[u16], from: i32) -> i32 {
        let from = from.max(0) as usize;
        if from >= s.len() {
            return if t.is_empty() { s.len() as i32 } else { -1 };
        }
        if t.is_empty() {
            return from as i32;
        }
        if t.len() > s.len() - from {
            return -1;
        }
        (from..=s.len() - t.len())
            .find(|&i| s.get(i..i + t.len()) == Some(t))
            .map_or(-1, |i| i as i32)
    }

    fn naive_last_index_of(s: &[u16], t: &[u16], from: i32) -> i32 {
        if t.len() > s.len() || from < 0 {
            return -1;
        }
        let from = (from as usize).min(s.len() - t.len());
        if t.is_empty() {
            return from as i32;
        }
        (0..=from)
            .rev()
            .find(|&i| s.get(i..i + t.len()) == Some(t))
            .map_or(-1, |i| i as i32)
    }

    #[test]
    fn linear_searches_agree_with_the_naive_ones() {
        // Small alphabets, so that partial matches and overlaps are frequent.
        let mut x: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = move |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        for _ in 0..20_000 {
            let s: Vec<u16> = (0..next(14)).map(|_| 0x61 + next(3) as u16).collect();
            let t: Vec<u16> = (0..next(5)).map(|_| 0x61 + next(3) as u16).collect();
            let from = next(18) as i32 - 3;
            assert_eq!(
                index_of(&s, &t, from),
                naive_index_of(&s, &t, from),
                "{s:?} {t:?} {from}"
            );
            assert_eq!(
                last_index_of(&s, &t, from),
                naive_last_index_of(&s, &t, from),
                "{s:?} {t:?} {from}"
            );
            if !t.is_empty() {
                // Non-overlapping, left to right: the naive replacement.
                let mut want = Vec::new();
                let mut i = 0;
                while i < s.len() {
                    if s[i..].starts_with(&t) {
                        want.push(0x5a);
                        i += t.len();
                    } else {
                        want.push(s[i]);
                        i += 1;
                    }
                }
                assert_eq!(replace_all_literal(&s, &t, &[0x5a], 1000), Some(want));
            }
        }
        // The worst case of a naive search is linear here.
        let n = 1 << 16;
        let mut s = vec![u16::from(b'a'); n];
        let mut t = vec![u16::from(b'a'); n / 2];
        t.push(u16::from(b'b'));
        assert_eq!(index_of(&s, &t, 0), -1);
        assert_eq!(last_index_of(&s, &t, i32::MAX), -1);
        s.push(u16::from(b'b'));
        assert_eq!(index_of(&s, &t, 0), (n / 2) as i32);
        assert_eq!(last_index_of(&s, &t, i32::MAX), (n / 2) as i32);
    }

    #[test]
    fn reverse_keeps_surrogate_pairs() {
        let mut t = u("ab\u{1F600}c");
        reverse(&mut t);
        assert_eq!(t, u("c\u{1F600}ba"));
        let mut lone = vec![0xD800, 0xD800, 0xDC00];
        reverse(&mut lone);
        assert_eq!(lone, [0xD800, 0xDC00, 0xD800]);
    }
}
