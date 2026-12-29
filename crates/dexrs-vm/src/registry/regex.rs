//! `java.util.regex` and the regex members of `String`, on the engine in `regex_engine`.

use std::rc::Rc;

use super::builtins::make_native;
use super::regex_engine::{Captures, Regex, RegexError};
use super::support::{Handled, IAE, IOOBE, ISE, arg, int, ret_bool, ret_int, with};
use super::{ClassDef, NativeHandle};
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ArrData, EvalValue, ObjId};

type Units = Rc<[u16]>;

/// `java.util.regex.Pattern`.
#[derive(Clone, Debug)]
pub struct PatternObj {
    source: Units,
    flags: i32,
    re: Rc<Regex>,
}

native_object!(PatternObj, _s => "Ljava/util/regex/Pattern;",
    fn to_java_string(&self) -> Option<String> {
        String::from_utf16(&self.source).ok()
    }
);

/// `java.util.regex.Matcher`, or the `MatchResult` it gives.
#[derive(Clone, Debug)]
pub struct MatcherObj {
    pattern: EvalValue,
    re: Rc<Regex>,
    text: Units,
    region: (usize, usize),
    /// The last match, none before the first or after a failure.
    caps: Option<Captures>,
    /// Where the next `find()` starts.
    from: usize,
    /// What `appendReplacement` has copied.
    copied: usize,
}

native_object!(MatcherObj, _s => "Ljava/util/regex/Matcher;");

fn search(
    ev: &mut Evaluator<'_, '_>,
    re: &Regex,
    text: &[u16],
    region: (usize, usize),
    from: usize,
    mode: (bool, bool),
) -> EvalResult<Option<Captures>> {
    let mut steps = 0;
    let found = re.search(text, region, from, mode, &mut steps);
    ev.charge(1 + steps / 4)?;
    match found {
        Ok(caps) => Ok(caps),
        Err(RegexError::Budget) => refuse(Reason::Budget, "regular expression steps"),
        Err(RegexError::Unsupported) => refuse(Reason::Unmodelled, "regular expression input"),
    }
}

/// The start and end of group `g` of `caps`.
fn span(caps: &Captures, g: usize) -> Option<(usize, usize)> {
    Some((caps.get(2 * g).copied()??, caps.get(2 * g + 1).copied()??))
}

fn cut(text: &[u16], (a, b): (usize, usize)) -> &[u16] {
    text.get(a..b).unwrap_or(&[])
}

/// Where `find()` goes on after `caps`: behind an empty match by one character.
fn after(text: &[u16], caps: &Captures) -> usize {
    match span(caps, 0) {
        Some((a, b)) if a == b => {
            let pair = matches!(text.get(b), Some(0xd800..=0xdbff))
                && matches!(text.get(b + 1), Some(0xdc00..=0xdfff));
            b + 1 + usize::from(pair)
        }
        Some((_, b)) => b,
        None => 0,
    }
}

/// Every match in `text`, for the members that go through all of it.
fn all(ev: &mut Evaluator<'_, '_>, re: &Regex, text: &[u16]) -> EvalResult<Vec<Captures>> {
    let (mut out, mut from) = (Vec::new(), 0);
    while from <= text.len() {
        let Some(caps) = search(ev, re, text, (0, text.len()), from, (false, false))? else {
            break;
        };
        from = after(text, &caps);
        out.push(caps);
    }
    Ok(out)
}

/// Appends replacement `with` for the match `caps`: `$1`, `${name}` and `\` are special.
fn expand(
    ev: &mut Evaluator<'_, '_>,
    re: &Regex,
    text: &[u16],
    caps: &Captures,
    with: &[u16],
    out: &mut Vec<u16>,
) -> EvalResult<()> {
    let mut it = with.iter().copied().peekable();
    while let Some(c) = it.next() {
        match c {
            0x5c => match it.next() {
                Some(c) => out.push(c),
                None => return ev.throw_java(IAE, Some("character to be escaped is missing")),
            },
            0x24 => {
                let digit = |c: Option<&u16>| {
                    c.filter(|c| (0x30..0x3a).contains(*c))
                        .map(|c| usize::from(c - 0x30))
                };
                let group = if it.next_if_eq(&0x7b).is_some() {
                    let mut name = String::new();
                    while let Some(c) = it.next_if(|c| *c != 0x7d) {
                        name.push(char::from_u32(u32::from(c)).unwrap_or('\u{fffd}'));
                    }
                    it.next();
                    let Some(n) = re.names.iter().find(|n| n.0 == name) else {
                        let msg = format!("No group with name {{{name}}}");
                        return ev.throw_java(IAE, Some(&msg));
                    };
                    n.1
                } else {
                    let Some(mut g) = digit(it.peek()) else {
                        return ev.throw_java(IAE, Some("Illegal group reference"));
                    };
                    it.next();
                    if g > re.groups {
                        return ev.throw_java(IOOBE, Some(&format!("No group {g}")));
                    }
                    while let Some(d) = digit(it.peek()).filter(|d| g * 10 + d <= re.groups) {
                        g = g * 10 + d;
                        it.next();
                    }
                    g
                };
                if let Some(s) = span(caps, group) {
                    out.extend_from_slice(cut(text, s));
                }
            }
            c => out.push(c),
        }
    }
    Ok(())
}

/// `text` with the matches replaced, all or the first.
fn replace(
    ev: &mut Evaluator<'_, '_>,
    re: &Regex,
    text: &[u16],
    with: &[u16],
    first: bool,
) -> EvalResult<Vec<u16>> {
    let matches = if first {
        search(ev, re, text, (0, text.len()), 0, (false, false))?
            .into_iter()
            .collect()
    } else {
        all(ev, re, text)?
    };
    let (mut out, mut copied) = (Vec::new(), 0);
    for caps in &matches {
        let (a, b) = span(caps, 0).unwrap_or((copied, copied));
        out.extend_from_slice(cut(text, (copied, a)));
        expand(ev, re, text, caps, with, &mut out)?;
        copied = b;
        ev.charge(out.len() as u64 / 16)?;
        if out.len() > dexrs_plugin::limits::limits().collection_items {
            return refuse(Reason::Budget, "replacement length");
        }
    }
    out.extend_from_slice(cut(text, (copied, text.len())));
    Ok(out)
}

/// `Pattern.split(text, limit)`.
fn split(
    ev: &mut Evaluator<'_, '_>,
    re: &Regex,
    text: &[u16],
    limit: i32,
) -> EvalResult<EvalValue> {
    let mut parts: Vec<Vec<u16>> = Vec::new();
    let mut from = 0;
    for caps in all(ev, re, text)? {
        if limit > 0 && parts.len() + 1 >= limit as usize {
            break;
        }
        let (a, b) = span(&caps, 0).unwrap_or((0, 0));
        // An empty match at the start gives no empty first part.
        if from == 0 && a == 0 && b == 0 {
            continue;
        }
        parts.push(cut(text, (from, a)).to_vec());
        from = b;
    }
    if parts.is_empty() && from == 0 {
        parts.push(text.to_vec());
    } else {
        parts.push(cut(text, (from, text.len())).to_vec());
        while limit == 0 && parts.last().is_some_and(Vec::is_empty) {
            parts.pop();
        }
    }
    let parts = parts
        .into_iter()
        .map(|p| ev.new_units(p))
        .collect::<EvalResult<_>>()?;
    ev.heap.array("[Ljava/lang/String;", ArrData::L(parts))
}

/// `Pattern.quote`.
fn quote(text: &[u16]) -> Vec<u16> {
    let text = String::from_utf16_lossy(text).replace("\\E", "\\E\\\\E\\Q");
    format!("\\Q{text}\\E").encode_utf16().collect()
}

/// The regex members of `String`: `None` for a pattern the engine leaves to the JVM helper.
pub(crate) fn string_member(
    ev: &mut Evaluator<'_, '_>,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Option<Handled> {
    if !matches!(
        (name, desc),
        ("matches", "(Ljava/lang/String;)Z")
            | (
                "replaceAll" | "replaceFirst",
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"
            )
            | (
                "split",
                "(Ljava/lang/String;)[Ljava/lang/String;"
                    | "(Ljava/lang/String;I)[Ljava/lang/String;"
            )
    ) {
        return None;
    }
    let text = ev.heap.str_of(args.first()?).ok()??;
    let pattern = ev.heap.str_of(args.get(1)?).ok()??;
    let re = Regex::new(&pattern, 0).ok()?;
    let out = (|| {
        ev.charge(1 + (text.len() + pattern.len()) as u64)?;
        match name {
            "matches" => {
                let whole = search(ev, &re, &text, (0, text.len()), 0, (true, true))?;
                ret_bool(whole.is_some())
            }
            "split" => {
                let limit = if args.len() > 2 { int(args, 2)? } else { 0 };
                split(ev, &re, &text, limit).map(Some)
            }
            _ => {
                let with = ev.units_of(&arg(args, 2))?;
                let out = replace(ev, &re, &text, &with, name == "replaceFirst")?;
                ev.new_units(out).map(Some)
            }
        }
    })();
    match out {
        Err(r) if r.reason == Reason::Unmodelled => None,
        out => Some(out),
    }
}

fn new_pattern(
    ev: &mut Evaluator<'_, '_>,
    desc: &str,
    args: &[EvalValue],
    source: &EvalValue,
    flags: i32,
) -> Handled {
    let source = ev.units_of(source)?;
    ev.charge(1 + source.len() as u64)?;
    match Regex::new(&source, flags) {
        Ok(re) => ev
            .alloc_native(make_native(PatternObj {
                source,
                flags,
                re: Rc::new(re),
            }))
            .map(Some),
        Err(RegexError::Unsupported) if ev.has_sandbox_session() => {
            ev.session_member("Ljava/util/regex/Pattern;", "compile", desc, args)
        }
        Err(_) => refuse(Reason::Unmodelled, "regular expression"),
    }
}

fn pattern_call(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let p = with::<PatternObj, _>(h, |p| p.clone())?;
    match name {
        "matcher" => {
            let input = arg(args, 1);
            ev.object_id(&input)?;
            let text: Units = ev.display(&input)?.into();
            ev.alloc_native(make_native(MatcherObj {
                pattern: EvalValue::Ref(id),
                re: p.re,
                region: (0, text.len()),
                text,
                caps: None,
                from: 0,
                copied: 0,
            }))
            .map(Some)
        }
        "split" => {
            let input = arg(args, 1);
            ev.object_id(&input)?;
            let text = ev.display(&input)?;
            let limit = if args.len() > 2 { int(args, 2)? } else { 0 };
            split(ev, &p.re, &text, limit).map(Some)
        }
        "flags" => ret_int(p.flags),
        _ => ev.new_units(p.source.to_vec()).map(Some),
    }
}

class! {
    PATTERN = "Ljava/util/regex/Pattern;" extends "Ljava/lang/Object;" implements ["Ljava/io/Serializable;"];
    static "compile" "(Ljava/lang/String;)Ljava/util/regex/Pattern;" => |ev, _, _, desc, args| {
        new_pattern(ev, desc, args, &arg(args, 0), 0)
    };
    static "compile" "(Ljava/lang/String;I)Ljava/util/regex/Pattern;" => |ev, _, _, desc, args| {
        new_pattern(ev, desc, args, &arg(args, 0), int(args, 1)?)
    };
    static "matches" "(Ljava/lang/String;Ljava/lang/CharSequence;)Z" => |ev, _, _, desc, args| {
        let source = ev.units_of(&arg(args, 0))?;
        ev.charge(1 + source.len() as u64)?;
        let re = match Regex::new(&source, 0) {
            Ok(re) => re,
            Err(RegexError::Unsupported) if ev.has_sandbox_session() => {
                return ev.session_member("Ljava/util/regex/Pattern;", "matches", desc, args);
            }
            Err(_) => return refuse(Reason::Unmodelled, "regular expression"),
        };
        let input = arg(args, 1);
        ev.object_id(&input)?;
        let text = ev.display(&input)?;
        ret_bool(search(ev, &re, &text, (0, text.len()), 0, (true, true))?.is_some())
    };
    static "quote" "(Ljava/lang/String;)Ljava/lang/String;" => |ev, _, _, _, args| {
        let text = ev.units_of(&arg(args, 0))?;
        ev.new_units(quote(&text)).map(Some)
    };
    fn "matcher" "(Ljava/lang/CharSequence;)Ljava/util/regex/Matcher;" => pattern_call;
    fn "split" "(Ljava/lang/CharSequence;)[Ljava/lang/String;" => pattern_call;
    fn "split" "(Ljava/lang/CharSequence;I)[Ljava/lang/String;" => pattern_call;
    fn "pattern" | "toString" "()Ljava/lang/String;" => pattern_call;
    fn "flags" "()I" => pattern_call;
}

/// The group a `group`, `start` or `end` member names.
fn group_arg(
    ev: &mut Evaluator<'_, '_>,
    re: &Regex,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<usize> {
    if desc.starts_with("()") {
        return Ok(0);
    }
    if desc.starts_with("(I)") {
        let g = int(args, 1)?;
        return match usize::try_from(g) {
            Ok(g) if g <= re.groups => Ok(g),
            _ => ev.throw_java(IOOBE, Some(&format!("No group {g}"))),
        };
    }
    let name = String::from_utf16_lossy(&ev.units_of(&arg(args, 1))?);
    match re.names.iter().find(|n| n.0 == name) {
        Some(n) => Ok(n.1),
        None => ev.throw_java(IAE, Some(&format!("No group with name <{name}>"))),
    }
}

fn matcher_call(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let mut m = with::<MatcherObj, _>(h, |m| m.clone())?;
    let this = || Ok(Some(EvalValue::Ref(id)));
    match name {
        "matches" | "lookingAt" | "find" => {
            let mode = (name != "find", name == "matches");
            if desc == "(I)Z" {
                let at = int(args, 1)?;
                m.region = (0, m.text.len());
                m.copied = 0;
                m.from = match usize::try_from(at) {
                    Ok(at) if at <= m.text.len() => at,
                    _ => return ev.throw_java(IOOBE, Some("Illegal start index")),
                };
            }
            let from = if mode.0 {
                m.region.0
            } else {
                m.from.max(m.region.0)
            };
            m.caps = if from > m.region.1 {
                None
            } else {
                search(ev, &m.re, &m.text, m.region, from, mode)?
            };
            m.from = m
                .caps
                .as_ref()
                .map_or(m.region.1 + 1, |c| after(&m.text, c));
            let found = m.caps.is_some();
            with::<MatcherObj, _>(h, |s| *s = m)?;
            ret_bool(found)
        }
        "group" | "start" | "end" => {
            let Some(caps) = m.caps.clone() else {
                let msg = if name == "group" {
                    "No match found"
                } else {
                    "No match available"
                };
                return ev.throw_java(ISE, Some(msg));
            };
            let g = group_arg(ev, &m.re, desc, args)?;
            match (name, span(&caps, g)) {
                ("group", Some(s)) => ev.new_units(cut(&m.text, s).to_vec()).map(Some),
                ("group", None) => Ok(Some(EvalValue::Null)),
                ("start", s) => ret_int(s.map_or(-1, |s| s.0 as i32)),
                (_, s) => ret_int(s.map_or(-1, |s| s.1 as i32)),
            }
        }
        "groupCount" => ret_int(m.re.groups as i32),
        "pattern" => Ok(Some(m.pattern)),
        "toMatchResult" => ev.alloc_native(make_native(m)).map(Some),
        "reset" | "region" => {
            if desc.starts_with("(Ljava/lang/CharSequence;)") {
                let input = arg(args, 1);
                ev.object_id(&input)?;
                m.text = ev.display(&input)?.into();
            }
            m.region = (0, m.text.len());
            if name == "region" {
                let (a, b) = (int(args, 1)?, int(args, 2)?);
                match (usize::try_from(a), usize::try_from(b)) {
                    (Ok(a), Ok(b)) if a <= b && b <= m.text.len() => m.region = (a, b),
                    _ => return ev.throw_java(IOOBE, Some("start")),
                }
            }
            (m.caps, m.from, m.copied) = (None, m.region.0, 0);
            with::<MatcherObj, _>(h, |s| *s = m)?;
            this()
        }
        "replaceAll" | "replaceFirst" => {
            let with_text = ev.units_of(&arg(args, 1))?;
            let out = replace(ev, &m.re, &m.text, &with_text, name == "replaceFirst")?;
            (m.caps, m.from, m.copied, m.region) = (None, 0, 0, (0, m.text.len()));
            with::<MatcherObj, _>(h, |s| *s = m)?;
            ev.new_units(out).map(Some)
        }
        // `appendReplacement`, `appendTail`
        _ => {
            let sink = arg(args, 1);
            ev.object_id(&sink)?;
            let mut out = Vec::new();
            if name == "appendReplacement" {
                let Some(caps) = m.caps.clone() else {
                    return ev.throw_java(ISE, Some("No match available"));
                };
                let with_text = ev.units_of(&arg(args, 2))?;
                let (a, b) = span(&caps, 0).unwrap_or((m.copied, m.copied));
                out.extend_from_slice(cut(&m.text, (m.copied, a)));
                expand(ev, &m.re, &m.text, &caps, &with_text, &mut out)?;
                with::<MatcherObj, _>(h, |s| s.copied = b)?;
            } else {
                out.extend_from_slice(cut(&m.text, (m.copied, m.text.len())));
            }
            let class = if desc.starts_with("(Ljava/lang/StringBuffer;") {
                "StringBuffer"
            } else {
                "StringBuilder"
            };
            let text = ev.new_units(out)?;
            let append = format!("(Ljava/lang/String;)Ljava/lang/{class};");
            ev.java_call(&sink, "append", &append, &[text])?;
            if name == "appendReplacement" {
                this()
            } else {
                Ok(Some(sink))
            }
        }
    }
}

class! {
    MATCHER = "Ljava/util/regex/Matcher;" extends "Ljava/lang/Object;" implements ["Ljava/util/regex/MatchResult;"];
    static "quoteReplacement" "(Ljava/lang/String;)Ljava/lang/String;" => |ev, _, _, _, args| {
        let text = ev.units_of(&arg(args, 0))?;
        let mut out = Vec::with_capacity(text.len());
        for &c in text.iter() {
            if matches!(c, 0x5c | 0x24) {
                out.push(0x5c);
            }
            out.push(c);
        }
        ev.new_units(out).map(Some)
    };
    fn "matches" | "lookingAt" | "find" "()Z" => matcher_call;
    fn "find" "(I)Z" => matcher_call;
    fn "group" "()Ljava/lang/String;" => matcher_call;
    fn "group" "(I)Ljava/lang/String;" => matcher_call;
    fn "group" "(Ljava/lang/String;)Ljava/lang/String;" => matcher_call;
    fn "start" | "end" | "groupCount" "()I" => matcher_call;
    fn "start" | "end" "(I)I" => matcher_call;
    fn "start" | "end" "(Ljava/lang/String;)I" => matcher_call;
    fn "pattern" "()Ljava/util/regex/Pattern;" => matcher_call;
    fn "toMatchResult" "()Ljava/util/regex/MatchResult;" => matcher_call;
    fn "reset" "()Ljava/util/regex/Matcher;" => matcher_call;
    fn "reset" "(Ljava/lang/CharSequence;)Ljava/util/regex/Matcher;" => matcher_call;
    fn "region" "(II)Ljava/util/regex/Matcher;" => matcher_call;
    fn "replaceAll" | "replaceFirst" "(Ljava/lang/String;)Ljava/lang/String;" => matcher_call;
    fn "appendReplacement" "(Ljava/lang/StringBuffer;Ljava/lang/String;)Ljava/util/regex/Matcher;" => matcher_call;
    fn "appendReplacement" "(Ljava/lang/StringBuilder;Ljava/lang/String;)Ljava/util/regex/Matcher;" => matcher_call;
    fn "appendTail" "(Ljava/lang/StringBuffer;)Ljava/lang/StringBuffer;" => matcher_call;
    fn "appendTail" "(Ljava/lang/StringBuilder;)Ljava/lang/StringBuilder;" => matcher_call;
}

pub static ALL_CLASSES: &[&ClassDef] = &[&PATTERN, &MATCHER];
