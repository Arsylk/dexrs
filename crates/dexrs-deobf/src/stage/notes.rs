//! The method comment (`docs/DEOBF.md` §12.2): one line `dex-rs deobf: <n> folds; strings:
//! "..", ".."` listing the folded strings in record order (each truncated to 80 code units
//! with `..`, at most 20), a folded `byte[]` of well-formed UTF-8 as `bytes as UTF-8: ".."`,
//! then one line per assumption the method relies on and one per pipeline note (never
//! truncated).
//!
//! The lines are the comment's text: the printer writes them in one block comment and applies
//! the comment rule of `docs/DECOMPILE.md` §7 (backslashes doubled, `*/` broken, newlines as
//! `\n`). A code unit that is not a character (a lone surrogate) is written `\uXXXX` here.

use std::fmt::Write as _;

use dexrs_plugin::{FoldKind, FoldRoot, MethodDeobf, WireArray, WireValue};

use crate::options::DeobfOptions;

/// The most code units of one listed string.
const MAX_UNITS: usize = 80;

/// The most strings one comment lists.
const MAX_STRINGS: usize = 20;

/// The comment lines of a cleaned method's record, nothing when `comments` is off or the
/// record holds no string, no UTF-8 `byte[]`, no assumption and no pipeline note (a method
/// whose folds are all numeric gets none, as in the plugin).
#[must_use]
pub fn method_notes(record: &MethodDeobf, opts: &DeobfOptions) -> Vec<Box<str>> {
    if !opts.comments {
        return Vec::new();
    }
    let folds = record
        .folds
        .iter()
        .filter(|f| f.kind != FoldKind::Removal)
        .count();
    let mut strings: Vec<String> = Vec::new();
    let mut assumptions: Vec<String> = Vec::new();
    for f in &record.folds {
        match &f.value {
            Some(WireValue::String(units)) => strings.push(quoted(units)),
            Some(WireValue::Array(WireArray::Byte(bytes))) => {
                let raw: Vec<u8> = bytes.iter().map(|&b| b as u8).collect();
                if let Ok(text) = std::str::from_utf8(&raw) {
                    let units: Vec<u16> = text.encode_utf16().collect();
                    strings.push(format!("bytes as UTF-8: {}", quoted(&units)));
                }
            }
            _ => {}
        }
        // A removal's assumption is its fold's, which names it.
        if let Some(a) = f
            .assumption
            .as_deref()
            .filter(|_| f.kind != FoldKind::Removal)
        {
            // A pipeline's replacement names the call it replaced (§12.2).
            let line = match (&f.kind, &f.root) {
                (
                    FoldKind::Pipeline,
                    FoldRoot::Call {
                        class,
                        name,
                        descriptor,
                        ..
                    },
                ) => format!("{a} replaced {}.{name}{descriptor}", raw_class(class)),
                (FoldKind::Pipeline, _) => format!("{a} replaced a call"),
                _ => a.to_owned(),
            };
            // A fold resting on several device ranges names each on its own line.
            for line in split_assumptions(&line) {
                if !assumptions.contains(&line) {
                    assumptions.push(line);
                }
            }
        }
    }
    if strings.is_empty() && assumptions.is_empty() && record.notes.is_empty() {
        return Vec::new();
    }
    let mut first = format!("dex-rs deobf: {folds} folds");
    if !strings.is_empty() {
        first.push_str("; strings: ");
        let listed: Vec<&str> = strings
            .iter()
            .take(MAX_STRINGS)
            .map(String::as_str)
            .collect();
        first.push_str(&listed.join(", "));
        if strings.len() > MAX_STRINGS {
            first.push_str(", ..");
        }
    }
    let mut out: Vec<Box<str>> = vec![first.into()];
    out.extend(assumptions.into_iter().map(String::into_boxed_str));
    out.extend(
        record
            .notes
            .iter()
            .map(|n| format!("{}: {}", n.pipeline, n.text).into_boxed_str()),
    );
    out
}

/// The lines of a record's assumption: one per device range of a joined `"; "` list
/// (`jdk::ranges::RangeSources::text`), the text itself otherwise.
fn split_assumptions(text: &str) -> Vec<String> {
    if !text.starts_with("assumes ") {
        return vec![text.to_owned()];
    }
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(k) = rest.find("; assumes ") {
        out.push(rest.get(..k).unwrap_or("").to_owned());
        rest = rest.get(k + 2..).unwrap_or("");
    }
    out.push(rest.to_owned());
    out
}

/// The raw class name of type descriptor `class`, as pipeline ids spell it (`La/b/C$D;` is
/// `a.b.C$D`).
fn raw_class(class: &str) -> String {
    class
        .strip_prefix('L')
        .and_then(|c| c.strip_suffix(';'))
        .map_or_else(|| class.to_owned(), |c| c.replace('/', "."))
}

/// `units` in quotes, truncated to [`MAX_UNITS`] code units with `..`; a lone surrogate as
/// `\uXXXX`.
fn quoted(units: &[u16]) -> String {
    let cut = units.len() > MAX_UNITS;
    let shown = units.get(..MAX_UNITS.min(units.len())).unwrap_or(units);
    let mut s = String::with_capacity(shown.len() + 4);
    s.push('"');
    for c in char::decode_utf16(shown.iter().copied()) {
        match c {
            Ok(c) => s.push(c),
            Err(e) => {
                let _ = write!(s, "\\u{:04x}", e.unpaired_surrogate());
            }
        }
    }
    if cut {
        s.push_str("..");
    }
    s.push('"');
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_model::CodeUnit;
    use dexrs_plugin::{FoldRecord, FoldRoot, PipelineNote};

    fn fold(value: WireValue, kind: FoldKind) -> FoldRecord {
        FoldRecord {
            at: CodeUnit(0),
            kind,
            value: Some(value),
            root: FoldRoot::Other,
            assumption: None,
        }
    }

    #[test]
    fn strings_bytes_assumptions_and_notes_are_listed() {
        let mut r = MethodDeobf::default();
        r.folds.push(fold(WireValue::Int(7), FoldKind::Constant));
        assert!(
            method_notes(&r, &DeobfOptions::default()).is_empty(),
            "numeric folds only"
        );
        r.folds
            .push(fold(WireValue::string("hello"), FoldKind::HelperCall));
        r.folds.push(fold(
            WireValue::Array(WireArray::Byte(vec![0x63, 0x61, 0x66, -61, -87])),
            FoldKind::JdkCall,
        ));
        r.folds.push(fold(
            WireValue::String(vec![0x61, 0xd800].into()),
            FoldKind::JdkCall,
        ));
        r.folds
            .push(fold(WireValue::string(&"x".repeat(100)), FoldKind::JdkCall));
        let mut assumed = fold(WireValue::Int(0), FoldKind::Assumption);
        assumed.assumption = Some("assumes X in [0, 1]".into());
        r.folds.push(assumed);
        r.folds.push(FoldRecord {
            at: CodeUnit(2),
            kind: FoldKind::Removal,
            value: None,
            root: FoldRoot::Other,
            assumption: None,
        });
        r.notes.push(PipelineNote {
            at: CodeUnit(1),
            pipeline: "p".into(),
            text: "seen\nthere".into(),
        });
        let lines = method_notes(&r, &DeobfOptions::default());
        let x80 = "x".repeat(80);
        assert_eq!(
            lines,
            vec![
                format!(
                    "dex-rs deobf: 6 folds; strings: \"hello\", bytes as UTF-8: \"café\", \"a\\ud800\", \"{x80}..\""
                )
                .into_boxed_str(),
                "assumes X in [0, 1]".into(),
                "p: seen\nthere".into(),
            ]
        );
        let off = DeobfOptions {
            comments: false,
            ..DeobfOptions::default()
        };
        assert!(method_notes(&r, &off).is_empty());
    }

    #[test]
    fn at_most_twenty_strings_are_listed() {
        let mut r = MethodDeobf::default();
        for k in 0..25 {
            r.folds
                .push(fold(WireValue::string(&format!("s{k}")), FoldKind::JdkCall));
        }
        let lines = method_notes(&r, &DeobfOptions::default());
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("dex-rs deobf: 25 folds; strings: \"s0\", \"s1\""));
        assert!(lines[0].ends_with("\"s19\", .."), "{}", lines[0]);
    }
}
