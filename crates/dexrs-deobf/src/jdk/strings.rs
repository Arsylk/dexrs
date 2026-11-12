//! `java.lang.String`, `StringBuilder` and `StringBuffer` over UTF-16 code units
//! (`docs/DEOBF.md` §3.2 "Strings and builders"; the plugin's `StringHandler` and
//! `StringBuilderHandler`), and the case conversions of §3.5.

use std::rc::Rc;

use super::{
    Host, JdkMember, arg, begin_end, char_seq, char_seq_arg, chars, check_len, int, long,
    new_array, new_string, ok_bool, ok_int, range_of, size_arg, string, to_string, utf16,
};
use crate::jdk::boxes::{int_to_string, long_to_string};
use crate::jdk::charset::{decode, encode};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{ArrData, CharsetKind, EvalValue, Obj};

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
fn compare(a: &[u16], b: &[u16]) -> i32 {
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

/// `toUpperCase` and `toLowerCase` under §3.5: without a locale only for ASCII strings with
/// no `I` or `i`; with a modelled constant locale for any ASCII string.
fn case_convert(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let s = this(host, args)?;
    let upper = m.name == "toUpperCase";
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
