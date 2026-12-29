//! Unit tests of the JDK rows (one or more per `docs/DEOBF.md` §3.2 entry), the table's
//! integrity, the bounds of §3.3 and the platform rules of §3.5 and §3.6.

use std::collections::BTreeSet;

use dexrs_plugin::{WireArray, WireValue};

use super::testhost::TestHost;
use super::{CITATIONS, CLASSES, Home, MEMBERS, lookup_dispatched};
use crate::refusal::Reason;
use crate::value::{BoxKind, EvalValue, box_value};

const S: &str = "Ljava/lang/String;";
const SB: &str = "Ljava/lang/StringBuilder;";

fn ws(s: &str) -> WireValue {
    WireValue::string(s)
}

fn bytes(v: &[u8]) -> WireValue {
    WireValue::Array(WireArray::Byte(v.iter().map(|&b| b as i8).collect()))
}

fn i(v: i32) -> EvalValue {
    EvalValue::I32(v)
}

fn l(v: i64) -> EvalValue {
    EvalValue::I64(v)
}

/// `ok(..)` with the arguments evaluated before the host is borrowed.
macro_rules! ok {
    ($h:ident, $c:expr, $n:expr, $d:expr, [$($a:expr),* $(,)?]) => {{
        let args: Vec<EvalValue> = vec![$($a),*];
        ok(&mut $h, $c, $n, $d, &args)
    }};
}

/// `why(..)` with the arguments evaluated before the host is borrowed.
macro_rules! why {
    ($h:ident, $c:expr, $n:expr, $d:expr, [$($a:expr),* $(,)?]) => {{
        let args: Vec<EvalValue> = vec![$($a),*];
        why(&mut $h, $c, $n, $d, &args)
    }};
}

/// Calls a row and returns its result in the value form, panicking on a refusal.
fn ok(
    h: &mut TestHost,
    class: &str,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Option<WireValue> {
    h.eval(class, name, desc, args)
        .unwrap_or_else(|e| panic!("{class}.{name}{desc} refused: {e}"))
}

/// The reason a row refuses with.
fn why(h: &mut TestHost, class: &str, name: &str, desc: &str, args: &[EvalValue]) -> Reason {
    match h.call(class, name, desc, args) {
        Ok(v) => panic!("{class}.{name}{desc} folded to {v:?}"),
        Err(e) => e.reason,
    }
}

/// A new builder holding `text`.
fn builder(h: &mut TestHost, text: &str) -> EvalValue {
    let id = h
        .heap
        .alloc(crate::value::Obj::Uninit(std::rc::Rc::from(SB)))
        .unwrap();
    let b = EvalValue::Ref(id);
    let s = h.s(text);
    h.call(SB, "<init>", "(Ljava/lang/String;)V", &[b.clone(), s])
        .unwrap();
    b
}

#[test]
fn the_table_is_well_formed() {
    let mut keys = BTreeSet::new();
    let cites: BTreeSet<&str> = CITATIONS.iter().map(|c| c.key).collect();
    assert_eq!(cites.len(), CITATIONS.len(), "citation keys are unique");
    let mut used = BTreeSet::new();
    for m in MEMBERS {
        assert!(
            keys.insert((m.class, m.name, m.descriptor)),
            "duplicate row {m:?}"
        );
        assert!(cites.contains(m.cite), "row {m:?} cites an unknown key");
        used.insert(m.cite);
        assert_eq!(m.home == Home::Rust, m.imp.is_some(), "{m:?}");
        assert!(m.api >= 1, "{m:?} has no API level");
        assert!(
            dexrs_plugin::is_type_descriptor(m.class, true) || m.class.starts_with('L'),
            "{m:?}"
        );
        if !m.is_field() {
            assert!(m.signature().is_some(), "bad descriptor {m:?}");
        }
        assert!(
            super::class_api(m.class).is_some(),
            "class of {m:?} is not in CLASSES"
        );
    }
    for c in CITATIONS {
        assert!(used.contains(c.key), "citation {} is never used", c.key);
        assert!(!c.sources.is_empty(), "citation {} cites nothing", c.key);
    }
    // The fixtures run at min-sdk 21: every Rust group they need is confirmed by then.
    for key in [
        "string",
        "builder",
        "box",
        "character",
        "math",
        "arrays",
        "random",
        "charset",
        "objects",
        "base64-android",
    ] {
        let c = super::citation(key).unwrap();
        assert!(
            c.confirmed_from <= 21,
            "{key} confirmed only from {}",
            c.confirmed_from
        );
    }
    assert!(MEMBERS.len() > 700, "{}", MEMBERS.len());
    assert!(CLASSES.len() > 40);
}

/// The rows' API levels against `api-versions.xml` of the API 37 platform, when present:
/// a member listed there has its `since`; one inherited from an unlisted class has its
/// class's.
#[test]
fn api_levels_match_the_sdk() {
    let path =
        std::path::Path::new("/opt/android-sdk/platforms/android-37.0/data/api-versions.xml");
    let Ok(text) = std::fs::read_to_string(path) else {
        #[allow(clippy::print_stderr, reason = "a skipped test says why")]
        {
            eprintln!("api_levels_match_the_sdk: skipped, no {}", path.display());
        }
        return;
    };
    // A minimal reader of the file's <class> and <method>/<field> elements.
    let mut classes: std::collections::HashMap<
        String,
        (u16, std::collections::HashMap<String, u16>),
    > = std::collections::HashMap::new();
    let mut current: Option<String> = None;
    let attr = |line: &str, key: &str| -> Option<String> {
        let at = line.find(&format!(" {key}=\""))? + key.len() + 3;
        let rest = &line[at..];
        Some(rest[..rest.find('"')?].to_owned())
    };
    let level = |s: Option<String>, d: u16| -> u16 {
        s.and_then(|v| v.split('.').next().and_then(|x| x.parse().ok()))
            .unwrap_or(d)
    };
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("<class ") {
            let name = attr(t, "name").unwrap();
            let since = level(attr(t, "since"), 1);
            classes.insert(name.clone(), (since, std::collections::HashMap::new()));
            current = Some(name);
        } else if t.starts_with("<method ") || t.starts_with("<field ") {
            if let Some(c) = &current {
                let name = attr(t, "name").unwrap();
                let entry = classes.get_mut(c).unwrap();
                let since = level(attr(t, "since"), entry.0);
                entry.1.insert(name, since);
            }
        }
    }
    let mut checked = 0;
    for m in MEMBERS {
        let key = m.class.trim_start_matches('L').trim_end_matches(';');
        let Some((since, members)) = classes.get(key) else {
            continue;
        };
        let name = if m.is_field() {
            m.name.to_owned()
        } else {
            format!("{}{}", m.name, m.descriptor)
        };
        if let Some(&s) = members.get(&name) {
            assert_eq!(m.api, s, "{m:?}");
            checked += 1;
        } else {
            assert!(m.api >= *since, "{m:?} before its class ({since})");
        }
    }
    assert!(checked > 400, "{checked}");
}

#[test]
fn string_members_follow_the_jdk() {
    let mut h = TestHost::new();
    let s = h.s("hello world");
    assert_eq!(
        ok!(h, S, "length", "()I", [s.clone()]),
        Some(WireValue::Int(11))
    );
    assert_eq!(
        ok!(h, S, "charAt", "(I)C", [s.clone(), i(4)]),
        Some(WireValue::Char(u16::from(b'o')))
    );
    assert_eq!(
        why!(h, S, "charAt", "(I)C", [s.clone(), i(11)]),
        Reason::Throws
    );
    assert_eq!(
        ok!(
            h,
            S,
            "substring",
            "(II)Ljava/lang/String;",
            [s.clone(), i(6), i(11)]
        ),
        Some(ws("world"))
    );
    assert_eq!(
        why!(
            h,
            S,
            "substring",
            "(II)Ljava/lang/String;",
            [s.clone(), i(6), i(12)]
        ),
        Reason::Throws
    );
    assert_eq!(
        ok!(
            h,
            S,
            "indexOf",
            "(Ljava/lang/String;I)I",
            [s.clone(), h_s(&mut h, "o"), i(5)]
        ),
        Some(WireValue::Int(7))
    );
    assert_eq!(
        ok!(h, S, "lastIndexOf", "(I)I", [s.clone(), i(i32::from(b'o'))]),
        Some(WireValue::Int(7))
    );
    assert_eq!(
        ok!(h, S, "hashCode", "()I", [s.clone()]),
        Some(WireValue::Int("hello world".chars().fold(0i32, |a, c| {
            a.wrapping_mul(31).wrapping_add(c as i32)
        })))
    );
    let other = h.s("hello world");
    assert_eq!(
        ok!(
            h,
            S,
            "equals",
            "(Ljava/lang/Object;)Z",
            [s.clone(), other.clone()]
        ),
        Some(WireValue::Boolean(true))
    );
    assert_eq!(
        ok!(
            h,
            S,
            "compareTo",
            "(Ljava/lang/String;)I",
            [s.clone(), h_s(&mut h, "hello")]
        ),
        Some(WireValue::Int(6))
    );
    assert_eq!(
        ok!(
            h,
            S,
            "concat",
            "(Ljava/lang/String;)Ljava/lang/String;",
            [s.clone(), h_s(&mut h, "!")]
        ),
        Some(ws("hello world!"))
    );
    assert_eq!(
        ok!(
            h,
            S,
            "replace",
            "(CC)Ljava/lang/String;",
            [s.clone(), i(i32::from(b'o')), i(i32::from(b'0'))]
        ),
        Some(ws("hell0 w0rld"))
    );
    let r = ok!(
        h,
        S,
        "replace",
        "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Ljava/lang/String;",
        [s.clone(), h_s(&mut h, "l"), h_s(&mut h, "L")]
    );
    assert_eq!(r, Some(ws("heLLo worLd")));
    assert_eq!(
        ok!(
            h,
            S,
            "trim",
            "()Ljava/lang/String;",
            [h_s(&mut h, " \t x \n")]
        ),
        Some(ws("x"))
    );
    assert_eq!(
        ok!(
            h,
            S,
            "startsWith",
            "(Ljava/lang/String;I)Z",
            [s.clone(), h_s(&mut h, "world"), i(6)]
        ),
        Some(WireValue::Boolean(true))
    );
    assert_eq!(
        ok!(
            h,
            S,
            "startsWith",
            "(Ljava/lang/String;I)Z",
            [s.clone(), h_s(&mut h, "h"), i(-1)]
        ),
        Some(WireValue::Boolean(false))
    );
    assert_eq!(
        ok!(
            h,
            S,
            "contains",
            "(Ljava/lang/CharSequence;)Z",
            [s.clone(), h_s(&mut h, "o w")]
        ),
        Some(WireValue::Boolean(true))
    );
    assert_eq!(
        ok!(h, S, "toCharArray", "()[C", [h_s(&mut h, "ab")]),
        Some(WireValue::Array(WireArray::Char(vec![97, 98])))
    );
    assert_eq!(
        ok!(h, S, "valueOf", "(Z)Ljava/lang/String;", [i(1)]),
        Some(ws("true"))
    );
    assert_eq!(
        ok!(h, S, "valueOf", "(J)Ljava/lang/String;", [l(-42)]),
        Some(ws("-42"))
    );
    assert_eq!(
        ok!(
            h,
            S,
            "valueOf",
            "(Ljava/lang/Object;)Ljava/lang/String;",
            [EvalValue::Null]
        ),
        Some(ws("null"))
    );
    let boxed = h.v(&box_value(BoxKind::Char, 0x61));
    assert_eq!(
        ok!(
            h,
            S,
            "valueOf",
            "(Ljava/lang/Object;)Ljava/lang/String;",
            [boxed]
        ),
        Some(ws("a"))
    );
    let dbl = h.v(&box_value(BoxKind::Double, 1.5f64.to_bits() as i64));
    assert_eq!(
        why!(
            h,
            S,
            "valueOf",
            "(Ljava/lang/Object;)Ljava/lang/String;",
            [dbl]
        ),
        Reason::Platform
    );
    assert_eq!(
        why!(h, S, "valueOf", "(F)Ljava/lang/String;", [i(0)]),
        Reason::Unmodelled
    );
    assert_eq!(
        ok!(
            h,
            S,
            "regionMatches",
            "(ZILjava/lang/String;II)Z",
            [s.clone(), i(0), i(6), h_s(&mut h, "xworld"), i(1), i(5)]
        ),
        Some(WireValue::Boolean(true))
    );
    assert_eq!(
        why!(
            h,
            S,
            "regionMatches",
            "(ZILjava/lang/String;II)Z",
            [s.clone(), i(1), i(6), h_s(&mut h, "x"), i(0), i(1)]
        ),
        Reason::HelperAbsent
    );
    assert_eq!(
        why!(
            h,
            S,
            "matches",
            "(Ljava/lang/String;)Z",
            [s.clone(), h_s(&mut h, "h.*")]
        ),
        Reason::HelperAbsent
    );
    assert_eq!(
        why!(h, S, "chars", "()Ljava/util/stream/IntStream;", [s]),
        Reason::Unmodelled
    );
    let arr = WireValue::Array(WireArray::Ref {
        ty: "[Ljava/lang/CharSequence;".into(),
        items: vec![
            ws("a"),
            WireValue::Null("Ljava/lang/CharSequence;".into()),
            ws("c"),
        ],
    });
    let arr = h.v(&arr);
    assert_eq!(
        ok!(
            h,
            S,
            "join",
            "(Ljava/lang/CharSequence;[Ljava/lang/CharSequence;)Ljava/lang/String;",
            [h_s(&mut h, "-"), arr]
        ),
        Some(ws("a-null-c"))
    );
    assert_eq!(
        ok!(
            h,
            S,
            "repeat",
            "(I)Ljava/lang/String;",
            [h_s(&mut h, "ab"), i(3)]
        ),
        Some(ws("ababab"))
    );
    assert_eq!(
        why!(
            h,
            S,
            "repeat",
            "(I)Ljava/lang/String;",
            [h_s(&mut h, "ab"), i(-1)]
        ),
        Reason::Throws
    );
}

/// A string value (a helper for argument lists that also borrow the host).
fn h_s(h: &mut TestHost, s: &str) -> EvalValue {
    h.s(s)
}

#[test]
fn string_constructors_and_charsets_fold_only_well_formed_input() {
    let mut h = TestHost::new();
    let new = |h: &mut TestHost| {
        EvalValue::Ref(
            h.heap
                .alloc(crate::value::Obj::Uninit(std::rc::Rc::from(S)))
                .unwrap(),
        )
    };
    let utf8 = h.v(&bytes("h\u{e9}".as_bytes()));
    let s = new(&mut h);
    h.call(S, "<init>", "([B)V", &[s.clone(), utf8.clone()])
        .unwrap();
    assert_eq!(h.text(&s), "h\u{e9}");
    let name = h.s("iso-8859-1");
    let s2 = new(&mut h);
    h.call(
        S,
        "<init>",
        "([BLjava/lang/String;)V",
        &[s2.clone(), utf8, name],
    )
    .unwrap();
    assert_eq!(h.text(&s2), "h\u{c3}\u{a9}");
    let bad = h.v(&bytes(&[0xC3]));
    let s3 = new(&mut h);
    assert_eq!(
        h.call(S, "<init>", "([B)V", &[s3, bad]).unwrap_err().reason,
        Reason::Unmodelled
    );
    let chars = h.v(&WireValue::Array(WireArray::Char(vec![104, 105, 106])));
    let s4 = new(&mut h);
    h.call(
        S,
        "<init>",
        "([CII)V",
        &[s4.clone(), chars.clone(), i(1), i(2)],
    )
    .unwrap();
    assert_eq!(h.text(&s4), "ij");
    let s5 = new(&mut h);
    assert_eq!(
        h.call(S, "<init>", "([CII)V", &[s5, chars, i(2), i(2)])
            .unwrap_err()
            .reason,
        Reason::Throws
    );
    // Deprecated hibyte byte[] constructors (`([BI)V` and `([BIII)V`), widely used by DexGuard.
    let raw = h.v(&bytes(&[0x41, 0xFF, 0x00, 0x62]));
    let s6 = new(&mut h);
    h.call(S, "<init>", "([BI)V", &[s6.clone(), raw.clone(), i(0)])
        .unwrap();
    assert_eq!(h.text(&s6), "A\u{00ff}\0b");
    let s7 = new(&mut h);
    h.call(S, "<init>", "([BI)V", &[s7.clone(), raw.clone(), i(0x1203)])
        .unwrap();
    assert_eq!(h.text(&s7), "\u{0341}\u{03ff}\u{0300}\u{0362}");
    let s8 = new(&mut h);
    h.call(
        S,
        "<init>",
        "([BIII)V",
        &[s8.clone(), raw.clone(), i(0x01), i(1), i(2)],
    )
    .unwrap();
    assert_eq!(h.text(&s8), "\u{01ff}\u{0100}");
    let s9 = new(&mut h);
    assert_eq!(
        h.call(S, "<init>", "([BIII)V", &[s9, raw, i(0), i(3), i(2)])
            .unwrap_err()
            .reason,
        Reason::Throws
    );
    let x = h.s("\u{e9}");
    assert_eq!(
        ok!(h, S, "getBytes", "()[B", [x.clone()]),
        Some(bytes(&[0xC3, 0xA9]))
    );
    let ascii = h.s("US-ASCII");
    assert_eq!(
        why!(
            h,
            S,
            "getBytes",
            "(Ljava/lang/String;)[B",
            [x.clone(), ascii]
        ),
        Reason::Unmodelled
    );
    let unknown = h.s("x-unknown");
    assert_eq!(
        why!(
            h,
            S,
            "getBytes",
            "(Ljava/lang/String;)[B",
            [x.clone(), unknown]
        ),
        Reason::Unmodelled
    );
    // P3: the default charset below API 9 is refused; UTF-16 with its mark below 24.
    let mut old = TestHost::with_sdk(8);
    let y = old.s("a");
    assert_eq!(
        why!(old, S, "getBytes", "()[B", [y.clone()]),
        Reason::Platform
    );
    let mut mid = TestHost::with_sdk(21);
    let y = mid.s("a");
    let u16name = mid.s("UTF-16");
    assert_eq!(
        why!(
            mid,
            S,
            "getBytes",
            "(Ljava/lang/String;)[B",
            [y.clone(), u16name]
        ),
        Reason::Platform
    );
    let be = mid.s("utf-16be");
    assert_eq!(
        ok!(mid, S, "getBytes", "(Ljava/lang/String;)[B", [y, be]),
        Some(bytes(&[0, 0x61]))
    );
    // StandardCharsets and Charset.forName.
    let cs = h
        .call(
            "Ljava/nio/charset/StandardCharsets;",
            "UTF_16LE",
            "Ljava/nio/charset/Charset;",
            &[],
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        ok!(
            h,
            S,
            "getBytes",
            "(Ljava/nio/charset/Charset;)[B",
            [x, cs.clone()]
        ),
        Some(bytes(&[0xE9, 0]))
    );
    assert_eq!(
        ok!(
            h,
            "Ljava/nio/charset/Charset;",
            "name",
            "()Ljava/lang/String;",
            [cs.clone()]
        ),
        Some(ws("UTF-16LE"))
    );
    assert_eq!(
        why!(
            mid,
            "Ljava/nio/charset/Charset;",
            "toString",
            "()Ljava/lang/String;",
            [EvalValue::Null]
        ),
        Reason::Platform
    );
    let n = h.s("Utf-8");
    let fwd = h
        .call(
            "Ljava/nio/charset/Charset;",
            "forName",
            "(Ljava/lang/String;)Ljava/nio/charset/Charset;",
            &[n],
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        ok!(
            h,
            "Ljava/nio/charset/Charset;",
            "name",
            "()Ljava/lang/String;",
            [fwd.clone()]
        ),
        Some(ws("UTF-8"))
    );
    // `displayName()` is the canonical name on every release (plugin run P4c, a member §3.2
    // routed to the helper, which never whitelisted it).
    assert_eq!(
        ok!(
            h,
            "Ljava/nio/charset/Charset;",
            "displayName",
            "()Ljava/lang/String;",
            [fwd]
        ),
        Some(ws("UTF-8"))
    );
    assert_eq!(
        ok!(
            h,
            "Ljava/nio/charset/Charset;",
            "displayName",
            "()Ljava/lang/String;",
            [cs.clone()]
        ),
        Some(ws("UTF-16LE"))
    );
    let alias = h.s("utf8");
    assert_eq!(
        why!(
            h,
            "Ljava/nio/charset/Charset;",
            "forName",
            "(Ljava/lang/String;)Ljava/nio/charset/Charset;",
            [alias]
        ),
        Reason::Unmodelled
    );
}

#[test]
fn case_conversion_follows_the_locale_rule() {
    let mut h = TestHost::new();
    let s = h.s("hello-W0rld");
    assert_eq!(
        ok!(h, S, "toUpperCase", "()Ljava/lang/String;", [s.clone()]),
        Some(ws("HELLO-W0RLD"))
    );
    let t = h.s("title");
    assert_eq!(
        why!(h, S, "toUpperCase", "()Ljava/lang/String;", [t.clone()]),
        Reason::Locale
    );
    let root = h
        .call("Ljava/util/Locale;", "ROOT", "Ljava/util/Locale;", &[])
        .unwrap()
        .unwrap();
    assert_eq!(
        ok!(
            h,
            S,
            "toUpperCase",
            "(Ljava/util/Locale;)Ljava/lang/String;",
            [t, root.clone()]
        ),
        Some(ws("TITLE"))
    );
    let e = h.s("\u{e9}");
    assert_eq!(
        why!(
            h,
            S,
            "toLowerCase",
            "(Ljava/util/Locale;)Ljava/lang/String;",
            [e, root]
        ),
        Reason::HelperAbsent
    );
    assert_eq!(
        why!(
            h,
            S,
            "toLowerCase",
            "(Ljava/util/Locale;)Ljava/lang/String;",
            [s, EvalValue::Null]
        ),
        Reason::Throws
    );
}

#[test]
fn split_folds_one_literal_character() {
    let mut h = TestHost::new();
    let s = h.s("a,b,,c,,");
    let comma = h.s(",");
    let out = ok!(
        h,
        S,
        "split",
        "(Ljava/lang/String;)[Ljava/lang/String;",
        [s.clone(), comma.clone()]
    );
    let want = |v: &[&str]| {
        WireValue::Array(WireArray::Ref {
            ty: "[Ljava/lang/String;".into(),
            items: v.iter().map(|x| ws(x)).collect(),
        })
    };
    assert_eq!(out, Some(want(&["a", "b", "", "c"])));
    assert_eq!(
        ok!(
            h,
            S,
            "split",
            "(Ljava/lang/String;I)[Ljava/lang/String;",
            [s.clone(), comma, i(2)]
        ),
        Some(want(&["a", "b,,c,,"]))
    );
    let dot = h.s("\\.");
    let p = h.s("1.2.3");
    assert_eq!(
        ok!(
            h,
            S,
            "split",
            "(Ljava/lang/String;)[Ljava/lang/String;",
            [p, dot]
        ),
        Some(want(&["1", "2", "3"]))
    );
    let regex = h.s("\\d");
    assert_eq!(
        why!(
            h,
            S,
            "split",
            "(Ljava/lang/String;)[Ljava/lang/String;",
            [s.clone(), regex]
        ),
        Reason::HelperAbsent
    );
    let brace = h.s("}");
    assert_eq!(
        why!(
            h,
            S,
            "split",
            "(Ljava/lang/String;)[Ljava/lang/String;",
            [s, brace]
        ),
        Reason::HelperAbsent
    );
    let mut old = TestHost::with_sdk(8);
    let s = old.s("a,b");
    let comma = old.s(",");
    assert_eq!(
        why!(
            old,
            S,
            "split",
            "(Ljava/lang/String;)[Ljava/lang/String;",
            [s, comma]
        ),
        Reason::Platform
    );
}

#[test]
fn builders_mutate_in_place_and_return_themselves() {
    let mut h = TestHost::new();
    let b = builder(&mut h, "ab");
    let r = h
        .call(
            SB,
            "append",
            "(I)Ljava/lang/StringBuilder;",
            &[b.clone(), i(-7)],
        )
        .unwrap()
        .unwrap();
    assert_eq!(r, b, "append returns the receiver");
    h.call(
        SB,
        "append",
        "(C)Ljava/lang/StringBuilder;",
        &[b.clone(), i(0x63)],
    )
    .unwrap();
    h.call(
        SB,
        "append",
        "(Z)Ljava/lang/StringBuilder;",
        &[b.clone(), i(0)],
    )
    .unwrap();
    h.call(
        SB,
        "append",
        "(Ljava/lang/String;)Ljava/lang/StringBuilder;",
        &[b.clone(), EvalValue::Null],
    )
    .unwrap();
    let gt = h.s(">");
    h.call(
        SB,
        "insert",
        "(ILjava/lang/String;)Ljava/lang/StringBuilder;",
        &[b.clone(), i(0), gt],
    )
    .unwrap();
    assert_eq!(
        ok!(h, SB, "toString", "()Ljava/lang/String;", [b.clone()]),
        Some(ws(">ab-7cfalsenull"))
    );
    h.call(
        SB,
        "reverse",
        "()Ljava/lang/StringBuilder;",
        std::slice::from_ref(&b),
    )
    .unwrap();
    assert_eq!(
        ok!(h, SB, "toString", "()Ljava/lang/String;", [b.clone()]),
        Some(ws("lluneslafc7-ba>"))
    );
    h.call(SB, "setLength", "(I)V", &[b.clone(), i(3)]).unwrap();
    h.call(SB, "setCharAt", "(IC)V", &[b.clone(), i(0), i(0x4c)])
        .unwrap();
    h.call(
        SB,
        "deleteCharAt",
        "(I)Ljava/lang/StringBuilder;",
        &[b.clone(), i(1)],
    )
    .unwrap();
    assert_eq!(
        ok!(h, SB, "toString", "()Ljava/lang/String;", [b.clone()]),
        Some(ws("Lu"))
    );
    let xyz = h.s("xyz");
    h.call(
        SB,
        "replace",
        "(IILjava/lang/String;)Ljava/lang/StringBuilder;",
        &[b.clone(), i(1), i(9), xyz],
    )
    .unwrap();
    assert_eq!(
        ok!(h, SB, "toString", "()Ljava/lang/String;", [b.clone()]),
        Some(ws("Lxyz"))
    );
    assert_eq!(
        why!(
            h,
            SB,
            "delete",
            "(II)Ljava/lang/StringBuilder;",
            [b.clone(), i(5), i(6)]
        ),
        Reason::Throws
    );
    h.call(
        SB,
        "delete",
        "(II)Ljava/lang/StringBuilder;",
        &[b.clone(), i(1), i(99)],
    )
    .unwrap();
    assert_eq!(
        ok!(h, SB, "length", "()I", [b.clone()]),
        Some(WireValue::Int(1))
    );
    assert_eq!(
        why!(
            h,
            SB,
            "append",
            "(F)Ljava/lang/StringBuilder;",
            [b.clone(), i(0)]
        ),
        Reason::Unmodelled
    );
    assert_eq!(
        why!(h, SB, "capacity", "()I", [b.clone()]),
        Reason::Unmodelled
    );
    // Surrogates in reverse fold only from API 24.
    let mut old = TestHost::with_sdk(21);
    let sb = builder(&mut old, "a\u{1F600}");
    assert_eq!(
        why!(old, SB, "reverse", "()Ljava/lang/StringBuilder;", [sb]),
        Reason::Platform
    );
    // Receiver dispatch: CharSequence.length and Object.toString reach the builder's rows.
    let row = lookup_dispatched("Ljava/lang/CharSequence;", SB, "length", "()I", 21).unwrap();
    assert_eq!(row.class, SB);
    let row = lookup_dispatched(
        "Ljava/lang/Appendable;",
        SB,
        "append",
        "(Ljava/lang/CharSequence;)Ljava/lang/Appendable;",
        21,
    )
    .unwrap();
    assert_eq!(
        row.descriptor,
        "(Ljava/lang/CharSequence;)Ljava/lang/StringBuilder;"
    );
    assert!(lookup_dispatched("Ljava/lang/Number;", S, "intValue", "()I", 21).is_none());
}

#[test]
fn boxed_types_parse_and_format_by_the_jdk_grammar() {
    let mut h = TestHost::new();
    let int = "Ljava/lang/Integer;";
    let p = |h: &mut TestHost, s: &str, radix: i32| {
        let args = [h.s(s), i(radix)];
        h.eval(int, "parseInt", "(Ljava/lang/String;I)I", &args)
    };
    assert_eq!(p(&mut h, "-ff", 16), Ok(Some(WireValue::Int(-255))));
    assert_eq!(
        p(&mut h, "2147483648", 10).unwrap_err().reason,
        Reason::Throws
    );
    assert_eq!(p(&mut h, "+12", 10), Ok(Some(WireValue::Int(12))));
    let mut old = TestHost::with_sdk(21);
    let plus = old.s("+12");
    assert_eq!(
        why!(old, int, "parseInt", "(Ljava/lang/String;)I", [plus]),
        Reason::Platform
    );
    assert_eq!(
        ok!(h, int, "toHexString", "(I)Ljava/lang/String;", [i(-1)]),
        Some(ws("ffffffff"))
    );
    assert_eq!(
        ok!(
            h,
            int,
            "toString",
            "(II)Ljava/lang/String;",
            [i(-35), i(36)]
        ),
        Some(ws("-z"))
    );
    assert_eq!(
        ok!(h, int, "rotateLeft", "(II)I", [i(1), i(33)]),
        Some(WireValue::Int(2))
    );
    assert_eq!(
        ok!(h, int, "highestOneBit", "(I)I", [i(100)]),
        Some(WireValue::Int(64))
    );
    assert_eq!(
        ok!(h, int, "numberOfLeadingZeros", "(I)I", [i(0)]),
        Some(WireValue::Int(32))
    );
    assert_eq!(
        ok!(h, int, "divideUnsigned", "(II)I", [i(-1), i(2)]),
        Some(WireValue::Int(i32::MAX))
    );
    assert_eq!(
        why!(h, int, "divideUnsigned", "(II)I", [i(-1), i(0)]),
        Reason::Throws
    );
    let v = h
        .call(int, "valueOf", "(I)Ljava/lang/Integer;", &[i(7)])
        .unwrap()
        .unwrap();
    assert_eq!(h.heap.export(&v, int), Some(box_value(BoxKind::Int, 7)));
    assert_eq!(
        ok!(h, int, "hashCode", "()I", [v.clone()]),
        Some(WireValue::Int(7))
    );
    assert_eq!(
        ok!(h, int, "longValue", "()J", [v]),
        Some(WireValue::Long(7))
    );
    let lng = "Ljava/lang/Long;";
    assert_eq!(
        ok!(h, lng, "toBinaryString", "(J)Ljava/lang/String;", [l(5)]),
        Some(ws("101"))
    );
    assert_eq!(
        ok!(
            h,
            lng,
            "parseUnsignedLong",
            "(Ljava/lang/String;)J",
            [h_s(&mut h, "18446744073709551615")]
        ),
        Some(WireValue::Long(-1))
    );
    assert_eq!(
        ok!(h, lng, "hashCode", "(J)I", [l(-1)]),
        Some(WireValue::Int(0))
    );
    let sh = "Ljava/lang/Short;";
    assert_eq!(
        ok!(h, sh, "toUnsignedLong", "(S)J", [i(-1)]),
        Some(WireValue::Long(65535))
    );
    assert_eq!(
        ok!(h, sh, "reverseBytes", "(S)S", [i(0x1234)]),
        Some(WireValue::Short(0x3412))
    );
    assert_eq!(
        why!(
            h,
            sh,
            "parseShort",
            "(Ljava/lang/String;)S",
            [h_s(&mut h, "40000")]
        ),
        Reason::Throws
    );
    assert_eq!(
        ok!(h, "Ljava/lang/Byte;", "toUnsignedInt", "(B)I", [i(-1)]),
        Some(WireValue::Int(255))
    );
    assert_eq!(
        ok!(
            h,
            "Ljava/lang/Boolean;",
            "parseBoolean",
            "(Ljava/lang/String;)Z",
            [h_s(&mut h, "TrUe")]
        ),
        Some(WireValue::Boolean(true))
    );
    assert_eq!(
        ok!(h, "Ljava/lang/Boolean;", "hashCode", "(Z)I", [i(0)]),
        Some(WireValue::Int(1237))
    );
    assert_eq!(
        ok!(
            h,
            int,
            "decode",
            "(Ljava/lang/String;)Ljava/lang/Integer;",
            [h_s(&mut h, "-#1F")]
        ),
        Some(box_value(BoxKind::Int, -31))
    );
    assert_eq!(
        why!(
            h,
            int,
            "parseInt",
            "(Ljava/lang/String;)I",
            [h_s(&mut h, "\u{0663}")]
        ),
        Reason::HelperAbsent
    );
}

#[test]
fn character_members_need_no_table() {
    let mut h = TestHost::new();
    let c = "Ljava/lang/Character;";
    assert_eq!(
        ok!(h, c, "toChars", "(I)[C", [i(0x1F600)]),
        Some(WireValue::Array(WireArray::Char(vec![0xD83D, 0xDE00])))
    );
    assert_eq!(
        why!(h, c, "toChars", "(I)[C", [i(0x11_0000)]),
        Reason::Throws
    );
    assert_eq!(
        ok!(h, c, "toCodePoint", "(CC)I", [i(0xD83D), i(0xDE00)]),
        Some(WireValue::Int(0x1F600))
    );
    assert_eq!(
        ok!(h, c, "forDigit", "(II)C", [i(11), i(16)]),
        Some(WireValue::Char(u16::from(b'b')))
    );
    assert_eq!(
        ok!(h, c, "forDigit", "(II)C", [i(11), i(10)]),
        Some(WireValue::Char(0))
    );
    assert_eq!(
        ok!(h, c, "isISOControl", "(C)Z", [i(0x85)]),
        Some(WireValue::Boolean(true))
    );
    assert_eq!(
        ok!(h, c, "highSurrogate", "(I)C", [i(0x1F600)]),
        Some(WireValue::Char(0xD83D))
    );
    assert_eq!(
        ok!(
            h,
            c,
            "codePointAt",
            "(Ljava/lang/CharSequence;I)I",
            [h_s(&mut h, "x\u{1F600}"), i(1)]
        ),
        Some(WireValue::Int(0x1F600))
    );
    assert_eq!(
        why!(h, c, "isLetter", "(C)Z", [i(0x41)]),
        Reason::HelperAbsent
    );
    let mut old = TestHost::with_sdk(21);
    assert_eq!(
        why!(old, c, "toCodePoint", "(CC)I", [i(0x41), i(0x42)]),
        Reason::Platform
    );
    let mut older = TestHost::with_sdk(18);
    assert_eq!(
        why!(older, c, "forDigit", "(II)C", [i(1), i(10)]),
        Reason::Platform
    );
}

#[test]
fn floating_members_fold_by_the_java_grammar() {
    let mut h = TestHost::new();
    let d = "Ljava/lang/Double;";
    assert_eq!(
        ok!(
            h,
            d,
            "parseDouble",
            "(Ljava/lang/String;)D",
            [h_s(&mut h, " 1e3d ")]
        ),
        Some(WireValue::Double(1000f64.to_bits()))
    );
    assert_eq!(
        why!(
            h,
            d,
            "parseDouble",
            "(Ljava/lang/String;)D",
            [h_s(&mut h, "inf")]
        ),
        Reason::Throws
    );
    assert_eq!(
        ok!(
            h,
            "Ljava/lang/Float;",
            "floatToIntBits",
            "(F)I",
            [i(0x7fc0_0001)]
        ),
        Some(WireValue::Int(0x7fc0_0000))
    );
    assert_eq!(
        why!(
            h,
            "Ljava/lang/Float;",
            "floatToRawIntBits",
            "(F)I",
            [i(0x7fc0_0001)]
        ),
        Reason::NanBits
    );
    assert_eq!(
        why!(h, d, "toString", "(D)Ljava/lang/String;", [l(0)]),
        Reason::Unmodelled
    );
    let mut old = TestHost::with_sdk(21);
    assert_eq!(
        why!(
            old,
            d,
            "parseDouble",
            "(Ljava/lang/String;)D",
            [h_s(&mut old, "1")]
        ),
        Reason::Platform
    );
}

#[test]
fn math_follows_the_exact_specification() {
    let mut h = TestHost::new();
    let m = "Ljava/lang/Math;";
    let dv = |v: f64| EvalValue::double(v);
    assert_eq!(
        ok!(h, m, "abs", "(I)I", [i(i32::MIN)]),
        Some(WireValue::Int(i32::MIN))
    );
    assert_eq!(
        why!(h, m, "addExact", "(II)I", [i(i32::MAX), i(1)]),
        Reason::Throws
    );
    assert_eq!(
        ok!(h, m, "floorMod", "(II)I", [i(-7), i(3)]),
        Some(WireValue::Int(2))
    );
    assert_eq!(
        ok!(h, m, "floorDiv", "(JJ)J", [l(-7), l(2)]),
        Some(WireValue::Long(-4))
    );
    assert_eq!(
        ok!(h, m, "round", "(D)J", [dv(2.5)]),
        Some(WireValue::Long(3))
    );
    assert_eq!(
        ok!(h, m, "pow", "(DD)D", [dv(3.0), dv(4.0)]),
        Some(WireValue::Double(81f64.to_bits()))
    );
    assert_eq!(
        why!(h, m, "pow", "(DD)D", [dv(2.0), dv(0.5)]),
        Reason::HelperAbsent
    );
    assert_eq!(why!(h, m, "sin", "(D)D", [dv(1.0)]), Reason::HelperAbsent);
    assert_eq!(
        ok!(h, m, "sqrt", "(D)D", [dv(-1.0)]),
        Some(WireValue::Double(0x7ff8_0000_0000_0000))
    );
    assert_eq!(
        ok!(h, m, "multiplyHigh", "(JJ)J", [l(i64::MAX), l(4)]),
        Some(WireValue::Long(1))
    );
    // P1 below API 24: the Harmony formula differs at 0.49999999999999994.
    let mut old = TestHost::with_sdk(21);
    assert_eq!(
        why!(old, m, "round", "(D)J", [dv(0.499_999_999_999_999_94)]),
        Reason::Platform
    );
    assert_eq!(
        ok!(old, m, "round", "(D)J", [dv(2.5)]),
        Some(WireValue::Long(3))
    );
    let mut ancient = TestHost::with_sdk(3);
    assert_eq!(
        why!(ancient, m, "round", "(D)J", [dv(2.5)]),
        Reason::Platform
    );
}

#[test]
fn arrays_and_arraycopy_follow_the_jdk() {
    let mut h = TestHost::new();
    let a = "Ljava/util/Arrays;";
    let ints = h.v(&WireValue::Array(WireArray::Int(vec![1, 3, 5, 7])));
    assert_eq!(
        ok!(h, a, "copyOf", "([II)[I", [ints.clone(), i(6)]),
        Some(WireValue::Array(WireArray::Int(vec![1, 3, 5, 7, 0, 0])))
    );
    assert_eq!(
        ok!(h, a, "copyOfRange", "([III)[I", [ints.clone(), i(2), i(5)]),
        Some(WireValue::Array(WireArray::Int(vec![5, 7, 0])))
    );
    assert_eq!(
        why!(h, a, "copyOfRange", "([III)[I", [ints.clone(), i(5), i(6)]),
        Reason::Throws
    );
    assert_eq!(
        ok!(h, a, "binarySearch", "([II)I", [ints.clone(), i(5)]),
        Some(WireValue::Int(2))
    );
    assert_eq!(
        ok!(h, a, "binarySearch", "([II)I", [ints.clone(), i(4)]),
        Some(WireValue::Int(-3))
    );
    let dup = h.v(&WireValue::Array(WireArray::Int(vec![1, 1, 1])));
    assert_eq!(
        why!(h, a, "binarySearch", "([II)I", [dup, i(1)]),
        Reason::Platform
    );
    assert_eq!(
        ok!(h, a, "hashCode", "([I)I", [ints.clone()]),
        Some(WireValue::Int(956_357))
    );
    assert_eq!(
        ok!(h, a, "toString", "([I)Ljava/lang/String;", [ints.clone()]),
        Some(ws("[1, 3, 5, 7]"))
    );
    assert_eq!(
        ok!(
            h,
            a,
            "toString",
            "([I)Ljava/lang/String;",
            [EvalValue::Null]
        ),
        Some(ws("null"))
    );
    let fl = h.v(&WireValue::Array(WireArray::Float(vec![0])));
    assert_eq!(
        why!(h, a, "toString", "([F)Ljava/lang/String;", [fl]),
        Reason::Platform
    );
    let strs = h.v(&WireValue::Array(WireArray::Ref {
        ty: "[Ljava/lang/String;".into(),
        items: vec![ws("x"), WireValue::Null(S.into())],
    }));
    assert_eq!(
        ok!(
            h,
            a,
            "deepToString",
            "([Ljava/lang/Object;)Ljava/lang/String;",
            [strs.clone()]
        ),
        Some(ws("[x, null]"))
    );
    assert_eq!(
        ok!(h, a, "hashCode", "([Ljava/lang/Object;)I", [strs]),
        Some(WireValue::Int((31 + 120) * 31))
    );
    h.call(a, "fill", "([IIII)V", &[ints.clone(), i(1), i(3), i(9)])
        .unwrap();
    assert_eq!(
        h.heap.export(&ints, "[I"),
        Some(WireValue::Array(WireArray::Int(vec![1, 9, 9, 7])))
    );
    let dst = h.v(&WireValue::Array(WireArray::Int(vec![0; 3])));
    h.call(
        "Ljava/lang/System;",
        "arraycopy",
        "(Ljava/lang/Object;ILjava/lang/Object;II)V",
        &[ints.clone(), i(1), dst.clone(), i(0), i(3)],
    )
    .unwrap();
    assert_eq!(
        h.heap.export(&dst, "[I"),
        Some(WireValue::Array(WireArray::Int(vec![9, 9, 7])))
    );
    assert_eq!(
        why!(
            h,
            "Ljava/lang/System;",
            "arraycopy",
            "(Ljava/lang/Object;ILjava/lang/Object;II)V",
            [ints.clone(), i(2), dst.clone(), i(0), i(3)]
        ),
        Reason::Throws
    );
    // Overlapping copy within one array.
    h.call(
        "Ljava/lang/System;",
        "arraycopy",
        "(Ljava/lang/Object;ILjava/lang/Object;II)V",
        &[ints.clone(), i(0), ints.clone(), i(1), i(3)],
    )
    .unwrap();
    assert_eq!(
        h.heap.export(&ints, "[I"),
        Some(WireValue::Array(WireArray::Int(vec![1, 1, 9, 9])))
    );
}

#[test]
fn objects_and_object_members_refuse_identity() {
    let mut h = TestHost::new();
    let o = "Ljava/util/Objects;";
    let a = h.s("x");
    let b = h.s("x");
    assert_eq!(
        ok!(
            h,
            o,
            "equals",
            "(Ljava/lang/Object;Ljava/lang/Object;)Z",
            [a.clone(), b]
        ),
        Some(WireValue::Boolean(true))
    );
    assert_eq!(
        ok!(
            h,
            o,
            "equals",
            "(Ljava/lang/Object;Ljava/lang/Object;)Z",
            [EvalValue::Null, EvalValue::Null]
        ),
        Some(WireValue::Boolean(true))
    );
    assert_eq!(
        ok!(h, o, "hashCode", "(Ljava/lang/Object;)I", [EvalValue::Null]),
        Some(WireValue::Int(0))
    );
    assert_eq!(
        why!(
            h,
            o,
            "requireNonNull",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            [EvalValue::Null]
        ),
        Reason::Throws
    );
    assert_eq!(
        ok!(h, o, "checkIndex", "(II)I", [i(2), i(3)]),
        Some(WireValue::Int(2))
    );
    assert_eq!(
        why!(h, o, "checkIndex", "(II)I", [i(3), i(3)]),
        Reason::Throws
    );
    assert_eq!(
        ok!(
            h,
            o,
            "toString",
            "(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/String;",
            [EvalValue::Null, a.clone()]
        ),
        Some(ws("x"))
    );
    let arr = h.v(&WireValue::Array(WireArray::Ref {
        ty: "[Ljava/lang/Object;".into(),
        items: vec![ws("a"), box_value(BoxKind::Int, 2)],
    }));
    assert_eq!(
        ok!(h, o, "hash", "([Ljava/lang/Object;)I", [arr]),
        Some(WireValue::Int((31 + 97) * 31 + 2))
    );
    let sb = builder(&mut h, "q");
    assert_eq!(
        why!(h, o, "hashCode", "(Ljava/lang/Object;)I", [sb.clone()]),
        Reason::Identity
    );
    let empty = h.v(&WireValue::Array(WireArray::Int(vec![])));
    assert_eq!(
        why!(
            h,
            "Ljava/lang/Object;",
            "toString",
            "()Ljava/lang/String;",
            [empty]
        ),
        Reason::Identity
    );
    assert_eq!(
        ok!(
            h,
            "Ljava/lang/Object;",
            "getClass",
            "()Ljava/lang/Class;",
            [sb]
        ),
        Some(WireValue::Class(SB.into()))
    );
}

/// `getClass()` gives only a class every release gives: an abstract class (`MessageDigest`,
/// `Charset`, `ByteBuffer`, `CharBuffer`) is never the run-time class, and a helper object
/// only by its own class's constructor or for a class whose factories return no subclass
/// (DEOBF §3.1).
#[test]
fn get_class_refuses_abstract_and_factory_classes() {
    use crate::value::{CharsetKind, DigestAlg, Obj};
    let mut h = TestHost::new();
    let bytes = h.heap.alloc(Obj::Array(crate::value::ArrayObj {
        ty: std::rc::Rc::from("[B"),
        data: crate::value::ArrData::B(vec![0, 65]),
        origin: crate::value::Origin::Fresh,
    }));
    let bytes = bytes.unwrap();
    let step = |class: &str, name: &str, desc: &str| dexrs_plugin::BuildStep {
        member: dexrs_plugin::MemberRef::new(class, name, desc),
        args: Vec::new(),
    };
    let not_exact = [
        Obj::Digest {
            alg: DigestAlg::Sha256,
            name: std::rc::Rc::from(&[0x53u16][..]),
            data: Vec::new(),
        },
        Obj::Charset(CharsetKind::Utf8),
        Obj::ByteBuffer { array: bytes },
        Obj::CharView {
            array: bytes,
            position: 0,
        },
        Obj::Recipe {
            ty: std::rc::Rc::from("Ljava/security/MessageDigest;"),
            build: vec![step(
                "Ljava/security/MessageDigest;",
                "getInstance",
                "(Ljava/lang/String;)Ljava/security/MessageDigest;",
            )],
        },
        // An implementation class goes by the interface the helper's table has.
        Obj::Remote {
            handle: 1,
            class: "Ljavax/crypto/SecretKey;".into(),
        },
    ];
    for obj in not_exact {
        assert!(!obj.class_is_exact(), "{obj:?}");
        let v = EvalValue::Ref(h.heap.alloc(obj).unwrap());
        assert_eq!(
            why!(
                h,
                "Ljava/lang/Object;",
                "getClass",
                "()Ljava/lang/Class;",
                [v]
            ),
            Reason::Unmodelled
        );
    }
    let spec = Obj::Recipe {
        ty: std::rc::Rc::from("Ljavax/crypto/spec/SecretKeySpec;"),
        build: vec![step(
            "Ljavax/crypto/spec/SecretKeySpec;",
            "<init>",
            "([BLjava/lang/String;)V",
        )],
    };
    assert!(spec.class_is_exact());
    let big = Obj::Recipe {
        ty: std::rc::Rc::from("Ljava/math/BigInteger;"),
        build: vec![step(
            "Ljava/math/BigInteger;",
            "valueOf",
            "(J)Ljava/math/BigInteger;",
        )],
    };
    assert!(big.class_is_exact());
    for obj in [
        Obj::Charset(CharsetKind::Utf8),
        Obj::Locale(std::rc::Rc::from("en_US")),
        Obj::Random(1),
        Obj::B64Decoder(crate::value::B64Variant::Basic),
    ] {
        let exact = !matches!(obj, Obj::Charset(_));
        assert_eq!(obj.class_is_exact(), exact, "{obj:?}");
    }
    let loc = EvalValue::Ref(
        h.heap
            .alloc(Obj::Locale(std::rc::Rc::from("en_US")))
            .unwrap(),
    );
    assert_eq!(
        ok!(
            h,
            "Ljava/lang/Object;",
            "getClass",
            "()Ljava/lang/Class;",
            [loc]
        ),
        Some(WireValue::Class("Ljava/util/Locale;".into()))
    );
}

#[test]
fn random_matches_the_seeded_generator() {
    let mut h = TestHost::new();
    let r = "Ljava/util/Random;";
    let rnd = EvalValue::Ref(
        h.heap
            .alloc(crate::value::Obj::Uninit(std::rc::Rc::from(r)))
            .unwrap(),
    );
    h.call(r, "<init>", "(J)V", &[rnd.clone(), l(42)]).unwrap();
    // new Random(42): nextInt() = -1170105035, then nextInt(10) = 3? The JDK's sequence:
    assert_eq!(
        ok!(h, r, "nextInt", "()I", [rnd.clone()]),
        Some(WireValue::Int(-1_170_105_035))
    );
    assert_eq!(
        ok!(h, r, "nextInt", "(I)I", [rnd.clone(), i(100)]),
        Some(WireValue::Int(63))
    );
    h.call(r, "setSeed", "(J)V", &[rnd.clone(), l(42)]).unwrap();
    assert_eq!(
        ok!(h, r, "nextInt", "()I", [rnd.clone()]),
        Some(WireValue::Int(-1_170_105_035))
    );
    assert_eq!(
        why!(h, r, "nextInt", "(I)I", [rnd.clone(), i(0)]),
        Reason::Throws
    );
    assert_eq!(
        why!(h, r, "nextGaussian", "()D", [rnd]),
        Reason::HelperAbsent
    );
    let unseeded = EvalValue::Ref(
        h.heap
            .alloc(crate::value::Obj::Uninit(std::rc::Rc::from(r)))
            .unwrap(),
    );
    assert_eq!(why!(h, r, "<init>", "()V", [unseeded]), Reason::Unmodelled);
}

#[test]
fn message_digests_run_sha2_by_android_table() {
    let mut h = TestHost::new();
    let md = "Ljava/security/MessageDigest;";
    let name = h.s("sha-256");
    let d = h
        .call(
            md,
            "getInstance",
            "(Ljava/lang/String;)Ljava/security/MessageDigest;",
            &[name],
        )
        .unwrap()
        .unwrap();
    let input = h.v(&bytes(b"abc"));
    h.call(md, "update", "([B)V", &[d.clone(), input]).unwrap();
    let out = ok!(h, md, "digest", "()[B", [d.clone()]).unwrap();
    let WireValue::Array(WireArray::Byte(b)) = out else {
        panic!()
    };
    assert_eq!(b.len(), 32);
    assert_eq!(
        b[..4].iter().map(|&x| x as u8).collect::<Vec<_>>(),
        [0xba, 0x78, 0x16, 0xbf]
    );
    assert_eq!(
        ok!(h, md, "getDigestLength", "()I", [d.clone()]),
        Some(WireValue::Int(32))
    );
    assert_eq!(
        ok!(h, md, "getAlgorithm", "()Ljava/lang/String;", [d]),
        Some(ws("sha-256"))
    );
    assert_eq!(
        why!(
            h,
            md,
            "getInstance",
            "(Ljava/lang/String;)Ljava/security/MessageDigest;",
            [h_s(&mut h, "MD2")]
        ),
        Reason::HelperAbsent
    );
    let mut old = TestHost::with_sdk(21);
    assert_eq!(
        why!(
            old,
            md,
            "getInstance",
            "(Ljava/lang/String;)Ljava/security/MessageDigest;",
            [h_s(&mut old, "SHA-224")]
        ),
        Reason::HelperAbsent
    );
}

fn hex_of(w: Option<WireValue>) -> String {
    let Some(WireValue::Array(WireArray::Byte(b))) = w else {
        panic!("expected byte[], got {w:?}");
    };
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        use std::fmt::Write as _;
        let _ = write!(s, "{:02x}", x as u8);
    }
    s
}

#[test]
fn message_digests_md5_and_sha1_run_in_pure_rust() {
    let mut h = TestHost::with_sdk(1);
    let md = "Ljava/security/MessageDigest;";
    let get = "(Ljava/lang/String;)Ljava/security/MessageDigest;";

    // MD5 official RFC 1321 vectors, including incremental update(B)/update([BII)/reset().
    let md5_name = h.s("MD5");
    let md5 = h
        .call(md, "getInstance", get, &[md5_name])
        .unwrap()
        .unwrap();
    assert_eq!(
        ok!(h, md, "getDigestLength", "()I", [md5.clone()]),
        Some(WireValue::Int(16))
    );
    assert_eq!(
        ok!(h, md, "getAlgorithm", "()Ljava/lang/String;", [md5.clone()]),
        Some(ws("MD5"))
    );
    assert_eq!(
        hex_of(ok!(h, md, "digest", "()[B", [md5.clone()])),
        "d41d8cd98f00b204e9800998ecf8427e"
    );
    let abc = h.v(&bytes(b"abc"));
    assert_eq!(
        hex_of(ok!(h, md, "digest", "([B)[B", [md5.clone(), abc])),
        "900150983cd24fb0d6963f7d28e17f72"
    );
    // Feed "message digest" via update(B), update([B), update([BII), reset(), then re-feed.
    let garbage = h.v(&bytes(b"discard"));
    h.call(md, "update", "([B)V", &[md5.clone(), garbage])
        .unwrap();
    h.call(md, "reset", "()V", std::slice::from_ref(&md5))
        .unwrap();
    h.call(md, "update", "(B)V", &[md5.clone(), i(i32::from(b'm'))])
        .unwrap();
    let msg = h.v(&bytes(b"xxessage digestyy"));
    h.call(md, "update", "([BII)V", &[md5.clone(), msg, i(2), i(13)])
        .unwrap();
    assert_eq!(
        hex_of(ok!(h, md, "digest", "()[B", [md5])),
        "f96b697d7cb7938d525a2f31aaf161d0"
    );

    // SHA-1 official FIPS 180-4 vectors (documented API 1+ name "SHA-1", case-insensitive).
    for alias in ["SHA-1", "sha-1"] {
        let alias_val = h.s(alias);
        let d = h
            .call(md, "getInstance", get, &[alias_val])
            .unwrap()
            .unwrap();
        assert_eq!(
            ok!(h, md, "getDigestLength", "()I", [d.clone()]),
            Some(WireValue::Int(20))
        );
        assert_eq!(
            ok!(h, md, "getAlgorithm", "()Ljava/lang/String;", [d.clone()]),
            Some(ws(alias))
        );
        assert_eq!(
            hex_of(ok!(h, md, "digest", "()[B", [d.clone()])),
            "da39a3ee5e6b4b0d3255bfef95601890afd80709"
        );
        let abc = h.v(&bytes(b"abc"));
        h.call(md, "update", "([B)V", &[d.clone(), abc]).unwrap();
        assert_eq!(
            hex_of(ok!(h, md, "digest", "()[B", [d])),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
    }

    // Undocumented aliases ("SHA", "SHA1") refuse in PureFold (not in Android's documented table).
    for undocumented in ["SHA", "SHA1", "sha", "sha1"] {
        let val = h.s(undocumented);
        assert_eq!(
            why!(h, md, "getInstance", get, [val]),
            Reason::HelperAbsent,
            "undocumented alias {undocumented} must refuse"
        );
    }
}

#[test]
fn crc32_and_adler32_run_in_pure_rust() {
    const CRC32: &str = "Ljava/util/zip/CRC32;";
    const ADLER32: &str = "Ljava/util/zip/Adler32;";
    let mut h = TestHost::with_sdk(1);

    let new_obj = |h: &mut TestHost, cls: &str| {
        let id = h
            .heap
            .alloc(crate::value::Obj::Uninit(std::rc::Rc::from(cls)))
            .unwrap();
        let v = EvalValue::Ref(id);
        h.call(cls, "<init>", "()V", std::slice::from_ref(&v))
            .unwrap();
        v
    };

    // CRC32: initial 0, "123456789" -> 0xCBF43926 (positive unsigned u32 widened to i64).
    let crc = new_obj(&mut h, CRC32);
    assert_eq!(
        ok!(h, CRC32, "getValue", "()J", [crc.clone()]),
        Some(WireValue::Long(0))
    );
    let digits = h.v(&bytes(b"123456789"));
    h.call(CRC32, "update", "([B)V", &[crc.clone(), digits.clone()])
        .unwrap();
    assert_eq!(
        ok!(h, CRC32, "getValue", "()J", [crc.clone()]),
        Some(WireValue::Long(0xCBF4_3926))
    );

    // Reset + mixed update(I) (masking high bits) and update([BII).
    h.call(CRC32, "reset", "()V", std::slice::from_ref(&crc))
        .unwrap();
    assert_eq!(
        ok!(h, CRC32, "getValue", "()J", [crc.clone()]),
        Some(WireValue::Long(0))
    );
    h.call(
        CRC32,
        "update",
        "(I)V",
        &[crc.clone(), i(0x1234_0000 | i32::from(b'1'))],
    )
    .unwrap();
    h.call(
        CRC32,
        "update",
        "([BII)V",
        &[crc.clone(), digits.clone(), i(1), i(8)],
    )
    .unwrap();
    assert_eq!(
        ok!(h, CRC32, "getValue", "()J", [crc.clone()]),
        Some(WireValue::Long(0xCBF4_3926))
    );

    // CRC32 getClass() and Checksum interface dispatch.
    assert_eq!(
        ok!(
            h,
            "Ljava/lang/Object;",
            "getClass",
            "()Ljava/lang/Class;",
            [crc.clone()]
        ),
        Some(WireValue::Class(CRC32.into()))
    );
    assert_eq!(
        lookup_dispatched("Ljava/util/zip/Checksum;", CRC32, "getValue", "()J", 1)
            .unwrap()
            .class,
        CRC32
    );
    // Checksum.update([B)V was added in Android API 33; direct CRC32/Adler32.update([B)V is API 1.
    for cls in [CRC32, ADLER32] {
        assert!(
            lookup_dispatched("Ljava/util/zip/Checksum;", cls, "update", "([B)V", 21).is_none()
        );
        assert!(
            lookup_dispatched("Ljava/util/zip/Checksum;", cls, "update", "([B)V", 32).is_none()
        );
        assert_eq!(
            lookup_dispatched("Ljava/util/zip/Checksum;", cls, "update", "([B)V", 33)
                .unwrap()
                .class,
            cls
        );
        assert_eq!(
            lookup_dispatched(cls, cls, "update", "([B)V", 1)
                .unwrap()
                .class,
            cls
        );
        assert_eq!(
            lookup_dispatched("Ljava/util/zip/Checksum;", cls, "update", "([BII)V", 1)
                .unwrap()
                .class,
            cls
        );
        assert_eq!(
            super::classify_jdk_throw(cls, "update", "range out of bounds"),
            Some("Ljava/lang/ArrayIndexOutOfBoundsException;")
        );
        assert_eq!(
            super::classify_jdk_throw(cls, "update", "negative offset"),
            Some("Ljava/lang/ArrayIndexOutOfBoundsException;")
        );
    }

    // Adler32: initial 1, "Wikipedia" -> 0x11E60398.
    let adler = new_obj(&mut h, ADLER32);
    assert_eq!(
        ok!(h, ADLER32, "getValue", "()J", [adler.clone()]),
        Some(WireValue::Long(1))
    );
    let wiki = h.v(&bytes(b"Wikipedia"));
    h.call(ADLER32, "update", "([B)V", &[adler.clone(), wiki.clone()])
        .unwrap();
    assert_eq!(
        ok!(h, ADLER32, "getValue", "()J", [adler.clone()]),
        Some(WireValue::Long(0x11E6_0398))
    );
    h.call(ADLER32, "reset", "()V", std::slice::from_ref(&adler))
        .unwrap();
    assert_eq!(
        ok!(h, ADLER32, "getValue", "()J", [adler.clone()]),
        Some(WireValue::Long(1))
    );
    h.call(
        ADLER32,
        "update",
        "(I)V",
        &[adler.clone(), i(i32::from(b'W'))],
    )
    .unwrap();
    h.call(
        ADLER32,
        "update",
        "([BII)V",
        &[adler.clone(), wiki.clone(), i(1), i(8)],
    )
    .unwrap();
    assert_eq!(
        ok!(h, ADLER32, "getValue", "()J", [adler.clone()]),
        Some(WireValue::Long(0x11E6_0398))
    );
    assert_eq!(
        ok!(
            h,
            "Ljava/lang/Object;",
            "getClass",
            "()Ljava/lang/Class;",
            [adler.clone()]
        ),
        Some(WireValue::Class(ADLER32.into()))
    );

    // Null & OOB checks -> Reason::Throws for both CRC32 and Adler32.
    for (cls, recv) in [(CRC32, crc.clone()), (ADLER32, adler.clone())] {
        assert_eq!(
            why!(h, cls, "update", "([B)V", [recv.clone(), EvalValue::Null]),
            Reason::Throws
        );
        assert_eq!(
            why!(
                h,
                cls,
                "update",
                "([BII)V",
                [recv.clone(), EvalValue::Null, i(0), i(0)]
            ),
            Reason::Throws
        );
        for (off, len) in [(-1, 1), (0, -1), (5, 5), (10, 0), (i32::MAX, 1)] {
            assert_eq!(
                why!(
                    h,
                    cls,
                    "update",
                    "([BII)V",
                    [recv.clone(), digits.clone(), i(off), i(len)]
                ),
                Reason::Throws,
                "{cls} off={off} len={len}"
            );
        }
        assert_eq!(
            why!(h, cls, "getValue", "()J", [EvalValue::Null]),
            Reason::Throws
        );
    }

    // Fuel charging per byte updated and tight-budget refusal.
    let big = h.v(&WireValue::Array(WireArray::Byte(vec![0x55; 4096])));
    h.fuel = dexrs_ir::Fuel::new(u64::MAX / 2);
    h.call(CRC32, "update", "([B)V", &[crc.clone(), big.clone()])
        .unwrap();
    let used = u64::MAX / 2 - h.fuel.remaining();
    assert!(used >= 4096, "expected >= 4096 fuel, got {used}");

    h.fuel = dexrs_ir::Fuel::new(100);
    assert_eq!(
        why!(h, ADLER32, "update", "([B)V", [adler, big]),
        Reason::Budget
    );
}

#[test]
fn base64_codecs_fold() {
    let mut h = TestHost::with_sdk(26);
    let ab = "Landroid/util/Base64;";
    assert_eq!(
        ok!(
            h,
            ab,
            "decode",
            "(Ljava/lang/String;I)[B",
            [h_s(&mut h, "aGVs\nbG8="), i(0)]
        ),
        Some(bytes(b"hello"))
    );
    assert_eq!(
        why!(
            h,
            ab,
            "decode",
            "(Ljava/lang/String;I)[B",
            [h_s(&mut h, "Q"), i(0)]
        ),
        Reason::Throws
    );
    let input = h.v(&bytes(b"hello"));
    assert_eq!(
        ok!(
            h,
            ab,
            "encodeToString",
            "([BI)Ljava/lang/String;",
            [input.clone(), i(0)]
        ),
        Some(ws("aGVsbG8=\n"))
    );
    let enc = h
        .call(
            "Ljava/util/Base64;",
            "getUrlEncoder",
            "()Ljava/util/Base64$Encoder;",
            &[],
        )
        .unwrap()
        .unwrap();
    let enc2 = h
        .call(
            "Ljava/util/Base64$Encoder;",
            "withoutPadding",
            "()Ljava/util/Base64$Encoder;",
            &[enc],
        )
        .unwrap()
        .unwrap();
    let raw = h.v(&bytes(&[0xfb, 0xff]));
    assert_eq!(
        ok!(
            h,
            "Ljava/util/Base64$Encoder;",
            "encodeToString",
            "([B)Ljava/lang/String;",
            [enc2, raw]
        ),
        Some(ws("-_8"))
    );
    let dec = h
        .call(
            "Ljava/util/Base64;",
            "getDecoder",
            "()Ljava/util/Base64$Decoder;",
            &[],
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        ok!(
            h,
            "Ljava/util/Base64$Decoder;",
            "decode",
            "(Ljava/lang/String;)[B",
            [dec.clone(), h_s(&mut h, "aGVsbG8")]
        ),
        Some(bytes(b"hello"))
    );
    assert_eq!(
        why!(
            h,
            "Ljava/util/Base64$Decoder;",
            "decode",
            "(Ljava/lang/String;)[B",
            [dec, h_s(&mut h, "aGVs bG8=")]
        ),
        Reason::Throws
    );
    // java.util.Base64 is confirmed on every release that has it (API 26 on; below it the
    // kept instruction throws, §3.1): it evaluates at min-sdk 21 too (the MIME rule below
    // API 34 is java_base64_folds_below_its_api_level_and_refuses_the_old_mime_skip).
    let mut old = TestHost::with_sdk(21);
    assert!(
        old.call(
            "Ljava/util/Base64;",
            "getDecoder",
            "()Ljava/util/Base64$Decoder;",
            &[]
        )
        .unwrap()
        .is_some()
    );
}

#[test]
fn the_char_pool_idiom_reads_big_endian_chars() {
    let mut h = TestHost::new();
    let data = h.v(&bytes(&[0, 0x41, 0, 0x42, 0x30, 0x42]));
    let bb = h
        .call(
            "Ljava/nio/ByteBuffer;",
            "wrap",
            "([B)Ljava/nio/ByteBuffer;",
            &[data],
        )
        .unwrap()
        .unwrap();
    let cb = h
        .call(
            "Ljava/nio/ByteBuffer;",
            "asCharBuffer",
            "()Ljava/nio/CharBuffer;",
            &[bb],
        )
        .unwrap()
        .unwrap();
    let out = h.v(&WireValue::Array(WireArray::Char(vec![0; 4])));
    h.call(
        "Ljava/nio/CharBuffer;",
        "get",
        "([CII)Ljava/nio/CharBuffer;",
        &[cb.clone(), out.clone(), i(1), i(2)],
    )
    .unwrap();
    assert_eq!(
        h.heap.export(&out, "[C"),
        Some(WireValue::Array(WireArray::Char(vec![0, 0x41, 0x42, 0])))
    );
    h.call(
        "Ljava/nio/CharBuffer;",
        "get",
        "([CII)Ljava/nio/CharBuffer;",
        &[cb.clone(), out.clone(), i(0), i(1)],
    )
    .unwrap();
    assert_eq!(
        h.heap.export(&out, "[C"),
        Some(WireValue::Array(WireArray::Char(vec![
            0x3042, 0x41, 0x42, 0
        ])))
    );
    assert_eq!(
        why!(
            h,
            "Ljava/nio/CharBuffer;",
            "get",
            "([CII)Ljava/nio/CharBuffer;",
            [cb, out, i(0), i(1)]
        ),
        Reason::Throws
    );
}

#[test]
fn android_statics_are_exact_ports() {
    let mut h = TestHost::new();
    assert_eq!(
        ok!(
            h,
            "Landroid/graphics/Color;",
            "rgb",
            "(III)I",
            [i(1), i(2), i(3)]
        ),
        Some(WireValue::Int(0xff01_0203_u32 as i32))
    );
    assert_eq!(
        ok!(h, "Landroid/graphics/Color;", "alpha", "(I)I", [i(-1)]),
        Some(WireValue::Int(255))
    );
    assert_eq!(
        ok!(
            h,
            "Landroid/text/TextUtils;",
            "getTrimmedLength",
            "(Ljava/lang/CharSequence;)I",
            [h_s(&mut h, "  ab ")]
        ),
        Some(WireValue::Int(2))
    );
    assert_eq!(
        ok!(
            h,
            "Landroid/text/TextUtils;",
            "isEmpty",
            "(Ljava/lang/CharSequence;)Z",
            [EvalValue::Null]
        ),
        Some(WireValue::Boolean(true))
    );
    assert_eq!(
        ok!(
            h,
            "Landroid/text/TextUtils;",
            "indexOf",
            "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;I)I",
            [h_s(&mut h, "abc"), h_s(&mut h, ""), i(-4)]
        ),
        Some(WireValue::Int(-4))
    );
    assert_eq!(
        ok!(
            h,
            "Landroid/text/TextUtils;",
            "getCapsMode",
            "(Ljava/lang/CharSequence;II)I",
            [EvalValue::Null, i(-1), i(0x7000)]
        ),
        Some(WireValue::Int(0))
    );
    assert_eq!(
        ok!(
            h,
            "Landroid/text/TextUtils;",
            "getCapsMode",
            "(Ljava/lang/CharSequence;II)I",
            [h_s(&mut h, "x"), i(0), i(0x1000)]
        ),
        Some(WireValue::Int(0x1000))
    );
    assert_eq!(
        ok!(
            h,
            "Landroid/view/View$MeasureSpec;",
            "makeMeasureSpec",
            "(II)I",
            [i(100), i(1 << 30)]
        ),
        Some(WireValue::Int((1 << 30) | 0x64))
    );
    assert_eq!(
        why!(
            h,
            "Landroid/view/View$MeasureSpec;",
            "makeMeasureSpec",
            "(II)I",
            [i(-1), i(1 << 30)]
        ),
        Reason::Platform
    );
    assert_eq!(
        ok!(
            h,
            "Landroid/view/KeyEvent;",
            "getModifierMetaStateMask",
            "()I",
            []
        ),
        Some(WireValue::Int(0x770FF))
    );
    assert_eq!(
        ok!(
            h,
            "Landroid/widget/ExpandableListView;",
            "getPackedPositionForChild",
            "(II)J",
            [i(1), i(-1)]
        ),
        Some(WireValue::Long(-1))
    );
    assert_eq!(
        ok!(
            h,
            "Landroid/widget/ExpandableListView;",
            "getPackedPositionChild",
            "(J)I",
            [l(0x8000_0001_0000_0002_u64 as i64)]
        ),
        Some(WireValue::Int(2))
    );
    let mut old = TestHost::with_sdk(9);
    assert_eq!(
        why!(
            old,
            "Landroid/view/View;",
            "resolveSize",
            "(II)I",
            [i(0x0100_0000), i(0)]
        ),
        Reason::Platform
    );
    assert_eq!(
        ok!(
            old,
            "Landroid/view/View;",
            "resolveSize",
            "(II)I",
            [i(5), i((2 << 30) | 3)]
        ),
        Some(WireValue::Int(3))
    );
}

#[test]
fn bounds_refuse_hostile_sizes_without_allocating() {
    let mut h = TestHost::new();
    let s = h.s("ab");
    assert_eq!(
        why!(
            h,
            S,
            "repeat",
            "(I)Ljava/lang/String;",
            [s, i((1 << 21) + 1)]
        ),
        Reason::Size
    );
    let b = builder(&mut h, "");
    assert_eq!(
        why!(h, SB, "setLength", "(I)V", [b.clone(), i(1 << 23)]),
        Reason::Size
    );
    assert_eq!(
        why!(h, SB, "ensureCapacity", "(I)V", [b, i(i32::MAX)]),
        Reason::Size
    );
    let big = h.v(&WireValue::Array(WireArray::Byte(vec![0; 16])));
    assert_eq!(
        why!(
            h,
            "Ljava/util/Arrays;",
            "copyOf",
            "([BI)[B",
            [big.clone(), i(4_000_001)]
        ),
        Reason::Size
    );
    assert_eq!(
        why!(h, "Ljava/util/Arrays;", "copyOf", "([BI)[B", [big, i(-1)]),
        Reason::Throws
    );
    assert!(h.heap.len() < 10, "nothing large was allocated");
    // max-table-size bounds results too.
    let mut small = TestHost::new();
    small.opts.max_table_size = 3;
    let s = small.s("ab");
    assert_eq!(
        why!(small, S, "repeat", "(I)Ljava/lang/String;", [s, i(2)]),
        Reason::Size
    );
}

#[test]
fn every_call_charges_one_plus_its_elements() {
    let mut h = TestHost::new();
    h.fuel = dexrs_ir::Fuel::new(1000);
    let s = h.s("abcd");
    let before = h.fuel.remaining();
    h.call(S, "substring", "(I)Ljava/lang/String;", &[s.clone(), i(1)])
        .unwrap();
    // 1 + 4 (receiver) + 3 (result).
    assert_eq!(before - h.fuel.remaining(), 8);
    h.fuel = dexrs_ir::Fuel::new(4);
    assert_eq!(why!(h, S, "length", "()I", [s]), Reason::Budget);
}

#[test]
fn floor_division_of_the_minimum_by_minus_one_folds() {
    let mut h = TestHost::new();
    let m = "Ljava/lang/Math;";
    // floorDiv(MIN, -1) overflows to MIN and floorMod(MIN, -1) is 0, as in the JDK.
    assert_eq!(
        ok!(h, m, "floorDiv", "(II)I", [i(i32::MIN), i(-1)]),
        Some(WireValue::Int(i32::MIN))
    );
    assert_eq!(
        ok!(h, m, "floorMod", "(II)I", [i(i32::MIN), i(-1)]),
        Some(WireValue::Int(0))
    );
    assert_eq!(
        ok!(h, m, "floorDiv", "(JJ)J", [l(i64::MIN), l(-1)]),
        Some(WireValue::Long(i64::MIN))
    );
    assert_eq!(
        ok!(h, m, "floorMod", "(JJ)J", [l(i64::MIN), l(-1)]),
        Some(WireValue::Long(0))
    );
    assert_eq!(
        ok!(h, m, "floorDiv", "(JI)J", [l(i64::MIN), i(-1)]),
        Some(WireValue::Long(i64::MIN))
    );
    assert_eq!(
        ok!(h, m, "floorMod", "(JI)I", [l(i64::MIN), i(-1)]),
        Some(WireValue::Int(0))
    );
    assert_eq!(
        ok!(h, m, "floorMod", "(II)I", [i(i32::MIN), i(3)]),
        Some(WireValue::Int(1))
    );
    assert_eq!(
        why!(h, m, "floorMod", "(II)I", [i(i32::MIN), i(0)]),
        Reason::Throws
    );
}

#[test]
fn copy_sign_of_a_nan_sign_refuses() {
    let mut h = TestHost::new();
    let m = "Ljava/lang/Math;";
    let dv = |v: f64| EvalValue::double(v);
    let fv = |v: f32| EvalValue::float(v);
    // The evaluator's computed NaN is canonical, the original's may be negative (x86).
    assert_eq!(
        why!(h, m, "copySign", "(DD)D", [dv(1.0), dv(f64::NAN)]),
        Reason::NanBits
    );
    assert_eq!(
        why!(h, m, "copySign", "(FF)F", [fv(1.0), fv(f32::NAN)]),
        Reason::NanBits
    );
    assert_eq!(
        ok!(h, m, "copySign", "(DD)D", [dv(2.0), dv(-0.0)]),
        Some(WireValue::Double((-2f64).to_bits()))
    );
    assert_eq!(
        ok!(h, m, "copySign", "(FF)F", [fv(3.0), fv(-0.0)]),
        Some(WireValue::Float((-3f32).to_bits()))
    );
}

#[test]
fn short_and_byte_compare_by_release() {
    let sh = "Ljava/lang/Short;";
    let by = "Ljava/lang/Byte;";
    // From API 24 (ojluni): the difference.
    let mut h = TestHost::new();
    assert_eq!(
        ok!(h, sh, "compare", "(SS)I", [i(5), i(2)]),
        Some(WireValue::Int(3))
    );
    assert_eq!(
        ok!(h, by, "compare", "(BB)I", [i(-100), i(27)]),
        Some(WireValue::Int(-127))
    );
    let a = h.v(&box_value(BoxKind::Short, 7));
    let b = h.v(&box_value(BoxKind::Short, 2));
    assert_eq!(
        ok!(
            h,
            sh,
            "compareTo",
            "(Ljava/lang/Short;)I",
            [a.clone(), b.clone()]
        ),
        Some(WireValue::Int(5))
    );
    // Integer and Long stay -1, 0, 1.
    assert_eq!(
        ok!(h, "Ljava/lang/Integer;", "compare", "(II)I", [i(5), i(2)]),
        Some(WireValue::Int(1))
    );
    // Below API 24 (Harmony): -1, 0, 1, so only those differences fold.
    let mut old = TestHost::with_sdk(21);
    assert_eq!(
        why!(old, sh, "compare", "(SS)I", [i(5), i(2)]),
        Reason::Platform
    );
    assert_eq!(
        ok!(old, sh, "compare", "(SS)I", [i(5), i(4)]),
        Some(WireValue::Int(1))
    );
    assert_eq!(
        ok!(old, by, "compare", "(BB)I", [i(3), i(3)]),
        Some(WireValue::Int(0))
    );
    let a = old.v(&box_value(BoxKind::Short, 7));
    let b = old.v(&box_value(BoxKind::Short, 2));
    assert_eq!(
        why!(old, sh, "compareTo", "(Ljava/lang/Short;)I", [a, b]),
        Reason::Platform
    );
}

/// A fresh `Object[1]` whose element is itself.
fn self_array(h: &mut TestHost) -> EvalValue {
    let a = h.v(&WireValue::Array(WireArray::Ref {
        ty: "[Ljava/lang/Object;".into(),
        items: vec![WireValue::Null("Ljava/lang/Object;".into())],
    }));
    let me = a.clone();
    assert!(h.heap.array_mut(&a).unwrap().data.set(0, me));
    a
}

/// `depth` nested `Object[1]`s around a string.
fn chain(h: &mut TestHost, depth: usize) -> EvalValue {
    let mut v = h.s("x");
    for _ in 0..depth {
        let a = h.v(&WireValue::Array(WireArray::Ref {
            ty: "[Ljava/lang/Object;".into(),
            items: vec![WireValue::Null("Ljava/lang/Object;".into())],
        }));
        assert!(h.heap.array_mut(&a).unwrap().data.set(0, v));
        v = a;
    }
    v
}

#[test]
fn deep_members_refuse_cycles_and_deep_nesting() {
    let arrays = "Ljava/util/Arrays;";
    let objects = "Ljava/util/Objects;";
    let mut h = TestHost::new();
    let (a, b) = (self_array(&mut h), self_array(&mut h));
    // The JVM overflows its stack here; the evaluator refuses instead of crashing.
    assert_eq!(
        why!(
            h,
            arrays,
            "deepEquals",
            "([Ljava/lang/Object;[Ljava/lang/Object;)Z",
            [a.clone(), b.clone()]
        ),
        Reason::Depth
    );
    assert_eq!(
        why!(
            h,
            objects,
            "deepEquals",
            "(Ljava/lang/Object;Ljava/lang/Object;)Z",
            [a.clone(), b.clone()]
        ),
        Reason::Depth
    );
    assert_eq!(
        why!(
            h,
            arrays,
            "deepHashCode",
            "([Ljava/lang/Object;)I",
            [a.clone()]
        ),
        Reason::Depth
    );
    assert_eq!(
        ok!(
            h,
            arrays,
            "deepToString",
            "([Ljava/lang/Object;)Ljava/lang/String;",
            [a.clone()]
        ),
        Some(ws("[[...]]"))
    );
    // The same object compares equal without being walked.
    assert_eq!(
        ok!(
            h,
            arrays,
            "deepEquals",
            "([Ljava/lang/Object;[Ljava/lang/Object;)Z",
            [a.clone(), a]
        ),
        Some(WireValue::Boolean(true))
    );
    // Deep acyclic chains: equal within the bound, refused past it.
    let (x, y) = (chain(&mut h, 60), chain(&mut h, 60));
    assert_eq!(
        ok!(
            h,
            arrays,
            "deepEquals",
            "([Ljava/lang/Object;[Ljava/lang/Object;)Z",
            [x, y]
        ),
        Some(WireValue::Boolean(true))
    );
    let (x, y) = (chain(&mut h, 5000), chain(&mut h, 5000));
    assert_eq!(
        why!(
            h,
            objects,
            "deepEquals",
            "(Ljava/lang/Object;Ljava/lang/Object;)Z",
            [x.clone(), y]
        ),
        Reason::Depth
    );
    assert_eq!(
        why!(
            h,
            arrays,
            "deepHashCode",
            "([Ljava/lang/Object;)I",
            [x.clone()]
        ),
        Reason::Depth
    );
    assert_eq!(
        why!(
            h,
            arrays,
            "deepToString",
            "([Ljava/lang/Object;)Ljava/lang/String;",
            [x]
        ),
        Reason::Depth
    );
}

#[test]
fn replace_bounds_its_result_before_building_it() {
    let mut h = TestHost::new();
    let n = 20_000;
    let s = h.v(&WireValue::String(vec![u16::from(b'a'); n].into()));
    let t = h.s("a");
    let r = h.v(&WireValue::String(vec![u16::from(b'b'); n].into()));
    let e = h.s("");
    let d = "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Ljava/lang/String;";
    let objects = h.heap.len();
    h.fuel = dexrs_ir::Fuel::new(1_000_000);
    // n * n = 4 * 10^8 code units: refused, charged only the arguments.
    assert_eq!(
        why!(h, S, "replace", d, [s.clone(), t, r.clone()]),
        Reason::Size
    );
    assert_eq!(why!(h, S, "replace", d, [s.clone(), e, r]), Reason::Size);
    assert_eq!(h.heap.len(), objects, "nothing was allocated");
    assert!(1_000_000 - h.fuel.remaining() < 4 * n as u64 + 10);
    // Within the bound it folds.
    let ab = h.s("abab");
    let b = h.s("b");
    let c = h.s("cc");
    assert_eq!(ok!(h, S, "replace", d, [ab, b, c]), Some(ws("accacc")));
}

#[test]
fn elements_read_by_hashing_and_comparing_are_charged() {
    let mut h = TestHost::new();
    let long = h.v(&WireValue::String(vec![u16::from(b'z'); 10_000].into()));
    // k references to one long string: each hash reads it.
    let k = 50;
    let arr = h.v(&WireValue::Array(WireArray::Ref {
        ty: "[Ljava/lang/Object;".into(),
        items: vec![WireValue::Null("Ljava/lang/Object;".into()); k],
    }));
    for j in 0..k {
        assert!(h.heap.array_mut(&arr).unwrap().data.set(j, long.clone()));
    }
    let charged = |h: &mut TestHost, class: &str, name: &str, desc: &str, args: &[EvalValue]| {
        h.fuel = dexrs_ir::Fuel::new(u64::MAX / 2);
        h.call(class, name, desc, args).unwrap();
        u64::MAX / 2 - h.fuel.remaining()
    };
    let read = (k * 10_000) as u64;
    let a = "Ljava/util/Arrays;";
    assert!(
        charged(
            &mut h,
            a,
            "hashCode",
            "([Ljava/lang/Object;)I",
            std::slice::from_ref(&arr)
        ) >= read
    );
    assert!(
        charged(
            &mut h,
            a,
            "deepHashCode",
            "([Ljava/lang/Object;)I",
            std::slice::from_ref(&arr)
        ) >= read
    );
    assert!(
        charged(
            &mut h,
            "Ljava/util/Objects;",
            "hash",
            "([Ljava/lang/Object;)I",
            std::slice::from_ref(&arr)
        ) >= read
    );
    assert!(
        charged(
            &mut h,
            a,
            "equals",
            "([Ljava/lang/Object;[Ljava/lang/Object;)Z",
            &[arr.clone(), arr.clone()]
        ) >= u64::try_from(k).unwrap()
    );
    let other = h.v(&WireValue::Array(WireArray::Ref {
        ty: "[Ljava/lang/Object;".into(),
        items: vec![WireValue::Null("Ljava/lang/Object;".into()); k],
    }));
    for j in 0..k {
        let copy = h.v(&WireValue::String(vec![u16::from(b'z'); 10_000].into()));
        assert!(h.heap.array_mut(&other).unwrap().data.set(j, copy));
    }
    assert!(
        charged(
            &mut h,
            a,
            "equals",
            "([Ljava/lang/Object;[Ljava/lang/Object;)Z",
            &[arr, other]
        ) >= 2 * read
    );
    // With too little fuel the hash refuses before reading everything.
    let arr2 = h.v(&WireValue::Array(WireArray::Ref {
        ty: "[Ljava/lang/String;".into(),
        items: vec![WireValue::String(vec![u16::from(b'z'); 10_000].into()); 3],
    }));
    h.fuel = dexrs_ir::Fuel::new(15_000);
    assert_eq!(
        why!(h, a, "hashCode", "([Ljava/lang/Object;)I", [arr2]),
        Reason::Budget
    );
}

#[test]
fn builders_digests_and_views_work_in_place() {
    // n appends charge n units: no append copies the builder.
    let appends = |n: usize| {
        let mut h = TestHost::new();
        let b = builder(&mut h, "");
        h.fuel = dexrs_ir::Fuel::new(u64::MAX / 2);
        for _ in 0..n {
            h.call(
                SB,
                "append",
                "(C)Ljava/lang/StringBuilder;",
                &[b.clone(), i(0x61)],
            )
            .unwrap();
        }
        let len = h
            .call(SB, "length", "()I", std::slice::from_ref(&b))
            .unwrap()
            .unwrap();
        assert_eq!(len, i(n as i32));
        u64::MAX / 2 - h.fuel.remaining()
    };
    assert_eq!(appends(2000), 2 * appends(1000) - 1);
    // A member that reads the whole builder charges its length.
    let mut h = TestHost::new();
    let b = builder(&mut h, &"x".repeat(5000));
    let needle = h.s("y");
    h.fuel = dexrs_ir::Fuel::new(1_000_000);
    assert_eq!(
        ok!(
            h,
            SB,
            "indexOf",
            "(Ljava/lang/String;)I",
            [b.clone(), needle]
        ),
        Some(WireValue::Int(-1))
    );
    assert!(1_000_000 - h.fuel.remaining() >= 5000);
    // A builder argument is charged as its contents.
    let s = h.s("x");
    h.fuel = dexrs_ir::Fuel::new(1_000_000);
    assert_eq!(
        ok!(
            h,
            S,
            "contentEquals",
            "(Ljava/lang/CharSequence;)Z",
            [s, b.clone()]
        ),
        Some(WireValue::Boolean(false))
    );
    assert!(1_000_000 - h.fuel.remaining() >= 5000);
    // Digest updates are fed in place, one unit each.
    let md = "Ljava/security/MessageDigest;";
    let updates = |n: usize| {
        let mut h = TestHost::new();
        let name = h.s("SHA-256");
        let d = h
            .call(
                md,
                "getInstance",
                "(Ljava/lang/String;)Ljava/security/MessageDigest;",
                &[name],
            )
            .unwrap()
            .unwrap();
        h.fuel = dexrs_ir::Fuel::new(u64::MAX / 2);
        for k in 0..n {
            h.call(md, "update", "(B)V", &[d.clone(), i(k as i32)])
                .unwrap();
        }
        let used = u64::MAX / 2 - h.fuel.remaining();
        let out = h.eval(md, "digest", "()[B", &[d]).unwrap().unwrap();
        (used, out)
    };
    let (u1, _) = updates(1000);
    let (u2, out) = updates(3);
    assert_eq!(u1, 1000);
    assert_eq!(u2, 3);
    let want = super::digest::digest(crate::value::DigestAlg::Sha256, &[0, 1, 2]);
    assert_eq!(
        out,
        WireValue::Array(WireArray::Byte(want.iter().map(|&x| x as i8).collect()))
    );
}

#[test]
fn locales_and_shared_objects_have_their_equality() {
    // java.util.Base64 folds from API 26.
    let mut h = TestHost::with_sdk(26);
    let loc = "Ljava/util/Locale;";
    let field = |h: &mut TestHost, name: &str| h.call(loc, name, loc, &[]).unwrap().unwrap();
    let (us, us2, uk, en) = (
        field(&mut h, "US"),
        field(&mut h, "US"),
        field(&mut h, "UK"),
        field(&mut h, "ENGLISH"),
    );
    let o = "Ljava/lang/Object;";
    let eq = "(Ljava/lang/Object;)Z";
    // Locale.equals is by content: two reads of one constant are equal.
    assert_eq!(
        ok!(h, o, "equals", eq, [us.clone(), us2]),
        Some(WireValue::Boolean(true))
    );
    assert_eq!(
        ok!(h, o, "equals", eq, [us.clone(), uk.clone()]),
        Some(WireValue::Boolean(false))
    );
    assert_eq!(
        ok!(h, o, "equals", eq, [en, us.clone()]),
        Some(WireValue::Boolean(false))
    );
    // Its string form and hash are not modelled.
    assert_eq!(
        why!(h, o, "toString", "()Ljava/lang/String;", [us.clone()]),
        Reason::Unmodelled
    );
    assert_eq!(
        why!(
            h,
            S,
            "valueOf",
            "(Ljava/lang/Object;)Ljava/lang/String;",
            [uk.clone()]
        ),
        Reason::Unmodelled
    );
    assert_eq!(
        why!(h, o, "hashCode", "()I", [us.clone()]),
        Reason::Identity
    );
    // Case conversion still reads the language.
    let s = h.s("title");
    assert_eq!(
        ok!(
            h,
            S,
            "toUpperCase",
            "(Ljava/util/Locale;)Ljava/lang/String;",
            [s, us]
        ),
        Some(ws("TITLE"))
    );
    // The Base64 codecs are shared instances in the original: identity is unknown.
    let b64 = "Ljava/util/Base64;";
    let get = "()Ljava/util/Base64$Encoder;";
    let e1 = h.call(b64, "getEncoder", get, &[]).unwrap().unwrap();
    let e2 = h.call(b64, "getEncoder", get, &[]).unwrap().unwrap();
    assert_eq!(why!(h, o, "equals", eq, [e1, e2]), Reason::Identity);
    // A ByteBuffer compares by content: not modelled.
    let bytes = h.v(&bytes(&[1, 2]));
    let w = "([B)Ljava/nio/ByteBuffer;";
    let b1 = h
        .call(
            "Ljava/nio/ByteBuffer;",
            "wrap",
            w,
            std::slice::from_ref(&bytes),
        )
        .unwrap()
        .unwrap();
    let b2 = h
        .call("Ljava/nio/ByteBuffer;", "wrap", w, &[bytes])
        .unwrap()
        .unwrap();
    assert_eq!(why!(h, o, "equals", eq, [b1, b2]), Reason::Identity);
    // A builder is a fresh object in the original too: identity.
    let (s1, s2) = (builder(&mut h, "a"), builder(&mut h, "a"));
    assert_eq!(
        ok!(h, o, "equals", eq, [s1.clone(), s2]),
        Some(WireValue::Boolean(false))
    );
    assert_eq!(
        ok!(h, o, "equals", eq, [s1.clone(), s1]),
        Some(WireValue::Boolean(true))
    );
}

#[test]
fn binary_search_orders_every_nan_last() {
    let mut h = TestHost::new();
    let arr = h.v(&WireValue::Array(WireArray::Float(vec![
        1f32.to_bits(),
        f32::NAN.to_bits(),
    ])));
    // A NaN key with the sign bit set is found where the canonical NaN is (the JVM: 1).
    let key = EvalValue::I32(0xffc0_0000_u32 as i32);
    assert_eq!(
        ok!(
            h,
            "Ljava/util/Arrays;",
            "binarySearch",
            "([FF)I",
            [arr, key]
        ),
        Some(WireValue::Int(1))
    );
}

#[test]
fn jdk_writers_record_the_argument_arrays_they_write() {
    use crate::value::Origin;
    let mut h = TestHost::new();
    let src = h.v(&WireValue::Array(WireArray::Int(vec![1, 2, 3])));
    let dst = h
        .heap
        .import_with(
            &WireValue::Array(WireArray::Int(vec![0; 3])),
            Origin::Arg {
                slot: 2,
                writable: true,
            },
        )
        .unwrap();
    assert!(h.heap.take_written().is_empty());
    h.call(
        "Ljava/lang/System;",
        "arraycopy",
        "(Ljava/lang/Object;ILjava/lang/Object;II)V",
        &[src, i(0), dst.clone(), i(0), i(3)],
    )
    .unwrap();
    assert_eq!(h.heap.take_written().into_iter().collect::<Vec<_>>(), [2]);
    h.call("Ljava/util/Arrays;", "fill", "([II)V", &[dst, i(7)])
        .unwrap();
    assert_eq!(h.heap.take_written().into_iter().collect::<Vec<_>>(), [2]);
    assert!(h.heap.take_written().is_empty());
}

/// `java.util.Base64` is confirmed on every release that has it (API 26 on); the MIME
/// decoder's skip of a byte above 0x7f after the encoded data threw up to android-13
/// (API 33), so it is refused below API 34 and folds from there.
#[test]
fn java_base64_folds_below_its_api_level_and_refuses_the_old_mime_skip() {
    const DEC: &str = "Ljava/util/Base64$Decoder;";
    const B64: &str = "Ljava/util/Base64;";
    for sdk in [21, 34] {
        let mut h = TestHost::with_sdk(sdk);
        let d = h
            .call(B64, "getDecoder", "()Ljava/util/Base64$Decoder;", &[])
            .unwrap()
            .unwrap();
        let s = h.s("aGk=");
        let out = h
            .eval(DEC, "decode", "(Ljava/lang/String;)[B", &[d, s])
            .unwrap();
        assert_eq!(out, Some(bytes(b"hi")), "sdk {sdk}");
        let m = h
            .call(B64, "getMimeDecoder", "()Ljava/util/Base64$Decoder;", &[])
            .unwrap()
            .unwrap();
        let input = h.v(&bytes(&[b'a', b'G', b'k', b'=', 0xC3]));
        let got = h.call(DEC, "decode", "([B)[B", &[m.clone(), input]);
        if sdk < 34 {
            assert_eq!(got.unwrap_err().reason, Reason::Platform);
        } else {
            let v = got.unwrap().unwrap();
            assert_eq!(h.heap.export(&v, "[B"), Some(bytes(b"hi")));
        }
        // Without such a byte the MIME decoder folds at every level.
        let input = h.v(&bytes(b"aG\r\nk="));
        let v = h
            .call(DEC, "decode", "([B)[B", &[m, input])
            .unwrap()
            .unwrap();
        assert_eq!(h.heap.export(&v, "[B"), Some(bytes(b"hi")));
    }
}

/// Plugin run P5 (`docs/DEOBF.md` §10.2): the `AndroidApiHandler` members §3.2 routes to Rust
/// that P4 left out, each an exact port of the AOSP code its citation names, positive and
/// negative.
#[test]
fn p5_android_ports_fold_exactly_and_refuse_elsewhere() {
    const TU: &str = "Landroid/text/TextUtils;";
    let mut h = TestHost::with_sdk(21);
    let s = h.s("ab\u{1f600}c");
    // getOffsetBefore / After on a String: 0 and 1, the end, surrogate pairs.
    let before = "(Ljava/lang/CharSequence;I)I";
    assert_eq!(
        ok!(h, TU, "getOffsetBefore", before, [s.clone(), i(0)]),
        Some(WireValue::Int(0))
    );
    assert_eq!(
        ok!(h, TU, "getOffsetBefore", before, [s.clone(), i(1)]),
        Some(WireValue::Int(0))
    );
    assert_eq!(
        ok!(h, TU, "getOffsetBefore", before, [s.clone(), i(4)]),
        Some(WireValue::Int(2))
    );
    assert_eq!(
        ok!(h, TU, "getOffsetBefore", before, [s.clone(), i(3)]),
        Some(WireValue::Int(2))
    );
    assert_eq!(
        ok!(h, TU, "getOffsetAfter", before, [s.clone(), i(2)]),
        Some(WireValue::Int(4))
    );
    assert_eq!(
        ok!(h, TU, "getOffsetAfter", before, [s.clone(), i(5)]),
        Some(WireValue::Int(5))
    );
    assert_eq!(
        ok!(h, TU, "getOffsetAfter", before, [s.clone(), i(4)]),
        Some(WireValue::Int(5))
    );
    // Out of range: charAt throws in the original.
    assert_eq!(
        why!(h, TU, "getOffsetBefore", before, [s.clone(), i(9)]),
        Reason::Throws
    );
    assert_eq!(
        why!(h, TU, "getOffsetAfter", before, [s.clone(), i(-3)]),
        Reason::Throws
    );
    // The end-bounded indexOf / lastIndexOf on a String, as their segments run.
    let ch4 = "(Ljava/lang/CharSequence;CII)I";
    let t = h.s("abcabc");
    assert_eq!(
        ok!(h, TU, "indexOf", ch4, [t.clone(), i(99), i(1), i(6)]),
        Some(WireValue::Int(2))
    );
    assert_eq!(
        ok!(h, TU, "indexOf", ch4, [t.clone(), i(97), i(1), i(3)]),
        Some(WireValue::Int(-1))
    );
    assert_eq!(
        ok!(h, TU, "indexOf", ch4, [t.clone(), i(97), i(5), i(2)]),
        Some(WireValue::Int(-1))
    );
    assert_eq!(
        ok!(h, TU, "lastIndexOf", ch4, [t.clone(), i(97), i(0), i(99)]),
        Some(WireValue::Int(3))
    );
    assert_eq!(
        ok!(h, TU, "lastIndexOf", ch4, [t.clone(), i(97), i(1), i(2)]),
        Some(WireValue::Int(-1))
    );
    assert_eq!(
        ok!(h, TU, "lastIndexOf", ch4, [t.clone(), i(97), i(0), i(-1)]),
        Some(WireValue::Int(-1))
    );
    // An end past the string throws in getChars (the first segment), a negative start too.
    assert_eq!(
        why!(h, TU, "indexOf", ch4, [t.clone(), i(97), i(0), i(9)]),
        Reason::Throws
    );
    assert_eq!(
        why!(h, TU, "indexOf", ch4, [t.clone(), i(97), i(-1), i(3)]),
        Reason::Throws
    );
    assert_eq!(
        why!(h, TU, "lastIndexOf", ch4, [t.clone(), i(97), i(-1), i(3)]),
        Reason::Throws
    );
    let cs4 = "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;II)I";
    let bc = h.s("bc");
    let empty = h.s("");
    assert_eq!(
        ok!(h, TU, "indexOf", cs4, [t.clone(), bc.clone(), i(2), i(6)]),
        Some(WireValue::Int(4))
    );
    assert_eq!(
        ok!(h, TU, "indexOf", cs4, [t.clone(), bc.clone(), i(0), i(2)]),
        Some(WireValue::Int(-1))
    );
    assert_eq!(
        ok!(h, TU, "indexOf", cs4, [t.clone(), empty, i(7), i(0)]),
        Some(WireValue::Int(7))
    );
    // A candidate whose region runs past the haystack throws in regionMatches' getChars.
    let cd = h.s("cd");
    assert_eq!(
        why!(h, TU, "indexOf", cs4, [t.clone(), cd, i(0), i(99)]),
        Reason::Throws
    );
    // Drawable.resolveOpacity.
    let dr = "Landroid/graphics/drawable/Drawable;";
    for (a, b, r) in [
        (-1, -1, -1),
        (0, -3, 0),
        (-1, -3, -3),
        (-1, -2, -2),
        (-1, 5, -1),
    ] {
        assert_eq!(
            ok!(h, dr, "resolveOpacity", "(II)I", [i(a), i(b)]),
            Some(WireValue::Int(r)),
            "{a} {b}"
        );
    }
    // TypedValue: complexToFloat of radix 23p0 and 0p23, complexToFraction by unit.
    let tv = "Landroid/util/TypedValue;";
    let f = |v: f32| Some(WireValue::Float(v.to_bits()));
    assert_eq!(ok!(h, tv, "complexToFloat", "(I)F", [i(0)]), f(0.0));
    assert_eq!(
        ok!(h, tv, "complexToFloat", "(I)F", [i(0x0000_0200)]),
        f(2.0)
    );
    assert_eq!(
        ok!(h, tv, "complexToFloat", "(I)F", [i(0x8000_0030_u32 as i32)]),
        f(-1.0)
    );
    let frac = "(IFF)F";
    let fl = |v: f32| EvalValue::float(v);
    assert_eq!(
        ok!(
            h,
            tv,
            "complexToFraction",
            frac,
            [i(0x200), fl(3.0), fl(5.0)]
        ),
        f(6.0)
    );
    assert_eq!(
        ok!(
            h,
            tv,
            "complexToFraction",
            frac,
            [i(0x201), fl(3.0), fl(5.0)]
        ),
        f(10.0)
    );
    assert_eq!(
        ok!(
            h,
            tv,
            "complexToFraction",
            frac,
            [i(0x202), fl(3.0), fl(5.0)]
        ),
        f(0.0)
    );
    assert_eq!(
        ok!(h, tv, "complexToFraction", frac, [i(0), fl(-3.0), fl(5.0)]),
        f(-0.0)
    );
    assert_eq!(
        ok!(
            h,
            tv,
            "complexToFraction",
            frac,
            [i(0), fl(f32::NAN), fl(5.0)]
        ),
        Some(WireValue::Float(0x7fc0_0000))
    );
    // CdmaCellLocation.convertQuartSecToDecDegrees: API 17, refused below it by the table.
    let cdma = "Landroid/telephony/cdma/CdmaCellLocation;";
    assert_eq!(
        ok!(h, cdma, "convertQuartSecToDecDegrees", "(I)D", [i(14400)]),
        Some(WireValue::Double(1.0f64.to_bits()))
    );
    assert_eq!(
        why!(
            h,
            cdma,
            "convertQuartSecToDecDegrees",
            "(I)D",
            [i(2_592_001)]
        ),
        Reason::Throws
    );
    // KeyEvent: getDeadChar's accent 0 everywhere, a repeat or space from API 19.
    let ke = "Landroid/view/KeyEvent;";
    assert_eq!(
        ok!(h, ke, "getDeadChar", "(II)I", [i(0), i(97)]),
        Some(WireValue::Int(0))
    );
    assert_eq!(
        ok!(h, ke, "getDeadChar", "(II)I", [i(0x60), i(0x20)]),
        Some(WireValue::Int(0x60))
    );
    assert_eq!(
        why!(h, ke, "getDeadChar", "(II)I", [i(0x60), i(97)]),
        Reason::Unmodelled
    );
    let mut old = TestHost::with_sdk(18);
    assert_eq!(
        why!(old, ke, "getDeadChar", "(II)I", [i(0x60), i(0x60)]),
        Reason::Platform
    );
    // Accent 0 below API 19 is DEAD.get(c): a `c` whose high half holds an accent is a DEAD
    // key there (`ACUTE | 'A'` gives U+00C1 at 1.6 to 4.0.1), so only a 16-bit `c` folds;
    // from API 19 every `c` gives 0.
    let mut ics = TestHost::with_sdk(14);
    assert_eq!(
        why!(ics, ke, "getDeadChar", "(II)I", [i(0), i(0x00B4_0041)]),
        Reason::Platform
    );
    assert_eq!(
        why!(ics, ke, "getDeadChar", "(II)I", [i(0), i(-1)]),
        Reason::Platform
    );
    assert_eq!(
        ok!(ics, ke, "getDeadChar", "(II)I", [i(0), i(97)]),
        Some(WireValue::Int(0))
    );
    assert_eq!(
        ok!(ics, ke, "getDeadChar", "(II)I", [i(0), i(0xFFFF)]),
        Some(WireValue::Int(0))
    );
    assert_eq!(
        ok!(h, ke, "getDeadChar", "(II)I", [i(0), i(0x00B4_0041)]),
        Some(WireValue::Int(0))
    );
    assert_eq!(
        ok!(h, ke, "normalizeMetaState", "(I)I", [i(0)]),
        Some(WireValue::Int(0))
    );
    assert_eq!(
        why!(h, ke, "normalizeMetaState", "(I)I", [i(1)]),
        Reason::Unmodelled
    );
    let e = h.s("");
    let home = h.s("KEYCODE_HOME");
    assert_eq!(
        ok!(
            h,
            ke,
            "keyCodeFromString",
            "(Ljava/lang/String;)I",
            [e.clone()]
        ),
        Some(WireValue::Int(0))
    );
    assert_eq!(
        why!(h, ke, "keyCodeFromString", "(Ljava/lang/String;)I", [home]),
        Reason::Unmodelled
    );
    let me = "Landroid/view/MotionEvent;";
    assert_eq!(
        ok!(h, me, "axisFromString", "(Ljava/lang/String;)I", [e]),
        Some(WireValue::Int(-1))
    );
    let x = h.s("AXIS_X");
    assert_eq!(
        why!(h, me, "axisFromString", "(Ljava/lang/String;)I", [x]),
        Reason::Unmodelled
    );
    // Below the citations' confirmed levels the rows refuse (§3.6 P2).
    let mut api13 = TestHost::with_sdk(13);
    let e13 = api13.s("");
    assert_eq!(
        why!(api13, me, "axisFromString", "(Ljava/lang/String;)I", [e13]),
        Reason::Platform
    );
    // AndroidCharacter.getMirror: ASCII only.
    let ac = "Landroid/text/AndroidCharacter;";
    for (c, m) in [('(', ')'), (']', '['), ('{', '}'), ('>', '<'), ('a', 'a')] {
        assert_eq!(
            ok!(h, ac, "getMirror", "(C)C", [i(c as i32)]),
            Some(WireValue::Char(m as u16)),
            "{c}"
        );
    }
    assert_eq!(
        why!(h, ac, "getMirror", "(C)C", [i(0x2208)]),
        Reason::Unmodelled
    );
}

/// The members §14 leaves unported stay unmodelled (`ViewConfiguration.getScrollFriction`
/// reads a resource from android-16.0.0_r1; `Process.getGidForName` is a native `getgrnam`).
#[test]
fn p5_unported_android_members_have_no_row() {
    for (c, n, d) in [
        (
            "Landroid/view/ViewConfiguration;",
            "getScrollFriction",
            "()F",
        ),
        (
            "Landroid/os/Process;",
            "getGidForName",
            "(Ljava/lang/String;)I",
        ),
    ] {
        assert!(super::lookup(c, n, d).is_none(), "{c}.{n}{d}");
    }
    // The device-range getters are §11.1's, not rows of this table.
    for r in super::ranges::RANGES {
        assert!(
            super::lookup(r.class, r.name, r.descriptor).is_none(),
            "{}",
            r.name
        );
    }
}

#[test]
fn pointf_length_exact_and_refused_inputs() {
    const PF: &str = "Landroid/graphics/PointF;";
    let mut h = TestHost::new();
    let f = |v: f32| EvalValue::float(v);
    let wf = |v: f32| Some(WireValue::Float(v.to_bits()));

    // Exact IEEE 754 / JLS `Math.hypot` special & axis-aligned cases.
    assert_eq!(ok!(h, PF, "length", "(FF)F", [f(0.0), f(0.0)]), wf(0.0));
    assert_eq!(ok!(h, PF, "length", "(FF)F", [f(-0.0), f(-0.0)]), wf(0.0));
    assert_eq!(ok!(h, PF, "length", "(FF)F", [f(0.0), f(-3.5)]), wf(3.5));
    assert_eq!(ok!(h, PF, "length", "(FF)F", [f(-4.25), f(-0.0)]), wf(4.25));
    assert_eq!(
        ok!(
            h,
            PF,
            "length",
            "(FF)F",
            [f(f32::NEG_INFINITY), f(f32::NAN)]
        ),
        wf(f32::INFINITY)
    );
    assert_eq!(
        ok!(h, PF, "length", "(FF)F", [f(f32::NAN), f(0.0)]),
        wf(f32::NAN)
    );
    // Non-axis finite pairs refuse under §3.6 P15.
    assert_eq!(
        why!(h, PF, "length", "(FF)F", [f(3.0), f(4.0)]),
        Reason::Platform
    );
}

#[test]
fn textutils_index_of_empty_and_non_looping_accepts_opaque_char() {
    const TU: &str = "Landroid/text/TextUtils;";
    let mut h = TestHost::new();
    let empty = h.s("");
    let op_c = EvalValue::Opaque(crate::value::OpaqueId(1));
    let op_i = EvalValue::Opaque(crate::value::OpaqueId(2));
    assert_eq!(
        ok!(
            h,
            TU,
            "indexOf",
            "(Ljava/lang/CharSequence;C)I",
            [empty.clone(), op_c.clone()]
        ),
        Some(WireValue::Int(-1))
    );
    assert_eq!(
        ok!(
            h,
            TU,
            "indexOf",
            "(Ljava/lang/CharSequence;CI)I",
            [empty.clone(), op_c.clone(), op_i.clone()]
        ),
        Some(WireValue::Int(-1))
    );
    assert_eq!(
        ok!(
            h,
            TU,
            "lastIndexOf",
            "(Ljava/lang/CharSequence;CI)I",
            [empty.clone(), op_c.clone(), op_i]
        ),
        Some(WireValue::Int(-1))
    );
    assert_eq!(
        ok!(
            h,
            TU,
            "indexOf",
            "(Ljava/lang/CharSequence;CII)I",
            [empty, op_c, i(0), i(0)]
        ),
        Some(WireValue::Int(-1))
    );
}

/// Helper to build an `Object[]` on `h`'s heap for `String.format` tests.
fn obj_array(h: &mut TestHost, items: Vec<EvalValue>) -> EvalValue {
    let id = h
        .heap
        .alloc(crate::value::Obj::Array(crate::value::ArrayObj {
            ty: std::rc::Rc::from("[Ljava/lang/Object;"),
            data: crate::value::ArrData::L(items),
            origin: crate::value::Origin::Fresh,
        }))
        .unwrap();
    EvalValue::Ref(id)
}

/// `obj_array(..)` with the items evaluated before the host is borrowed.
macro_rules! obj_arr {
    ($h:ident, [$($a:expr),* $(,)?]) => {{
        let items: Vec<EvalValue> = vec![$($a),*];
        obj_array(&mut $h, items)
    }};
}

#[test]
fn string_format_conversions_and_indexing() {
    const FMT2: &str = "(Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;";
    const FMT3: &str =
        "(Ljava/util/Locale;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;";
    let mut h = TestHost::new();

    // Real-world obfuscator case (Stealer d/j1.java::l4): String.format("%s%s", ["\\", "u"]).
    let fmt = h.s("%s%s");
    let args = obj_arr!(h, [h.s("\\"), h.s("u")]);
    assert_eq!(ok!(h, S, "format", FMT2, [fmt, args]), Some(ws("\\u")));

    // %s / %S: null, String, StringBuilder, boxed primitives, precision, width, left-justify.
    let f = h.s("[%s|%S|%.2s|%-6s|%6s|%s|%s]");
    let a2 = obj_arr!(
        h,
        [
            EvalValue::Null,
            EvalValue::Null,
            h.s("hello"),
            h.s("ab"),
            h.s("ab"),
            builder(&mut h, "world"),
            h.v(&box_value(BoxKind::Int, -7)),
        ]
    );
    assert_eq!(
        ok!(h, S, "format", FMT2, [f, a2]),
        Some(ws("[null|NULL|he|ab    |    ab|world|-7]"))
    );
    // %S with ASCII without 'i' folds in 2-arg; with 'i' refuses in 2-arg but folds with Locale.US.
    let f_upper = h.s("%S");
    let abc = obj_arr!(h, [h.s("abc")]);
    assert_eq!(
        ok!(h, S, "format", FMT2, [f_upper.clone(), abc]),
        Some(ws("ABC"))
    );
    let hi = obj_arr!(h, [h.s("hi")]);
    assert_eq!(
        why!(h, S, "format", FMT2, [f_upper.clone(), hi.clone()]),
        Reason::Locale
    );
    let loc_us = h
        .call("Ljava/util/Locale;", "US", "Ljava/util/Locale;", &[])
        .unwrap()
        .unwrap();
    let loc_root = h
        .call("Ljava/util/Locale;", "ROOT", "Ljava/util/Locale;", &[])
        .unwrap()
        .unwrap();
    let loc_en = h
        .call("Ljava/util/Locale;", "ENGLISH", "Ljava/util/Locale;", &[])
        .unwrap()
        .unwrap();
    for loc in [EvalValue::Null, loc_root.clone(), loc_us, loc_en] {
        assert_eq!(
            ok!(h, S, "format", FMT3, [loc, f_upper.clone(), hi.clone()]),
            Some(ws("HI"))
        );
    }
    // Truncation happens before uppercasing: %.1S on "hi" is "H" in all locales.
    let f_trunc = h.s("%.1S");
    assert_eq!(
        ok!(h, S, "format", FMT2, [f_trunc, hi.clone()]),
        Some(ws("H"))
    );

    // %02x / %04X / %o are locale-independent and fold under 2-arg (default locale).
    let f_hex10 = h.s("%02x");
    let a_hex10 = obj_arr!(h, [h.v(&box_value(BoxKind::Int, 10))]);
    assert_eq!(
        ok!(h, S, "format", FMT2, [f_hex10, a_hex10]),
        Some(ws("0a"))
    );
    let neg_b = h.v(&box_value(BoxKind::Byte, -1));
    let neg_s = h.v(&box_value(BoxKind::Short, -1));
    let neg_i = h.v(&box_value(BoxKind::Int, -1));
    let neg_l = h.v(&box_value(BoxKind::Long, -1));
    let f_hex = h.s("%02x|%04X|%x|%x");
    let a_hex = obj_arr!(
        h,
        [neg_b.clone(), neg_s.clone(), neg_i.clone(), neg_l.clone()]
    );
    assert_eq!(
        ok!(h, S, "format", FMT2, [f_hex, a_hex]),
        Some(ws("ff|FFFF|ffffffff|ffffffffffffffff"))
    );
    let f_oct = h.s("%o|%o|%o|%o");
    let a_oct = obj_arr!(h, [neg_b, neg_s, neg_i.clone(), neg_l]);
    assert_eq!(
        ok!(h, S, "format", FMT2, [f_oct, a_oct]),
        Some(ws("377|177777|37777777777|1777777777777777777777"))
    );

    // %d requires an explicit ASCII locale (Locale.ROOT / null / Locale.US / ...):
    // 2-arg String.format("%d", 42) refuses with Reason::Locale because Locale.getDefault()
    // may localize digits.
    let f_d42 = h.s("%d");
    let a_d42 = obj_arr!(h, [h.v(&box_value(BoxKind::Int, 42))]);
    assert_eq!(
        why!(h, S, "format", FMT2, [f_d42.clone(), a_d42.clone()]),
        Reason::Locale
    );
    assert_eq!(
        ok!(
            h,
            S,
            "format",
            FMT3,
            [loc_root.clone(), f_d42.clone(), a_d42.clone()]
        ),
        Some(ws("42"))
    );
    assert_eq!(
        ok!(h, S, "format", FMT3, [EvalValue::Null, f_d42, a_d42]),
        Some(ws("42"))
    );

    // %d flags, zero-pad, sign flags, Long.MIN_VALUE under Locale.ROOT, and null on numeric conversions.
    let f_num = h.s("%d|%+05d|% 05d|%05d|%-5d|%d");
    let a_num = obj_arr!(
        h,
        [
            h.v(&box_value(BoxKind::Byte, -1)),
            h.v(&box_value(BoxKind::Int, 42)),
            h.v(&box_value(BoxKind::Int, 42)),
            h.v(&box_value(BoxKind::Int, -42)),
            h.v(&box_value(BoxKind::Short, 7)),
            h.v(&box_value(BoxKind::Long, i64::MIN)),
        ]
    );
    assert_eq!(
        ok!(h, S, "format", FMT3, [loc_root, f_num, a_num]),
        Some(ws("-1|+0042| 0042|-0042|7    |-9223372036854775808"))
    );
    let f_alt = h.s("%#x|%#X|%#o|%#06x|%#04o|%#04o|%#-5x");
    let zero = h.v(&box_value(BoxKind::Int, 0));
    let one = h.v(&box_value(BoxKind::Int, 1));
    let a_alt = obj_arr!(
        h,
        [
            zero.clone(),
            zero.clone(),
            zero.clone(),
            one.clone(),
            zero,
            one.clone(),
            one,
        ]
    );
    assert_eq!(
        ok!(h, S, "format", FMT2, [f_alt, a_alt]),
        Some(ws("0x0|0X0|00|0x0001|0000|0001|0x1  "))
    );
    let f_num_null = h.s("%05d|%#05x|%6X|%6o");
    let a_num_null = obj_arr!(
        h,
        [
            EvalValue::Null,
            EvalValue::Null,
            EvalValue::Null,
            EvalValue::Null,
        ]
    );
    assert_eq!(
        ok!(h, S, "format", FMT2, [f_num_null, a_num_null]),
        Some(ws(" null| null|  NULL|  null"))
    );

    // %b / %B, %c / %C, %h / %H, %%, %n.
    let f_misc = h.s("%b|%B|%b|%b|%c|%c|%c|%C|%h|%H|%h|%%|%-3%|%n");
    let a_misc = obj_arr!(
        h,
        [
            EvalValue::Null,
            h.v(&box_value(BoxKind::Boolean, 0)),
            h.v(&box_value(BoxKind::Boolean, 1)),
            h.s("false"),
            h.v(&box_value(BoxKind::Byte, 65)),
            h.v(&box_value(BoxKind::Int, 0x1F600)),
            EvalValue::Null,
            h.v(&box_value(BoxKind::Char, i64::from(b'z'))),
            h.s("hello"),
            neg_i,
            EvalValue::Null,
        ]
    );
    assert_eq!(
        ok!(h, S, "format", FMT2, [f_misc, a_misc]),
        Some(ws(
            "false|FALSE|true|true|A|\u{1F600}|null|Z|5e918d2|FFFFFFFF|null|%|%  |\n"
        ))
    );

    // Positional %2$s%1$s, mixed sequential, and relative %<s indexing.
    let f_pos = h.s("%2$s%1$s|%2$s%<s%s%<s|%s%%%<s");
    let a_pos = obj_arr!(h, [h.s("A"), h.s("B")]);
    assert_eq!(
        ok!(h, S, "format", FMT2, [f_pos, a_pos]),
        Some(ws("BA|BBAA|B%B"))
    );

    // Null varargs Object[] formats every specifier as null (and %b as false).
    let f_null_arr = h.s("%s|%5$d|%b|%%");
    assert_eq!(
        ok!(h, S, "format", FMT2, [f_null_arr, EvalValue::Null]),
        Some(ws("null|null|false|%"))
    );

    // Other locales: locale-independent conversions fold; %d needs ASCII digits, %S('i') an
    // English case mapping.
    let tr = EvalValue::Ref(
        h.heap
            .alloc(crate::value::Obj::Locale(std::rc::Rc::from("tr_TR")))
            .unwrap(),
    );
    let f_indep = h.s("%s-%02x-%b-%%");
    let a_indep = obj_arr!(
        h,
        [
            h.s("ok"),
            h.v(&box_value(BoxKind::Byte, -1)),
            EvalValue::Null,
        ]
    );
    assert_eq!(
        ok!(h, S, "format", FMT3, [tr.clone(), f_indep, a_indep]),
        Some(ws("ok-ff-false-%"))
    );
    let f_dec = h.s("%d");
    let a_dec = obj_arr!(h, [h.v(&box_value(BoxKind::Int, 42))]);
    assert_eq!(
        ok!(
            h,
            S,
            "format",
            FMT3,
            [tr.clone(), f_dec.clone(), a_dec.clone()]
        ),
        Some(ws("42"))
    );
    let ar = EvalValue::Ref(
        h.heap
            .alloc(crate::value::Obj::Locale(std::rc::Rc::from("ar_EG")))
            .unwrap(),
    );
    assert_eq!(
        why!(h, S, "format", FMT3, [ar, f_dec, a_dec]),
        Reason::Locale
    );
    assert_eq!(
        why!(h, S, "format", FMT3, [tr, f_upper, hi]),
        Reason::Locale
    );
}

/// The expected texts are those of `String.format(Locale.US, ...)` on a Java 25 VM.
#[test]
fn format_float_rounds_the_shortest_digits_half_up() {
    for (v, prec, want) in [
        (0.0, 0, "0"),
        (0.0, 2, "0.00"),
        (1.005, 2, "1.01"),
        (0.5, 0, "1"),
        (2.5, 0, "3"),
        (0.05, 1, "0.1"),
        (0.05, 0, "0"),
        (0.049, 1, "0.0"),
        (9.995, 2, "10.00"),
        (99.95, 1, "100.0"),
        (5e-7, 6, "0.000001"),
        (4.9e-7, 6, "0.000000"),
        (123_456_789.125, 2, "123456789.13"),
        (8.41e21, 1, "8410000000000000000000.0"),
        (f64::from(0.1_f32), 6, "0.100000"),
    ] {
        let got = super::strings::fixed_half_up(v, prec);
        assert_eq!(got.as_deref(), Some(want), "{v} {prec}");
    }
}

#[test]
fn string_format_refusals_and_bounds() {
    const FMT2: &str = "(Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;";
    const FMT3: &str =
        "(Ljava/util/Locale;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;";
    let mut h = TestHost::new();
    let one = obj_arr!(h, [h.v(&box_value(BoxKind::Int, 42))]);
    let s_arg = obj_arr!(h, [h.s("x")]);

    // Unsupported / locale-dependent conversions and flags -> Reason::Unmodelled.
    for spec in [
        "%f", "%.2f", "%e", "%E", "%g", "%G", "%a", "%A", "%tY", "%TH",
    ] {
        let f = h.s(spec);
        assert_eq!(
            why!(h, S, "format", FMT2, [f, one.clone()]),
            Reason::Unmodelled,
            "{spec}"
        );
    }
    for spec in ["%,d", "%(d", "%(x", "%(o"] {
        let f = h.s(spec);
        assert_eq!(
            why!(h, S, "format", FMT2, [f, one.clone()]),
            Reason::Unmodelled,
            "{spec}"
        );
    }
    // Non-ASCII uppercase in %S / %C refuses even with Locale.US.
    let loc_us = h
        .call("Ljava/util/Locale;", "US", "Ljava/util/Locale;", &[])
        .unwrap()
        .unwrap();
    let f_s_up = h.s("%S");
    let non_ascii = obj_arr!(h, [h.s("caf\u{00e9}")]);
    assert_eq!(
        why!(h, S, "format", FMT3, [loc_us.clone(), f_s_up, non_ascii]),
        Reason::Locale
    );
    let f_c_up = h.s("%C");
    let non_ascii_c = obj_arr!(h, [h.v(&box_value(BoxKind::Int, 0x00E9))]);
    assert_eq!(
        why!(h, S, "format", FMT3, [loc_us, f_c_up, non_ascii_c]),
        Reason::Locale
    );

    // BigInteger recipe refuses cleanly with Reason::Unmodelled.
    let bi = EvalValue::Ref(
        h.heap
            .alloc(crate::value::Obj::Recipe {
                ty: std::rc::Rc::from("Ljava/math/BigInteger;"),
                build: Vec::new(),
            })
            .unwrap(),
    );
    let f_d = h.s("%d");
    let bi_args = obj_arr!(h, [bi]);
    assert_eq!(
        why!(h, S, "format", FMT2, [f_d, bi_args]),
        Reason::Unmodelled
    );

    // Syntax errors, missing arguments, bad flags, bad code points -> Reason::Throws.
    for bad in [
        "abc%", "%q", "%.s", "%0$s", "%<s", "%2$s", "%--5s", "%-05d", "%+ 5d", "%0d", "%-s",
        "%.2d", "%5n", "%-n", "%#d", "%#s", "%+x", "% x", "%,x",
    ] {
        let f = h.s(bad);
        assert_eq!(
            why!(h, S, "format", FMT2, [f, one.clone()]),
            Reason::Throws,
            "{bad}"
        );
    }
    // Null format throws NPE.
    assert_eq!(
        why!(h, S, "format", FMT2, [EvalValue::Null, s_arg.clone()]),
        Reason::Throws
    );
    // Invalid code points for %c throw.
    for bad_cp in [
        box_value(BoxKind::Byte, -1),
        box_value(BoxKind::Short, -1),
        box_value(BoxKind::Int, -1),
        box_value(BoxKind::Int, 0x11_0000),
        box_value(BoxKind::Long, 65),
    ] {
        let f = h.s("%c");
        let a = obj_arr!(h, [h.v(&bad_cp)]);
        assert_eq!(why!(h, S, "format", FMT2, [f, a]), Reason::Throws);
    }

    // Width cap: 4096 folds, 4097 and 999999999 refuse with Reason::Size without OOM.
    let f_huge = h.s("%999999999s");
    assert_eq!(
        why!(h, S, "format", FMT2, [f_huge, s_arg.clone()]),
        Reason::Size
    );
    let f_over = h.s("%4097s");
    assert_eq!(
        why!(h, S, "format", FMT2, [f_over, s_arg.clone()]),
        Reason::Size
    );
    let f_max = h.s("%4096s");
    let got = ok!(h, S, "format", FMT2, [f_max, s_arg]);
    assert_eq!(got, Some(ws(&format!("{:>4096}", "x"))));

    // Tight fuel budget refuses rather than doing unbounded work.
    let mut tight = TestHost::new();
    tight.fuel = dexrs_ir::Fuel::new(100);
    let f_big = tight.s("%4096s");
    let a_big = obj_arr!(tight, [tight.s("x")]);
    assert_eq!(
        why!(tight, S, "format", FMT2, [f_big, a_big]),
        Reason::Budget
    );

    // %s / %S (even without '#') refuse Scratch, Recipe, and Remote because they may implement
    // java.util.Formattable.
    let scratch = EvalValue::Ref(
        h.heap
            .alloc(crate::value::Obj::Scratch(crate::value::ScratchObj {
                class: std::rc::Rc::from("Lcom/example/MyFormattable;"),
                fields: std::collections::BTreeMap::new(),
            }))
            .unwrap(),
    );
    let recipe = EvalValue::Ref(
        h.heap
            .alloc(crate::value::Obj::Recipe {
                ty: std::rc::Rc::from("Ljava/lang/Object;"),
                build: Vec::new(),
            })
            .unwrap(),
    );
    let remote = EvalValue::Ref(
        h.heap
            .alloc(crate::value::Obj::Remote {
                handle: 1,
                class: "Ljava/lang/Object;".into(),
            })
            .unwrap(),
    );
    for obj in [&scratch, &recipe, &remote] {
        for spec in ["%s", "%S", "%#s", "%#S"] {
            let f = h.s(spec);
            let a = obj_arr!(h, [obj.clone()]);
            assert_eq!(
                why!(h, S, "format", FMT2, [f, a]),
                Reason::Unmodelled,
                "{spec} on {obj:?}"
            );
        }
    }

    // %b / %B refuse Remote and Recipe (could be Boolean.FALSE at runtime) with Reason::Unmodelled,
    // while Scratch (cannot subclass final Boolean) still folds to "true"/"TRUE".
    for obj in [&recipe, &remote] {
        for spec in ["%b", "%B"] {
            let f = h.s(spec);
            let a = obj_arr!(h, [obj.clone()]);
            assert_eq!(
                why!(h, S, "format", FMT2, [f, a]),
                Reason::Unmodelled,
                "{spec} on {obj:?}"
            );
        }
    }
    let f_b_scratch = h.s("%b|%B");
    let a_b_scratch = obj_arr!(h, [scratch.clone(), scratch]);
    assert_eq!(
        ok!(h, S, "format", FMT2, [f_b_scratch, a_b_scratch]),
        Some(ws("true|TRUE"))
    );

    // Fuel charging on varargs elements: repeated %h and %s on a long String charge content_len.
    let mut fh = TestHost::new();
    let long_s = fh.v(&WireValue::String(vec![u16::from(b'a'); 10_000].into()));
    let long_arr = obj_arr!(fh, [long_s]);
    let f_rep_h = fh.s("%1$h%1$h%1$h%1$h%1$h");
    fh.fuel = dexrs_ir::Fuel::new(u64::MAX / 2);
    fh.call(S, "format", FMT2, &[f_rep_h.clone(), long_arr.clone()])
        .unwrap();
    let used_h = u64::MAX / 2 - fh.fuel.remaining();
    assert!(
        used_h >= 50_000,
        "expected >= 50_000 fuel for 5x %h on 10k string, got {used_h}"
    );
    fh.fuel = dexrs_ir::Fuel::new(15_000);
    assert_eq!(
        why!(fh, S, "format", FMT2, [f_rep_h, long_arr.clone()]),
        Reason::Budget
    );
    let f_trunc_s = fh.s("%.1s");
    fh.fuel = dexrs_ir::Fuel::new(5_000);
    assert_eq!(
        why!(fh, S, "format", FMT2, [f_trunc_s, long_arr]),
        Reason::Budget
    );

    // Builder with .precision slices directly without cloning the whole multi-megabyte buffer:
    // even under a tight fuel budget smaller than the builder length, %.3s / %.3S fold cleanly
    // (and characters beyond the precision, like 'i', are never inspected), whereas %s without
    // precision refuses with Reason::Budget before copying.
    let mut bh = TestHost::new();
    let mut big_text = String::with_capacity(50_000);
    big_text.push_str("abc");
    for _ in 0..49_997 {
        big_text.push('i');
    }
    let big_sb = builder(&mut bh, &big_text);
    let big_sb_arr = obj_arr!(bh, [big_sb.clone()]);
    let f_sb_prec = bh.s("%.3s|%-5.3S");
    let big_sb_arr2 = obj_arr!(bh, [big_sb.clone(), big_sb]);
    bh.fuel = dexrs_ir::Fuel::new(500);
    assert_eq!(
        ok!(bh, S, "format", FMT2, [f_sb_prec, big_sb_arr2]),
        Some(ws("abc|ABC  "))
    );
    let f_sb_full = bh.s("%s");
    bh.fuel = dexrs_ir::Fuel::new(500);
    assert_eq!(
        why!(bh, S, "format", FMT2, [f_sb_full, big_sb_arr]),
        Reason::Budget
    );
}
