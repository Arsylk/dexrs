//! The source map of a printed unit (`docs/DECOMPILE.md` §7, "Source map").
//!
//! Every printed declaration and every expression with provenance has a span: a
//! half-open range `[start, end)` of UTF-16 code units from the start of the file, the
//! unit javac's diagnostic positions count in, and an id. Spans nest properly: two spans
//! are disjoint or one contains the other. A hidden member is recorded with the member
//! that absorbed it.
//!
//! # The `.java.map` format
//!
//! Text, UTF-8, one record per line, fields separated by one space, numbers in decimal:
//!
//! ```text
//! dexrs-java-map 1
//! class <start> <end> <ClassId>
//! field <start> <end> <FieldId>
//! method <start> <end> <MethodId>
//! expr <start> <end> <MethodId> <CodeUnit>
//! synthesised <kind> <start> <end> <id>
//! absorbed <kind> <id> <kind> <id>
//! ```
//!
//! The first line is the header with the format version. Span lines (`class`, `field`,
//! `method`, `expr`) follow, sorted by start, then by end descending (an enclosing span
//! before the spans it contains), then in the order of the four kinds above, then by id.
//! An `expr` line names its provenance: the method and the code unit of the instruction.
//! `synthesised` lines follow the spans, in the same order: each repeats the span line of
//! a member dex-rs synthesised, which the input does not have (the private constructor of
//! a class R8 left without one, `docs/DECOMPILE.md` §9, whose span carries its class's
//! id), after the word `synthesised`; its kind is `class`, `field` or `method`. A map
//! without such a member has none. `absorbed` lines come last, sorted: the kind (`class`,
//! `field`, `method`) and id of a hidden member, then the kind and id of the member that
//! absorbed it; a diagnostic attributed to the hidden member belongs to the absorbing
//! one. A hidden member is absorbed by one member: [`SourceMap::parse`] rejects a second
//! `absorbed` line for it, and puts what it reads in the canonical order.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use dexrs_model::{ClassId, CodeUnit, FieldId, MethodId};

use crate::error::{Error, Result};
use crate::expr::Provenance;
use crate::unit::MemberKey;

/// What a span belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpanId {
    /// A class declaration.
    Class(ClassId),
    /// A field declaration.
    Field(FieldId),
    /// A method declaration.
    Method(MethodId),
    /// An expression with this provenance.
    Expr(Provenance),
}

impl SpanId {
    /// The method the span carries: a method declaration's, or an expression's provenance
    /// method.
    #[must_use]
    pub const fn method(self) -> Option<MethodId> {
        match self {
            Self::Method(m) => Some(m),
            Self::Expr(p) => Some(p.method),
            Self::Class(_) | Self::Field(_) => None,
        }
    }

    const fn order(self) -> u8 {
        match self {
            Self::Class(_) => 0,
            Self::Field(_) => 1,
            Self::Method(_) => 2,
            Self::Expr(_) => 3,
        }
    }
}

/// One span of the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SourceSpan {
    /// The first UTF-16 code unit.
    pub start: u32,
    /// One past the last UTF-16 code unit.
    pub end: u32,
    /// What it belongs to.
    pub id: SpanId,
}

impl SourceSpan {
    /// Whether `pos` lies in the span.
    #[must_use]
    pub const fn contains(&self, pos: u32) -> bool {
        self.start <= pos && pos < self.end
    }
}

/// The source map of one printed unit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceMap {
    /// The spans, in the canonical order (see the module documentation).
    pub spans: Vec<SourceSpan>,
    /// Hidden members and the members that absorbed them, sorted.
    pub absorbed: Vec<(MemberKey, MemberKey)>,
    /// The spans of the members dex-rs synthesised (`synthesised` lines), each also one of
    /// [`spans`](Self::spans), in the canonical order; never an expression's.
    pub synthesised: Vec<SourceSpan>,
}

/// The longest chain of absorptions followed by [`SourceMap::attribute`].
const MAX_ABSORPTION_CHAIN: usize = 64;

impl SourceMap {
    /// Puts spans, synthesised marks and absorptions in the canonical order and removes
    /// duplicates.
    pub fn normalize(&mut self) {
        for spans in [&mut self.spans, &mut self.synthesised] {
            spans.sort_by(|a, b| {
                a.start
                    .cmp(&b.start)
                    .then(b.end.cmp(&a.end))
                    .then(a.id.order().cmp(&b.id.order()))
                    .then(a.id.cmp(&b.id))
            });
            spans.dedup();
        }
        self.absorbed.sort_unstable();
        self.absorbed.dedup();
    }

    /// Whether `span` is the span of a member dex-rs synthesised (`synthesised` lines).
    #[must_use]
    pub fn is_synthesised(&self, span: &SourceSpan) -> bool {
        self.synthesised.contains(span)
    }

    /// The innermost span containing `pos` whose id satisfies `keep`.
    #[must_use]
    pub fn innermost(&self, pos: u32, keep: impl Fn(SpanId) -> bool) -> Option<&SourceSpan> {
        self.spans
            .iter()
            .filter(|s| s.contains(pos) && keep(s.id))
            .min_by_key(|s| s.end.saturating_sub(s.start))
    }

    /// The member a diagnostic at `pos` belongs to: the method of the innermost span
    /// containing it that carries a method, followed through absorption to the printed
    /// member that absorbed it; else the innermost field or class declaration.
    #[must_use]
    pub fn attribute(&self, pos: u32) -> Option<MemberKey> {
        let key = match self.innermost(pos, |id| id.method().is_some()) {
            Some(s) => MemberKey::Method(s.id.method()?),
            None => match self.innermost(pos, |_| true)?.id {
                SpanId::Class(c) => MemberKey::Class(c),
                SpanId::Field(f) => MemberKey::Field(f),
                SpanId::Method(m) | SpanId::Expr(Provenance { method: m, .. }) => {
                    MemberKey::Method(m)
                }
            },
        };
        Some(self.absorber(key))
    }

    /// The printed member that absorbed `key`, following absorptions; `key` itself when it
    /// was not absorbed. It does not depend on the order of `absorbed` (the fields are
    /// public); with several records for one hidden member, the first counts.
    #[must_use]
    pub fn absorber(&self, mut key: MemberKey) -> MemberKey {
        for _ in 0..MAX_ABSORPTION_CHAIN {
            match self.absorbed.iter().find(|(h, _)| *h == key) {
                Some((_, by)) if *by != key => key = *by,
                _ => break,
            }
        }
        key
    }

    /// The spans of `id`.
    pub fn spans_of(&self, id: SpanId) -> impl Iterator<Item = &SourceSpan> {
        self.spans.iter().filter(move |s| s.id == id)
    }

    /// The map in the `.java.map` format.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = String::from("dexrs-java-map 1\n");
        for s in &self.spans {
            // Writing to a String cannot fail.
            let _ = match s.id {
                SpanId::Class(c) => writeln!(out, "class {} {} {}", s.start, s.end, c.0),
                SpanId::Field(f) => writeln!(out, "field {} {} {}", s.start, s.end, f.0),
                SpanId::Method(m) => writeln!(out, "method {} {} {}", s.start, s.end, m.0),
                SpanId::Expr(p) => {
                    writeln!(out, "expr {} {} {} {}", s.start, s.end, p.method.0, p.at.0)
                }
            };
        }
        for s in &self.synthesised {
            // An expression is never synthesised (the parser makes none).
            let (kind, id) = match s.id {
                SpanId::Class(c) => ("class", c.0),
                SpanId::Field(f) => ("field", f.0),
                SpanId::Method(m) => ("method", m.0),
                SpanId::Expr(_) => continue,
            };
            let _ = writeln!(out, "synthesised {kind} {} {} {id}", s.start, s.end);
        }
        for (hidden, by) in &self.absorbed {
            let (hk, hi) = key_parts(*hidden);
            let (bk, bi) = key_parts(*by);
            let _ = writeln!(out, "absorbed {hk} {hi} {bk} {bi}");
        }
        out
    }

    /// Reads a map in the `.java.map` format and puts it in the canonical order. A hidden
    /// member absorbed twice is an error.
    pub fn parse(text: &str) -> Result<Self> {
        let mut lines = text.lines().enumerate();
        match lines.next() {
            Some((_, "dexrs-java-map 1")) => {}
            _ => return Err(map_error(1, "missing header `dexrs-java-map 1`")),
        }
        let mut map = Self::default();
        let mut absorbed: BTreeMap<MemberKey, MemberKey> = BTreeMap::new();
        for (i, line) in lines {
            let n = i + 1;
            if line.is_empty() {
                continue;
            }
            let fields: Vec<&str> = line.split(' ').collect();
            match fields.as_slice() {
                [kind @ ("class" | "field" | "method"), start, end, id] => {
                    let (start, end, id) = (num(n, start)?, num(n, end)?, num(n, id)?);
                    let id = match *kind {
                        "class" => SpanId::Class(ClassId(id)),
                        "field" => SpanId::Field(FieldId(id)),
                        _ => SpanId::Method(MethodId(id)),
                    };
                    map.spans.push(span(n, start, end, id)?);
                }
                ["expr", start, end, method, at] => {
                    let prov = Provenance {
                        method: MethodId(num(n, method)?),
                        at: CodeUnit(num(n, at)?),
                    };
                    map.spans
                        .push(span(n, num(n, start)?, num(n, end)?, SpanId::Expr(prov))?);
                }
                [
                    "synthesised",
                    kind @ ("class" | "field" | "method"),
                    start,
                    end,
                    id,
                ] => {
                    let (start, end) = (num(n, start)?, num(n, end)?);
                    let id = match key(n, kind, id)? {
                        MemberKey::Class(c) => SpanId::Class(c),
                        MemberKey::Field(f) => SpanId::Field(f),
                        MemberKey::Method(m) => SpanId::Method(m),
                    };
                    map.synthesised.push(span(n, start, end, id)?);
                }
                ["absorbed", hk, hi, bk, bi] => {
                    let hidden = key(n, hk, hi)?;
                    let by = key(n, bk, bi)?;
                    if absorbed.insert(hidden, by).is_some() {
                        return Err(map_error(n, "member absorbed twice"));
                    }
                }
                _ => return Err(map_error(n, "unrecognised record")),
            }
        }
        map.absorbed = absorbed.into_iter().collect();
        map.normalize();
        Ok(map)
    }
}

const fn key_parts(k: MemberKey) -> (&'static str, u32) {
    match k {
        MemberKey::Class(c) => ("class", c.0),
        MemberKey::Field(f) => ("field", f.0),
        MemberKey::Method(m) => ("method", m.0),
    }
}

fn map_error(line: usize, message: &str) -> Error {
    Error::SourceMap {
        line,
        message: message.into(),
    }
}

fn num(line: usize, s: &str) -> Result<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(map_error(line, "expected a decimal number"));
    }
    s.parse::<u32>()
        .map_err(|_| map_error(line, "number out of range"))
}

fn span(line: usize, start: u32, end: u32, id: SpanId) -> Result<SourceSpan> {
    if start > end {
        return Err(map_error(line, "span ends before it starts"));
    }
    Ok(SourceSpan { start, end, id })
}

fn key(line: usize, kind: &str, id: &str) -> Result<MemberKey> {
    let id = num(line, id)?;
    match kind {
        "class" => Ok(MemberKey::Class(ClassId(id))),
        "field" => Ok(MemberKey::Field(FieldId(id))),
        "method" => Ok(MemberKey::Method(MethodId(id))),
        _ => Err(map_error(line, "unknown member kind")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> SourceMap {
        let p = Provenance {
            method: MethodId(7),
            at: CodeUnit(4),
        };
        let lambda = Provenance {
            method: MethodId(9),
            at: CodeUnit(0),
        };
        let mut m = SourceMap {
            spans: vec![
                SourceSpan {
                    start: 30,
                    end: 40,
                    id: SpanId::Expr(lambda),
                },
                SourceSpan {
                    start: 0,
                    end: 100,
                    id: SpanId::Class(ClassId(1)),
                },
                SourceSpan {
                    start: 20,
                    end: 25,
                    id: SpanId::Expr(p),
                },
                SourceSpan {
                    start: 10,
                    end: 90,
                    id: SpanId::Method(MethodId(7)),
                },
                SourceSpan {
                    start: 92,
                    end: 99,
                    id: SpanId::Field(FieldId(3)),
                },
            ],
            absorbed: vec![(
                MemberKey::Method(MethodId(9)),
                MemberKey::Method(MethodId(7)),
            )],
            synthesised: Vec::new(),
        };
        m.normalize();
        m
    }

    #[test]
    fn canonical_order_and_text_round_trip() {
        let m = sample();
        let text = m.to_text();
        assert_eq!(
            text,
            "dexrs-java-map 1\n\
             class 0 100 1\n\
             method 10 90 7\n\
             expr 20 25 7 4\n\
             expr 30 40 9 0\n\
             field 92 99 3\n\
             absorbed method 9 method 7\n"
        );
        assert_eq!(SourceMap::parse(&text), Ok(m));
    }

    #[test]
    fn a_synthesised_member_is_marked_after_the_spans() {
        // The private constructor of class 1, synthesised (`docs/DECOMPILE.md` §9), between
        // its method and its field: its span carries the class's id.
        let ctor = SourceSpan {
            start: 90,
            end: 92,
            id: SpanId::Class(ClassId(1)),
        };
        let mut m = sample();
        m.spans.push(ctor);
        m.synthesised.push(ctor);
        m.normalize();
        let text = m.to_text();
        assert_eq!(
            text,
            "dexrs-java-map 1\n\
             class 0 100 1\n\
             method 10 90 7\n\
             expr 20 25 7 4\n\
             expr 30 40 9 0\n\
             class 90 92 1\n\
             field 92 99 3\n\
             synthesised class 90 92 1\n\
             absorbed method 9 method 7\n"
        );
        let parsed = SourceMap::parse(&text).unwrap();
        assert_eq!(parsed, m);
        assert!(parsed.is_synthesised(&ctor));
        assert!(!parsed.is_synthesised(&parsed.spans[0]));
        // A diagnostic inside it is the class's.
        assert_eq!(parsed.attribute(91), Some(MemberKey::Class(ClassId(1))));
        // An unmarked map writes no such line.
        assert!(!sample().to_text().contains("synthesised"));
        assert!(SourceMap::parse("dexrs-java-map 1\nsynthesised expr 1 2 3\n").is_err());
        assert!(SourceMap::parse("dexrs-java-map 1\nsynthesised class 5 2 1\n").is_err());
    }

    #[test]
    fn attribution_takes_the_innermost_method_through_absorption() {
        let m = sample();
        assert_eq!(m.attribute(21), Some(MemberKey::Method(MethodId(7))));
        assert_eq!(m.attribute(35), Some(MemberKey::Method(MethodId(7))));
        assert_eq!(m.attribute(95), Some(MemberKey::Field(FieldId(3))));
        assert_eq!(m.attribute(5), Some(MemberKey::Class(ClassId(1))));
        assert_eq!(m.attribute(100), None);
    }

    #[test]
    fn absorption_cycles_terminate() {
        let mut m = sample();
        m.absorbed = vec![
            (
                MemberKey::Method(MethodId(1)),
                MemberKey::Method(MethodId(2)),
            ),
            (
                MemberKey::Method(MethodId(2)),
                MemberKey::Method(MethodId(1)),
            ),
        ];
        let _ = m.absorber(MemberKey::Method(MethodId(1)));
    }

    #[test]
    fn parsing_orders_absorptions_and_rejects_a_second_absorber() {
        // Out of order: attribution must still follow the absorption.
        let m = SourceMap::parse(
            "dexrs-java-map 1\nmethod 0 100 5\nabsorbed method 9 method 5\nabsorbed method 3 method 5\n",
        )
        .unwrap();
        assert_eq!(
            m.absorber(MemberKey::Method(MethodId(9))),
            MemberKey::Method(MethodId(5))
        );
        assert_eq!(
            m.absorber(MemberKey::Method(MethodId(3))),
            MemberKey::Method(MethodId(5))
        );
        assert_eq!(
            m.absorbed,
            vec![
                (
                    MemberKey::Method(MethodId(3)),
                    MemberKey::Method(MethodId(5))
                ),
                (
                    MemberKey::Method(MethodId(9)),
                    MemberKey::Method(MethodId(5))
                ),
            ]
        );
        let e = SourceMap::parse(
            "dexrs-java-map 1\nabsorbed method 3 method 5\nabsorbed method 3 method 7\n",
        )
        .unwrap_err();
        assert_eq!(
            e,
            Error::SourceMap {
                line: 3,
                message: "member absorbed twice".into()
            }
        );
        // A hand-built map in any order attributes through absorption as well.
        let mut m = sample();
        m.absorbed = vec![
            (
                MemberKey::Method(MethodId(30)),
                MemberKey::Method(MethodId(7)),
            ),
            (
                MemberKey::Method(MethodId(9)),
                MemberKey::Method(MethodId(30)),
            ),
        ];
        assert_eq!(m.attribute(35), Some(MemberKey::Method(MethodId(7))));
    }

    #[test]
    fn malformed_maps_are_errors_with_lines() {
        assert!(SourceMap::parse("").is_err());
        let e = SourceMap::parse("dexrs-java-map 1\nclass 1 2\n").unwrap_err();
        assert_eq!(
            e,
            Error::SourceMap {
                line: 2,
                message: "unrecognised record".into()
            }
        );
        assert!(SourceMap::parse("dexrs-java-map 1\nclass 5 2 1\n").is_err());
        assert!(SourceMap::parse("dexrs-java-map 1\nclass -1 2 1\n").is_err());
        assert!(SourceMap::parse("dexrs-java-map 1\nclass 1 99999999999 1\n").is_err());
        assert!(SourceMap::parse("dexrs-java-map 1\nabsorbed thing 1 method 2\n").is_err());
    }
}
