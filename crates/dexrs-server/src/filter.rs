//! Linear-time Thompson NFA package regex filters, presets, and dense class bitsets.
//!
//! [`PackageRegex`] compiles a standard regular-expression subset into a bounded
//! Thompson NFA (maximum [`MAX_REGEX_BYTES`] bytes and [`MAX_NFA_STATES`] states) and
//! evaluates matches in guaranteed `O(|pattern| * |text|)` worst-case time with zero
//! backtracking and zero heap allocations per match.
//!
//! [`FilterConfig`] stores active built-in/saved presets, custom include/exclude rules,
//! and an MRU filter history (capped at [`MAX_FILTER_HISTORY`]) with JSON serialization
//! suitable for `.dexrs-project.json`.
//!
//! [`CompiledFilter`] resolves presets (including the dynamic `app_only` manifest preset)
//! and evaluates package visibility with predictable precedence:
//!
//! > A package is allowed iff `(effective_include.is_empty() || any_include_matches(pkg)) && !any_exclude_matches(pkg)`.
//!
//! [`AllowedClassBitSet`] caches per-package evaluation across thousands of classes in a
//! compact bitset with a zero-work fast path when unfiltered.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use dexrs_json::JsonValue;

/// Maximum permitted byte length of a single regex pattern.
pub const MAX_REGEX_BYTES: usize = 256;

/// Maximum permitted number of states in a compiled Thompson NFA.
pub const MAX_NFA_STATES: usize = 512;

/// Maximum permitted quantifier repetition count (`{n}`, `{n,}`, `{n,m}`).
pub const MAX_REPEAT: usize = 64;

/// Maximum permitted number of effective regex patterns in a filter configuration.
pub const MAX_PATTERNS: usize = 128;

/// Maximum permitted number of user-defined saved presets in a [`FilterConfig`].
pub const MAX_SAVED_PRESETS: usize = 64;

/// Maximum number of entries retained in [`FilterConfig::history`].
pub const MAX_FILTER_HISTORY: usize = 25;

/// Maximum parser recursion depth for nested parenthesized groups.
const MAX_GROUP_DEPTH: usize = 64;

/// Identifier of the special built-in preset that includes only the app's manifest package.
pub const APP_ONLY_PRESET_ID: &str = "app_only";

/// Errors returned while parsing, validating, or compiling package filters.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FilterError {
    /// A regex pattern exceeded [`MAX_REGEX_BYTES`].
    PatternTooLong {
        /// Actual byte length of the pattern.
        len: usize,
        /// Maximum permitted byte length.
        max: usize,
    },
    /// Compiling a regex pattern exceeded [`MAX_NFA_STATES`].
    TooManyStates {
        /// Maximum permitted NFA states.
        max: usize,
    },
    /// A `{n}` / `{n,m}` quantifier exceeded [`MAX_REPEAT`].
    RepeatTooLarge {
        /// Requested repetition bound.
        count: usize,
        /// Maximum permitted repetition bound.
        max: usize,
    },
    /// Syntax error in a regex pattern.
    InvalidRegex {
        /// The rejected pattern string.
        pattern: String,
        /// Human-readable reason.
        message: String,
    },
    /// The effective pattern count exceeded [`MAX_PATTERNS`].
    TooManyPatterns {
        /// Actual pattern count.
        count: usize,
        /// Maximum permitted pattern count.
        max: usize,
    },
    /// Referenced preset ID does not exist in [`BUILTIN_PRESETS`] or saved presets.
    UnknownPreset(String),
    /// Invalid JSON representation of a [`FilterConfig`].
    InvalidJson(String),
}

impl fmt::Display for FilterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PatternTooLong { len, max } => {
                write!(f, "regex pattern is {len} bytes (limit is {max} bytes)")
            }
            Self::TooManyStates { max } => {
                write!(f, "compiled regex exceeds state limit of {max} NFA states")
            }
            Self::RepeatTooLarge { count, max } => {
                write!(f, "regex repeat count {count} exceeds limit of {max}")
            }
            Self::InvalidRegex { pattern, message } => {
                write!(f, "invalid regex `{pattern}`: {message}")
            }
            Self::TooManyPatterns { count, max } => {
                write!(f, "filter has {count} patterns (limit is {max})")
            }
            Self::UnknownPreset(id) => write!(f, "unknown package filter preset `{id}`"),
            Self::InvalidJson(msg) => write!(f, "invalid filter config JSON: {msg}"),
        }
    }
}

impl std::error::Error for FilterError {}

// ---------------------------------------------------------------------------
// Thompson NFA Regex Engine
// ---------------------------------------------------------------------------

/// Shorthand character classes (`\d`, `\D`, `\w`, `\W`, `\s`, `\S`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShorthandClass {
    Digit,
    NotDigit,
    Word,
    NotWord,
    Space,
    NotSpace,
}

impl ShorthandClass {
    #[inline]
    fn matches(self, c: char) -> bool {
        match self {
            Self::Digit => c.is_ascii_digit(),
            Self::NotDigit => !c.is_ascii_digit(),
            Self::Word => c.is_ascii_alphanumeric() || c == '_',
            Self::NotWord => !(c.is_ascii_alphanumeric() || c == '_'),
            Self::Space => matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0B' | '\x0C'),
            Self::NotSpace => !matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0B' | '\x0C'),
        }
    }
}

/// Bracketed character class (`[abc]`, `[^0-9]`, `[a-z\d_]`).
#[derive(Clone, Debug, PartialEq, Eq)]
struct CharClass {
    negated: bool,
    ranges: Vec<(char, char)>,
    shorthands: Vec<ShorthandClass>,
}

impl CharClass {
    #[inline]
    fn matches(&self, c: char, case_insensitive: bool) -> bool {
        let hit = if case_insensitive {
            let cl = c.to_ascii_lowercase();
            let cu = c.to_ascii_uppercase();
            self.ranges.iter().any(|&(lo, hi)| {
                (lo..=hi).contains(&c) || (lo..=hi).contains(&cl) || (lo..=hi).contains(&cu)
            }) || self.shorthands.iter().any(|s| s.matches(c))
        } else {
            self.ranges.iter().any(|&(lo, hi)| (lo..=hi).contains(&c))
                || self.shorthands.iter().any(|s| s.matches(c))
        };
        if self.negated { !hit } else { hit }
    }
}

/// Predicate evaluated on a single Unicode scalar value (`char`).
#[derive(Clone, Debug, PartialEq, Eq)]
enum CharMatcher {
    Any,
    Literal(char),
    Shorthand(ShorthandClass),
    Class(CharClass),
}

impl CharMatcher {
    #[inline]
    fn matches(&self, c: char, case_insensitive: bool) -> bool {
        match self {
            Self::Any => true,
            Self::Literal(lit) => {
                if case_insensitive {
                    c.eq_ignore_ascii_case(lit) || (c.to_lowercase().eq(lit.to_lowercase()))
                } else {
                    c == *lit
                }
            }
            Self::Shorthand(s) => s.matches(c),
            Self::Class(cls) => cls.matches(c, case_insensitive),
        }
    }
}

/// Parsed regex AST node.
#[derive(Clone, Debug)]
enum Expr {
    Empty,
    AnchorStart,
    AnchorEnd,
    Match(CharMatcher),
    Concat(Vec<Self>),
    Alt(Vec<Self>),
    Repeat {
        inner: Box<Self>,
        min: usize,
        max: Option<usize>,
    },
}

/// Returns `true` when every matching path of `expr` is guaranteed to start with `^`.
fn is_start_anchored(expr: &Expr) -> bool {
    match expr {
        Expr::AnchorStart => true,
        Expr::Concat(parts) => parts.first().is_some_and(is_start_anchored),
        Expr::Alt(branches) => !branches.is_empty() && branches.iter().all(is_start_anchored),
        Expr::Repeat { inner, min, .. } => *min > 0 && is_start_anchored(inner),
        Expr::Empty | Expr::AnchorEnd | Expr::Match(_) => false,
    }
}

struct Parser<'a> {
    pattern: &'a str,
    chars: Vec<char>,
    pos: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn new(pattern: &'a str) -> Self {
        Self {
            pattern,
            chars: pattern.chars().collect(),
            pos: 0,
            depth: 0,
        }
    }

    fn err(&self, message: impl Into<String>) -> FilterError {
        FilterError::InvalidRegex {
            pattern: self.pattern.to_owned(),
            message: message.into(),
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.pos
            .checked_add(offset)
            .and_then(|i| self.chars.get(i).copied())
    }

    fn next_char(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += 1;
        Some(ch)
    }

    fn parse_all(&mut self) -> Result<Expr, FilterError> {
        let expr = self.parse_alt()?;
        if let Some(ch) = self.peek() {
            return Err(self.err(format!("unexpected `{ch}` at character {}", self.pos)));
        }
        Ok(expr)
    }

    fn parse_alt(&mut self) -> Result<Expr, FilterError> {
        let mut branches = vec![self.parse_concat()?];
        while self.peek() == Some('|') {
            self.pos += 1;
            branches.push(self.parse_concat()?);
        }
        if branches.len() == 1 {
            Ok(branches.into_iter().next().unwrap_or(Expr::Empty))
        } else {
            Ok(Expr::Alt(branches))
        }
    }

    fn parse_concat(&mut self) -> Result<Expr, FilterError> {
        let mut parts = Vec::new();
        while let Some(ch) = self.peek() {
            if ch == '|' || ch == ')' {
                break;
            }
            let piece = self.parse_piece()?;
            if !matches!(piece, Expr::Empty) {
                parts.push(piece);
            }
        }
        match parts.len() {
            0 => Ok(Expr::Empty),
            1 => Ok(parts.into_iter().next().unwrap_or(Expr::Empty)),
            _ => Ok(Expr::Concat(parts)),
        }
    }

    fn parse_piece(&mut self) -> Result<Expr, FilterError> {
        let atom = self.parse_atom()?;
        let is_anchor = matches!(atom, Expr::AnchorStart | Expr::AnchorEnd);

        let quant = match self.peek() {
            Some('*') => {
                self.pos += 1;
                Some((0usize, None))
            }
            Some('+') => {
                self.pos += 1;
                Some((1usize, None))
            }
            Some('?') => {
                self.pos += 1;
                Some((0usize, Some(1usize)))
            }
            Some('{') => Some(self.parse_repeat_bounds()?),
            _ => None,
        };

        if let Some((min, max)) = quant {
            if is_anchor {
                return Err(self.err("cannot quantify anchor"));
            }
            // Accept optional non-greedy `?` modifier (identical language for boolean matching).
            if self.peek() == Some('?') {
                self.pos += 1;
            }
            // Reject ungrouped chained quantifiers like `a**` or `a+*`.
            if matches!(self.peek(), Some('*' | '+' | '?' | '{')) {
                return Err(self.err("unexpected chained quantifier"));
            }
            Ok(Expr::Repeat {
                inner: Box::new(atom),
                min,
                max,
            })
        } else {
            Ok(atom)
        }
    }

    fn parse_atom(&mut self) -> Result<Expr, FilterError> {
        let Some(ch) = self.next_char() else {
            return Err(self.err("unexpected end of pattern"));
        };
        match ch {
            '^' => Ok(Expr::AnchorStart),
            '$' => Ok(Expr::AnchorEnd),
            '.' => Ok(Expr::Match(CharMatcher::Any)),
            '(' => self.parse_group(),
            '[' => self.parse_char_class(),
            '\\' => self.parse_escape(),
            '*' | '+' | '?' => Err(self.err(format!("nothing to repeat before `{ch}`"))),
            '{' => Err(self.err("nothing to repeat before `{`")),
            ')' => Err(self.err("unmatched `)`")),
            other => Ok(Expr::Match(CharMatcher::Literal(other))),
        }
    }

    fn parse_group(&mut self) -> Result<Expr, FilterError> {
        if self.depth >= MAX_GROUP_DEPTH {
            return Err(self.err("group nesting too deep"));
        }
        self.depth += 1;
        if self.peek() == Some('?') {
            if self.peek_at(1) == Some(':') {
                self.pos += 2;
            } else {
                return Err(
                    self.err("unsupported group syntax (only `(...)` and `(?:...)` are supported)")
                );
            }
        }
        let inner = self.parse_alt()?;
        if self.next_char() != Some(')') {
            return Err(self.err("unclosed `(`"));
        }
        self.depth -= 1;
        Ok(inner)
    }

    fn parse_escape(&mut self) -> Result<Expr, FilterError> {
        let Some(esc) = self.next_char() else {
            return Err(self.err("trailing backslash"));
        };
        let matcher = match esc {
            'd' => CharMatcher::Shorthand(ShorthandClass::Digit),
            'D' => CharMatcher::Shorthand(ShorthandClass::NotDigit),
            'w' => CharMatcher::Shorthand(ShorthandClass::Word),
            'W' => CharMatcher::Shorthand(ShorthandClass::NotWord),
            's' => CharMatcher::Shorthand(ShorthandClass::Space),
            'S' => CharMatcher::Shorthand(ShorthandClass::NotSpace),
            'n' => CharMatcher::Literal('\n'),
            'r' => CharMatcher::Literal('\r'),
            't' => CharMatcher::Literal('\t'),
            '.' | '\\' | '$' | '^' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|'
            | '-' | '/' | ':' => CharMatcher::Literal(esc),
            other => {
                return Err(self.err(format!("unsupported escape `\\{other}`")));
            }
        };
        Ok(Expr::Match(matcher))
    }

    fn parse_char_class(&mut self) -> Result<Expr, FilterError> {
        let negated = if self.peek() == Some('^') {
            self.pos += 1;
            true
        } else {
            false
        };

        let mut ranges: Vec<(char, char)> = Vec::new();
        let mut shorthands: Vec<ShorthandClass> = Vec::new();
        let mut first = true;

        loop {
            let Some(ch) = self.peek() else {
                return Err(self.err("unclosed character class `[`"));
            };
            if ch == ']' && !first {
                self.pos += 1;
                break;
            }
            first = false;

            let item = self.parse_class_item()?;
            match item {
                ClassItem::Shorthand(s) => shorthands.push(s),
                ClassItem::Char(start) => {
                    if self.peek() == Some('-') && self.peek_at(1).is_some_and(|n| n != ']') {
                        self.pos += 1; // consume '-'
                        match self.parse_class_item()? {
                            ClassItem::Char(end) => {
                                if start > end {
                                    return Err(self
                                        .err(format!("invalid character range `{start}-{end}`")));
                                }
                                ranges.push((start, end));
                            }
                            ClassItem::Shorthand(_) => {
                                return Err(
                                    self.err("cannot use shorthand class as range endpoint")
                                );
                            }
                        }
                    } else {
                        ranges.push((start, start));
                    }
                }
            }
        }

        if ranges.is_empty() && shorthands.is_empty() {
            return Err(self.err("empty character class"));
        }

        Ok(Expr::Match(CharMatcher::Class(CharClass {
            negated,
            ranges,
            shorthands,
        })))
    }

    fn parse_class_item(&mut self) -> Result<ClassItem, FilterError> {
        let Some(ch) = self.next_char() else {
            return Err(self.err("unclosed character class `[`"));
        };
        if ch != '\\' {
            return Ok(ClassItem::Char(ch));
        }
        let Some(esc) = self.next_char() else {
            return Err(self.err("trailing backslash in character class"));
        };
        match esc {
            'd' => Ok(ClassItem::Shorthand(ShorthandClass::Digit)),
            'D' => Ok(ClassItem::Shorthand(ShorthandClass::NotDigit)),
            'w' => Ok(ClassItem::Shorthand(ShorthandClass::Word)),
            'W' => Ok(ClassItem::Shorthand(ShorthandClass::NotWord)),
            's' => Ok(ClassItem::Shorthand(ShorthandClass::Space)),
            'S' => Ok(ClassItem::Shorthand(ShorthandClass::NotSpace)),
            'n' => Ok(ClassItem::Char('\n')),
            'r' => Ok(ClassItem::Char('\r')),
            't' => Ok(ClassItem::Char('\t')),
            '.' | '\\' | '$' | '^' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|'
            | '-' | '/' | ':' => Ok(ClassItem::Char(esc)),
            other => Err(self.err(format!("unsupported escape `\\{other}` in character class"))),
        }
    }

    fn parse_repeat_bounds(&mut self) -> Result<(usize, Option<usize>), FilterError> {
        // Consume `{`.
        self.pos += 1;
        let min = self.parse_repeat_number()?;
        match self.peek() {
            Some('}') => {
                self.pos += 1;
                Ok((min, Some(min)))
            }
            Some(',') => {
                self.pos += 1;
                if self.peek() == Some('}') {
                    self.pos += 1;
                    Ok((min, None))
                } else {
                    let max = self.parse_repeat_number()?;
                    if self.next_char() != Some('}') {
                        return Err(self.err("expected `}` to close repetition quantifier"));
                    }
                    if max < min {
                        return Err(
                            self.err(format!("repetition range `{{{min},{max}}}` has max < min"))
                        );
                    }
                    Ok((min, Some(max)))
                }
            }
            _ => Err(self.err("malformed repetition quantifier `{...}`")),
        }
    }

    fn parse_repeat_number(&mut self) -> Result<usize, FilterError> {
        let mut val: usize = 0;
        let mut saw_digit = false;
        while let Some(ch) = self.peek() {
            if let Some(d) = ch.to_digit(10) {
                saw_digit = true;
                self.pos += 1;
                val = val.saturating_mul(10).saturating_add(d as usize);
                if val > MAX_REPEAT {
                    return Err(FilterError::RepeatTooLarge {
                        count: val,
                        max: MAX_REPEAT,
                    });
                }
            } else {
                break;
            }
        }
        if !saw_digit {
            return Err(self.err("expected digit inside `{...}` quantifier"));
        }
        Ok(val)
    }
}

enum ClassItem {
    Char(char),
    Shorthand(ShorthandClass),
}

/// A single state in a compiled Thompson NFA.
#[derive(Clone, Debug)]
enum State {
    Consume { matcher: CharMatcher, next: usize },
    Epsilon { next: usize },
    Split { out1: usize, out2: usize },
    AssertStart { next: usize },
    AssertEnd { next: usize },
    Match,
}

#[derive(Clone, Copy, Debug)]
enum OutSlot {
    Next,
    Out2,
}

#[derive(Clone, Copy, Debug)]
struct Patch {
    state: usize,
    slot: OutSlot,
}

struct Fragment {
    start: usize,
    outs: Vec<Patch>,
}

struct Compiler {
    states: Vec<State>,
}

impl Compiler {
    fn new() -> Self {
        Self { states: Vec::new() }
    }

    fn push_state(&mut self, state: State) -> Result<usize, FilterError> {
        if self.states.len() >= MAX_NFA_STATES {
            return Err(FilterError::TooManyStates {
                max: MAX_NFA_STATES,
            });
        }
        let idx = self.states.len();
        self.states.push(state);
        Ok(idx)
    }

    fn patch_all(&mut self, patches: &[Patch], target: usize) {
        for &p in patches {
            if let Some(state) = self.states.get_mut(p.state) {
                match (state, p.slot) {
                    (
                        State::Consume { next, .. }
                        | State::Epsilon { next }
                        | State::AssertStart { next }
                        | State::AssertEnd { next },
                        OutSlot::Next,
                    ) => *next = target,
                    (State::Split { out2, .. }, OutSlot::Out2) => *out2 = target,
                    _ => {}
                }
            }
        }
    }

    fn compile_expr(&mut self, expr: &Expr) -> Result<Fragment, FilterError> {
        match expr {
            Expr::Empty => {
                let s = self.push_state(State::Epsilon { next: 0 })?;
                Ok(Fragment {
                    start: s,
                    outs: vec![Patch {
                        state: s,
                        slot: OutSlot::Next,
                    }],
                })
            }
            Expr::AnchorStart => {
                let s = self.push_state(State::AssertStart { next: 0 })?;
                Ok(Fragment {
                    start: s,
                    outs: vec![Patch {
                        state: s,
                        slot: OutSlot::Next,
                    }],
                })
            }
            Expr::AnchorEnd => {
                let s = self.push_state(State::AssertEnd { next: 0 })?;
                Ok(Fragment {
                    start: s,
                    outs: vec![Patch {
                        state: s,
                        slot: OutSlot::Next,
                    }],
                })
            }
            Expr::Match(matcher) => {
                let s = self.push_state(State::Consume {
                    matcher: matcher.clone(),
                    next: 0,
                })?;
                Ok(Fragment {
                    start: s,
                    outs: vec![Patch {
                        state: s,
                        slot: OutSlot::Next,
                    }],
                })
            }
            Expr::Concat(parts) => {
                let mut iter = parts.iter();
                let Some(first) = iter.next() else {
                    return self.compile_expr(&Expr::Empty);
                };
                let mut acc = self.compile_expr(first)?;
                for part in iter {
                    let next = self.compile_expr(part)?;
                    self.patch_all(&acc.outs, next.start);
                    acc.outs = next.outs;
                }
                Ok(acc)
            }
            Expr::Alt(branches) => {
                let mut iter = branches.iter();
                let Some(first) = iter.next() else {
                    return self.compile_expr(&Expr::Empty);
                };
                let mut acc = self.compile_expr(first)?;
                for branch in iter {
                    let rhs = self.compile_expr(branch)?;
                    let split = self.push_state(State::Split {
                        out1: acc.start,
                        out2: rhs.start,
                    })?;
                    let mut outs = acc.outs;
                    outs.extend(rhs.outs);
                    acc = Fragment { start: split, outs };
                }
                Ok(acc)
            }
            Expr::Repeat { inner, min, max } => self.compile_repeat(inner, *min, *max),
        }
    }

    fn compile_optional(&mut self, inner: &Expr) -> Result<Fragment, FilterError> {
        let frag = self.compile_expr(inner)?;
        let split = self.push_state(State::Split {
            out1: frag.start,
            out2: 0,
        })?;
        let mut outs = frag.outs;
        outs.push(Patch {
            state: split,
            slot: OutSlot::Out2,
        });
        Ok(Fragment { start: split, outs })
    }

    fn compile_star(&mut self, inner: &Expr) -> Result<Fragment, FilterError> {
        let frag = self.compile_expr(inner)?;
        let split = self.push_state(State::Split {
            out1: frag.start,
            out2: 0,
        })?;
        self.patch_all(&frag.outs, split);
        Ok(Fragment {
            start: split,
            outs: vec![Patch {
                state: split,
                slot: OutSlot::Out2,
            }],
        })
    }

    fn compile_plus(&mut self, inner: &Expr) -> Result<Fragment, FilterError> {
        let frag = self.compile_expr(inner)?;
        let split = self.push_state(State::Split {
            out1: frag.start,
            out2: 0,
        })?;
        self.patch_all(&frag.outs, split);
        Ok(Fragment {
            start: frag.start,
            outs: vec![Patch {
                state: split,
                slot: OutSlot::Out2,
            }],
        })
    }

    fn compile_repeat(
        &mut self,
        inner: &Expr,
        min: usize,
        max: Option<usize>,
    ) -> Result<Fragment, FilterError> {
        match (min, max) {
            (0, Some(0)) => self.compile_expr(&Expr::Empty),
            (0, Some(1)) => self.compile_optional(inner),
            (0, None) => self.compile_star(inner),
            (1, Some(1)) => self.compile_expr(inner),
            (1, None) => self.compile_plus(inner),
            (n, None) => {
                // `n - 1` required copies followed by `inner+`.
                let mut acc = self.compile_expr(inner)?;
                for _ in 1..n.saturating_sub(1) {
                    let next = self.compile_expr(inner)?;
                    self.patch_all(&acc.outs, next.start);
                    acc.outs = next.outs;
                }
                let tail = self.compile_plus(inner)?;
                self.patch_all(&acc.outs, tail.start);
                acc.outs = tail.outs;
                Ok(acc)
            }
            (0, Some(m)) => {
                let mut acc = self.compile_optional(inner)?;
                for _ in 1..m {
                    let next = self.compile_optional(inner)?;
                    self.patch_all(&acc.outs, next.start);
                    acc.outs = next.outs;
                }
                Ok(acc)
            }
            (n, Some(m)) => {
                let mut acc = self.compile_expr(inner)?;
                for _ in 1..n {
                    let next = self.compile_expr(inner)?;
                    self.patch_all(&acc.outs, next.start);
                    acc.outs = next.outs;
                }
                for _ in n..m {
                    let next = self.compile_optional(inner)?;
                    self.patch_all(&acc.outs, next.start);
                    acc.outs = next.outs;
                }
                Ok(acc)
            }
        }
    }
}

/// Zero-dependency, guaranteed linear-time (`O(|pattern| * |text|)`) Thompson NFA regex.
///
/// Matching uses unanchored search semantics: a pattern matches if it occurs anywhere in
/// `text`, unless anchored with `^` or `$`.
#[derive(Clone, Debug)]
pub struct PackageRegex {
    pattern: Box<str>,
    states: Vec<State>,
    start: usize,
    anchored_start: bool,
    case_insensitive: bool,
}

impl PartialEq for PackageRegex {
    fn eq(&self, other: &Self) -> bool {
        self.pattern == other.pattern && self.case_insensitive == other.case_insensitive
    }
}

impl Eq for PackageRegex {}

impl PackageRegex {
    /// Compiles `pattern` into a bounded case-sensitive Thompson NFA.
    ///
    /// Enforces [`MAX_REGEX_BYTES`], [`MAX_NFA_STATES`], and [`MAX_REPEAT`].
    pub fn compile(pattern: &str) -> Result<Self, FilterError> {
        Self::compile_with_case(pattern, false)
    }

    /// Compiles `pattern` into a bounded Thompson NFA with explicit case sensitivity.
    ///
    /// Enforces [`MAX_REGEX_BYTES`], [`MAX_NFA_STATES`], and [`MAX_REPEAT`].
    pub fn compile_with_case(pattern: &str, case_insensitive: bool) -> Result<Self, FilterError> {
        if pattern.len() > MAX_REGEX_BYTES {
            return Err(FilterError::PatternTooLong {
                len: pattern.len(),
                max: MAX_REGEX_BYTES,
            });
        }
        let mut parser = Parser::new(pattern);
        let ast = parser.parse_all()?;
        let anchored_start = is_start_anchored(&ast);

        let mut compiler = Compiler::new();
        let root = compiler.compile_expr(&ast)?;
        let match_state = compiler.push_state(State::Match)?;
        compiler.patch_all(&root.outs, match_state);

        Ok(Self {
            pattern: pattern.into(),
            states: compiler.states,
            start: root.start,
            anchored_start,
            case_insensitive,
        })
    }

    /// Returns the original regex pattern text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.pattern
    }

    /// Returns the number of compiled NFA states (always `<=` [`MAX_NFA_STATES`]).
    #[must_use]
    pub fn state_count(&self) -> usize {
        self.states.len()
    }

    /// Returns `true` if this regex matches anywhere in `text` (respecting `^` and `$`).
    ///
    /// Runs in guaranteed `O(|states| * |text|)` worst-case time with zero backtracking
    /// and zero heap allocations.
    #[must_use]
    pub fn is_match(&self, text: &str) -> bool {
        let mut visited = [0u32; MAX_NFA_STATES];
        let mut curr = [0u16; MAX_NFA_STATES];
        let mut next = [0u16; MAX_NFA_STATES];
        let mut stack = [0u16; MAX_NFA_STATES];
        let mut generation: u32 = 1;

        let mut chars = text.chars().peekable();
        let at_end_0 = chars.peek().is_none();

        let mut curr_len = 0usize;
        if self.add_closure(
            self.start,
            true,
            at_end_0,
            generation,
            &mut visited,
            &mut stack,
            &mut curr,
            &mut curr_len,
        ) {
            return true;
        }

        while let Some(ch) = chars.next() {
            let at_end = chars.peek().is_none();
            if generation == u32::MAX {
                visited.fill(0);
                generation = 1;
            } else {
                generation += 1;
            }

            let mut next_len = 0usize;
            for i in 0..curr_len {
                let Some(&state_idx_u16) = curr.get(i) else {
                    break;
                };
                if let Some(State::Consume {
                    matcher,
                    next: target,
                }) = self.states.get(usize::from(state_idx_u16))
                {
                    if matcher.matches(ch, self.case_insensitive)
                        && self.add_closure(
                            *target,
                            false,
                            at_end,
                            generation,
                            &mut visited,
                            &mut stack,
                            &mut next,
                            &mut next_len,
                        )
                    {
                        return true;
                    }
                }
            }

            if !self.anchored_start
                && self.add_closure(
                    self.start,
                    false,
                    at_end,
                    generation,
                    &mut visited,
                    &mut stack,
                    &mut next,
                    &mut next_len,
                )
            {
                return true;
            }

            if next_len == 0 && self.anchored_start {
                return false;
            }

            std::mem::swap(&mut curr, &mut next);
            curr_len = next_len;
        }

        false
    }

    #[allow(clippy::too_many_arguments)]
    fn add_closure(
        &self,
        entry: usize,
        at_start: bool,
        at_end: bool,
        generation: u32,
        visited: &mut [u32; MAX_NFA_STATES],
        stack: &mut [u16; MAX_NFA_STATES],
        out: &mut [u16; MAX_NFA_STATES],
        out_len: &mut usize,
    ) -> bool {
        let mut stack_len = 0usize;
        if let Some(slot) = visited.get_mut(entry) {
            if *slot == generation {
                return false;
            }
            *slot = generation;
            if let Some(dst) = stack.get_mut(stack_len) {
                *dst = entry as u16;
                stack_len += 1;
            }
        }

        while stack_len > 0 {
            stack_len -= 1;
            let Some(&s_u16) = stack.get(stack_len) else {
                break;
            };
            let s = usize::from(s_u16);
            let Some(state) = self.states.get(s) else {
                continue;
            };
            match state {
                State::Match => return true,
                State::Consume { .. } => {
                    if let Some(dst) = out.get_mut(*out_len) {
                        *dst = s_u16;
                        *out_len += 1;
                    }
                }
                State::Epsilon { next } => {
                    push_unvisited(*next, generation, visited, stack, &mut stack_len);
                }
                State::Split { out1, out2 } => {
                    push_unvisited(*out2, generation, visited, stack, &mut stack_len);
                    push_unvisited(*out1, generation, visited, stack, &mut stack_len);
                }
                State::AssertStart { next } => {
                    if at_start {
                        push_unvisited(*next, generation, visited, stack, &mut stack_len);
                    }
                }
                State::AssertEnd { next } => {
                    if at_end {
                        push_unvisited(*next, generation, visited, stack, &mut stack_len);
                    }
                }
            }
        }

        false
    }
}

#[inline]
fn push_unvisited(
    state: usize,
    generation: u32,
    visited: &mut [u32; MAX_NFA_STATES],
    stack: &mut [u16; MAX_NFA_STATES],
    stack_len: &mut usize,
) {
    if let Some(slot) = visited.get_mut(state) {
        if *slot != generation {
            *slot = generation;
            if let Some(dst) = stack.get_mut(*stack_len) {
                *dst = state as u16;
                *stack_len += 1;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Built-in Presets & Regex Escaping
// ---------------------------------------------------------------------------

/// A static built-in package filter preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltinPreset {
    /// Stable preset identifier (for example `"android_libs"` or `"app_only"`).
    pub id: &'static str,
    /// Human-readable description shown to analysts and clients.
    pub description: &'static str,
    /// Static include regex patterns.
    pub include: &'static [&'static str],
    /// Static exclude regex patterns.
    pub exclude: &'static [&'static str],
}

impl BuiltinPreset {
    /// Whether this preset dynamically derives its include rule from the app's manifest package.
    #[must_use]
    pub fn is_app_only(&self) -> bool {
        self.id == APP_ONLY_PRESET_ID
    }
}

/// Built-in package filter presets shipped with `dexrs-server`.
pub const BUILTIN_PRESETS: &[BuiltinPreset] = &[
    BuiltinPreset {
        id: "android_libs",
        description: "Exclude AndroidX, Android Support, and Google Material",
        include: &[],
        exclude: &[
            "^androidx\\.",
            "^android\\.support\\.",
            "^com\\.google\\.android\\.material\\.",
        ],
    },
    BuiltinPreset {
        id: "google_gms",
        description: "Exclude Google Play Services, Firebase, and Google APIs",
        include: &[],
        exclude: &[
            "^com\\.google\\.android\\.gms\\.",
            "^com\\.google\\.firebase\\.",
            "^com\\.google\\.common\\.",
            "^com\\.google\\.protobuf\\.",
            "^com\\.google\\.gson\\.",
            "^com\\.google\\.crypto\\.",
        ],
    },
    BuiltinPreset {
        id: "kotlin_std",
        description: "Exclude Kotlin stdlib and kotlinx",
        include: &[],
        exclude: &["^kotlin\\.", "^kotlinx\\."],
    },
    BuiltinPreset {
        id: "third_party",
        description: "Exclude common third-party SDKs (OkHttp, Retrofit, Glide, RxJava, Dagger, Jackson, Apache, SLF4J)",
        include: &[],
        exclude: &[
            "^okhttp3\\.",
            "^okio\\.",
            "^retrofit2\\.",
            "^com\\.bumptech\\.glide\\.",
            "^io\\.reactivex\\.",
            "^dagger\\.",
            "^javax\\.",
            "^com\\.fasterxml\\.jackson\\.",
            "^org\\.apache\\.",
            "^org\\.slf4j\\.",
            "^org\\.jetbrains\\.",
            "^com\\.squareup\\.",
        ],
    },
    BuiltinPreset {
        id: APP_ONLY_PRESET_ID,
        description: "Include only the app's own manifest package (auto-populated from AndroidManifest.xml)",
        include: &[],
        exclude: &[],
    },
];

/// Looks up a built-in preset by its stable `id`.
#[must_use]
pub fn builtin_preset(id: &str) -> Option<&'static BuiltinPreset> {
    BUILTIN_PRESETS.iter().find(|p| p.id == id)
}

/// Escapes all regex metacharacters in `s` so it matches literally in [`PackageRegex`].
#[must_use]
pub fn escape_regex_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(
            ch,
            '.' | '\\' | '^' | '$' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

// ---------------------------------------------------------------------------
// Persisted Filter Configuration
// ---------------------------------------------------------------------------

/// High-level filtering mode describing which rule sets are active in a [`CompiledFilter`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FilterMode {
    /// No include or exclude patterns are active; all packages are allowed.
    #[default]
    Unfiltered,
    /// Only include patterns are active.
    IncludeOnly,
    /// Only exclude patterns are active.
    ExcludeOnly,
    /// Both include and exclude patterns are active (exclude overrides include).
    IncludeAndExclude,
}

impl FilterMode {
    /// Canonical lowercase identifier for JSON/API responses.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unfiltered => "unfiltered",
            Self::IncludeOnly => "include_only",
            Self::ExcludeOnly => "exclude_only",
            Self::IncludeAndExclude => "include_and_exclude",
        }
    }
}

/// A user-defined saved package filter preset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedPreset {
    /// Human-readable description of the preset.
    pub description: String,
    /// Include regex patterns activated by this preset.
    pub include: Vec<String>,
    /// Exclude regex patterns activated by this preset.
    pub exclude: Vec<String>,
}

impl SavedPreset {
    /// Serializes this saved preset to a [`JsonValue`].
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("description", JsonValue::str(&self.description)),
            ("include", JsonValue::strs(&self.include)),
            ("exclude", JsonValue::strs(&self.exclude)),
        ])
    }

    /// Decodes a [`SavedPreset`] from a parsed [`JsonValue`], using empty defaults for
    /// omitted fields.
    pub fn from_json(value: &JsonValue) -> Result<Self, FilterError> {
        if !matches!(value, JsonValue::Object(_)) {
            return Err(FilterError::InvalidJson(
                "saved preset must be a JSON object".to_owned(),
            ));
        }
        let description = match value.get("description") {
            None | Some(JsonValue::Null) => String::new(),
            Some(v) => v.as_string().ok_or_else(|| {
                FilterError::InvalidJson("preset `description` must be a string".to_owned())
            })?,
        };
        let include = read_string_vec(value, "include")?;
        let exclude = read_string_vec(value, "exclude")?;
        Ok(Self {
            description,
            include,
            exclude,
        })
    }
}

/// One MRU snapshot stored in [`FilterConfig::history`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilterHistoryEntry {
    /// Active custom include regex patterns at the time of capture.
    pub include: Vec<String>,
    /// Active custom exclude regex patterns at the time of capture.
    pub exclude: Vec<String>,
    /// Active preset IDs at the time of capture.
    pub active_presets: Vec<String>,
}

impl FilterHistoryEntry {
    /// Serializes this history entry to a [`JsonValue`].
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("include", JsonValue::strs(&self.include)),
            ("exclude", JsonValue::strs(&self.exclude)),
            ("active_presets", JsonValue::strs(&self.active_presets)),
        ])
    }

    /// Decodes a [`FilterHistoryEntry`] from a parsed [`JsonValue`].
    pub fn from_json(value: &JsonValue) -> Result<Self, FilterError> {
        if !matches!(value, JsonValue::Object(_)) {
            return Err(FilterError::InvalidJson(
                "history entry must be a JSON object".to_owned(),
            ));
        }
        Ok(Self {
            include: read_string_vec(value, "include")?,
            exclude: read_string_vec(value, "exclude")?,
            active_presets: read_string_vec(value, "active_presets")?,
        })
    }
}

/// Persistent package filter configuration stored alongside project edits.
///
/// Effective evaluation precedence when compiled via [`CompiledFilter::compile`]:
/// `effective_include` = active presets' include patterns + `config.include`;
/// `effective_exclude` = active presets' exclude patterns + `config.exclude`.
/// A package is allowed iff
/// `(effective_include.is_empty() || any_include_matches(pkg)) && !any_exclude_matches(pkg)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilterConfig {
    /// Deduplicated IDs of active built-in or saved presets.
    pub active_presets: Vec<String>,
    /// Custom include regex patterns (package must match at least one when non-empty).
    pub include: Vec<String>,
    /// Custom exclude regex patterns (matching packages are always hidden).
    pub exclude: Vec<String>,
    /// Named user-defined presets keyed by preset ID.
    pub saved_presets: BTreeMap<String, SavedPreset>,
    /// Most-recently-used filter snapshots (capped at [`MAX_FILTER_HISTORY`]).
    pub history: Vec<FilterHistoryEntry>,
}

impl FilterConfig {
    /// Returns `true` when no presets, include patterns, or exclude patterns are active.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.active_presets.is_empty() && self.include.is_empty() && self.exclude.is_empty()
    }

    /// Deduplicates `active_presets` (preserving first-seen order) and trims `history` to
    /// [`MAX_FILTER_HISTORY`].
    pub fn normalize(&mut self) {
        let mut seen = HashSet::new();
        self.active_presets.retain(|id| seen.insert(id.clone()));
        self.history.truncate(MAX_FILTER_HISTORY);
    }

    /// Validates all active preset references, custom regexes, saved preset regexes,
    /// and total pattern count limits ([`MAX_PATTERNS`], [`MAX_SAVED_PRESETS`]).
    pub fn validate(&self) -> Result<(), FilterError> {
        if self.saved_presets.len() > MAX_SAVED_PRESETS {
            return Err(FilterError::TooManyPatterns {
                count: self.saved_presets.len(),
                max: MAX_SAVED_PRESETS,
            });
        }
        let mut active_pattern_count = self.include.len().saturating_add(self.exclude.len());

        let mut seen_presets = HashSet::new();
        for id in &self.active_presets {
            if !seen_presets.insert(id.as_str()) {
                continue;
            }
            if let Some(builtin) = builtin_preset(id) {
                let added = if builtin.is_app_only() {
                    1
                } else {
                    builtin.include.len().saturating_add(builtin.exclude.len())
                };
                active_pattern_count = active_pattern_count.saturating_add(added);
            } else if let Some(saved) = self.saved_presets.get(id) {
                active_pattern_count = active_pattern_count
                    .saturating_add(saved.include.len())
                    .saturating_add(saved.exclude.len());
            } else {
                return Err(FilterError::UnknownPreset(id.clone()));
            }
        }

        if active_pattern_count > MAX_PATTERNS {
            return Err(FilterError::TooManyPatterns {
                count: active_pattern_count,
                max: MAX_PATTERNS,
            });
        }

        for pat in &self.include {
            let _ = PackageRegex::compile(pat)?;
        }
        for pat in &self.exclude {
            let _ = PackageRegex::compile(pat)?;
        }
        for preset in self.saved_presets.values() {
            let preset_count = preset.include.len().saturating_add(preset.exclude.len());
            if preset_count > MAX_PATTERNS {
                return Err(FilterError::TooManyPatterns {
                    count: preset_count,
                    max: MAX_PATTERNS,
                });
            }
            for pat in &preset.include {
                let _ = PackageRegex::compile(pat)?;
            }
            for pat in &preset.exclude {
                let _ = PackageRegex::compile(pat)?;
            }
        }

        Ok(())
    }

    /// Pushes the current active filter state to the front of [`Self::history`] if
    /// non-empty and different from the current top entry, deduplicating older identical
    /// entries and truncating to [`MAX_FILTER_HISTORY`].
    pub fn push_history(&mut self) {
        if self.is_empty() {
            return;
        }
        let entry = FilterHistoryEntry {
            include: self.include.clone(),
            exclude: self.exclude.clone(),
            active_presets: self.active_presets.clone(),
        };
        if self.history.first() == Some(&entry) {
            return;
        }
        self.history.retain(|e| e != &entry);
        self.history.insert(0, entry);
        self.history.truncate(MAX_FILTER_HISTORY);
    }

    /// Toggles preset `id` on or off, returning its new active state (`true` if now active).
    ///
    /// Returns [`FilterError::UnknownPreset`] if `id` is neither a built-in preset nor in
    /// [`Self::saved_presets`].
    pub fn toggle_preset(&mut self, id: &str) -> Result<bool, FilterError> {
        if builtin_preset(id).is_none() && !self.saved_presets.contains_key(id) {
            return Err(FilterError::UnknownPreset(id.to_owned()));
        }
        if self.active_presets.iter().any(|p| p == id) {
            self.active_presets.retain(|p| p != id);
            Ok(false)
        } else {
            self.active_presets.push(id.to_owned());
            Ok(true)
        }
    }

    /// Adds an exclude regex for `package` if not already present.
    ///
    /// When `exact_only` is `true`, adds `^<escaped>$`; otherwise adds
    /// `^<escaped>(\.|$)` so both `package` and all subpackages are excluded.
    pub fn add_exclude_package(&mut self, package: &str, exact_only: bool) {
        let escaped = escape_regex_literal(package);
        let pattern = if exact_only {
            format!("^{escaped}$")
        } else {
            format!("^{escaped}(\\.|$)")
        };
        if !self.exclude.iter().any(|p| p == &pattern) {
            self.exclude.push(pattern);
        }
    }

    /// Serializes this filter configuration to a [`JsonValue`].
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let saved = JsonValue::object(
            self.saved_presets
                .iter()
                .map(|(k, v)| (k.as_str(), v.to_json())),
        );
        let history = JsonValue::Array(
            self.history
                .iter()
                .map(FilterHistoryEntry::to_json)
                .collect(),
        );
        JsonValue::object([
            ("active_presets", JsonValue::strs(&self.active_presets)),
            ("include", JsonValue::strs(&self.include)),
            ("exclude", JsonValue::strs(&self.exclude)),
            ("saved_presets", saved),
            ("history", history),
        ])
    }

    /// Decodes a [`FilterConfig`] from a parsed [`JsonValue`], applying empty defaults for
    /// omitted fields.
    pub fn from_json(value: &JsonValue) -> Result<Self, FilterError> {
        if !matches!(value, JsonValue::Object(_)) {
            return Err(FilterError::InvalidJson(
                "filter config must be a JSON object".to_owned(),
            ));
        }

        let raw_presets = read_string_vec(value, "active_presets")?;
        let mut active_presets = Vec::with_capacity(raw_presets.len());
        let mut seen = HashSet::new();
        for id in raw_presets {
            if seen.insert(id.clone()) {
                active_presets.push(id);
            }
        }

        let include = read_string_vec(value, "include")?;
        let exclude = read_string_vec(value, "exclude")?;

        let mut saved_presets = BTreeMap::new();
        if let Some(saved_val) = value.get("saved_presets") {
            if !saved_val.is_null() {
                if !matches!(saved_val, JsonValue::Object(_)) {
                    return Err(FilterError::InvalidJson(
                        "`saved_presets` must be a JSON object".to_owned(),
                    ));
                }
                for (k, v) in saved_val.members() {
                    saved_presets.insert(k.clone(), SavedPreset::from_json(v)?);
                }
            }
        }

        let mut history = Vec::new();
        if let Some(hist_val) = value.get("history") {
            if !hist_val.is_null() {
                if !hist_val.is_array() {
                    return Err(FilterError::InvalidJson(
                        "`history` must be a JSON array".to_owned(),
                    ));
                }
                for item in hist_val.items() {
                    if history.len() >= MAX_FILTER_HISTORY {
                        break;
                    }
                    history.push(FilterHistoryEntry::from_json(item)?);
                }
            }
        }

        Ok(Self {
            active_presets,
            include,
            exclude,
            saved_presets,
            history,
        })
    }
}

fn read_string_vec(parent: &JsonValue, field: &str) -> Result<Vec<String>, FilterError> {
    let Some(val) = parent.get(field) else {
        return Ok(Vec::new());
    };
    if val.is_null() {
        return Ok(Vec::new());
    }
    if !val.is_array() {
        return Err(FilterError::InvalidJson(format!(
            "`{field}` must be a JSON array"
        )));
    }
    let mut out = Vec::with_capacity(val.items().len());
    for item in val.items() {
        let s = item.as_string().ok_or_else(|| {
            FilterError::InvalidJson(format!("elements of `{field}` must be strings"))
        })?;
        out.push(s);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Compiled Filter & Dense AllowedClassBitSet
// ---------------------------------------------------------------------------

/// Ready-to-evaluate compiled package filter produced from a [`FilterConfig`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompiledFilter {
    include: Vec<PackageRegex>,
    exclude: Vec<PackageRegex>,
    app_only_prefix: Option<Box<str>>,
}

impl CompiledFilter {
    /// Compiles `config` into a [`CompiledFilter`].
    ///
    /// When the `"app_only"` built-in preset is active and `app_package` is `Some(pkg)`
    /// with a non-empty package name, includes `pkg` and its subpackages (`pkg.*`) directly
    /// (supporting arbitrarily long package names without hitting [`MAX_REGEX_BYTES`]).
    pub fn compile(config: &FilterConfig, app_package: Option<&str>) -> Result<Self, FilterError> {
        let mut raw_include: Vec<String> = Vec::new();
        let mut raw_exclude: Vec<String> = Vec::new();
        let mut seen_presets = HashSet::new();
        let mut app_only_prefix: Option<Box<str>> = None;
        let mut total_patterns: usize = 0;

        let check_budget = |total: &mut usize, add: usize| -> Result<(), FilterError> {
            *total = total.saturating_add(add);
            if *total > MAX_PATTERNS {
                return Err(FilterError::TooManyPatterns {
                    count: *total,
                    max: MAX_PATTERNS,
                });
            }
            Ok(())
        };

        for id in &config.active_presets {
            if !seen_presets.insert(id.as_str()) {
                continue;
            }
            if let Some(builtin) = builtin_preset(id) {
                if builtin.is_app_only() {
                    if let Some(pkg) = app_package.filter(|p| !p.is_empty()) {
                        check_budget(&mut total_patterns, 1)?;
                        let pat = format!("^{}(\\.|$)", escape_regex_literal(pkg));
                        if pat.len() <= MAX_REGEX_BYTES {
                            raw_include.push(pat);
                        } else {
                            app_only_prefix = Some(pkg.into());
                        }
                    }
                } else {
                    check_budget(
                        &mut total_patterns,
                        builtin.include.len().saturating_add(builtin.exclude.len()),
                    )?;
                    raw_include.extend(builtin.include.iter().map(|s| (*s).to_owned()));
                    raw_exclude.extend(builtin.exclude.iter().map(|s| (*s).to_owned()));
                }
            } else if let Some(saved) = config.saved_presets.get(id) {
                check_budget(
                    &mut total_patterns,
                    saved.include.len().saturating_add(saved.exclude.len()),
                )?;
                raw_include.extend(saved.include.iter().cloned());
                raw_exclude.extend(saved.exclude.iter().cloned());
            } else {
                return Err(FilterError::UnknownPreset(id.clone()));
            }
        }

        check_budget(
            &mut total_patterns,
            config.include.len().saturating_add(config.exclude.len()),
        )?;
        raw_include.extend(config.include.iter().cloned());
        raw_exclude.extend(config.exclude.iter().cloned());

        let include = compile_deduped(&raw_include)?;
        let exclude = compile_deduped(&raw_exclude)?;

        Ok(Self {
            include,
            exclude,
            app_only_prefix,
        })
    }

    /// Returns `true` when no include or exclude regexes are active.
    #[must_use]
    pub fn is_unfiltered(&self) -> bool {
        self.include.is_empty() && self.exclude.is_empty() && self.app_only_prefix.is_none()
    }

    /// Returns the high-level [`FilterMode`] of this compiled filter.
    #[must_use]
    pub fn mode(&self) -> FilterMode {
        let has_include = !self.include.is_empty() || self.app_only_prefix.is_some();
        match (has_include, !self.exclude.is_empty()) {
            (false, false) => FilterMode::Unfiltered,
            (true, false) => FilterMode::IncludeOnly,
            (false, true) => FilterMode::ExcludeOnly,
            (true, true) => FilterMode::IncludeAndExclude,
        }
    }

    /// Compiled effective include patterns.
    #[must_use]
    pub fn include_patterns(&self) -> &[PackageRegex] {
        &self.include
    }

    /// Compiled effective exclude patterns.
    #[must_use]
    pub fn exclude_patterns(&self) -> &[PackageRegex] {
        &self.exclude
    }

    /// Evaluates whether `package` is visible under this filter.
    ///
    /// A package is allowed iff `(include.is_empty() || any_include_matches(package)) && !any_exclude_matches(package)`.
    #[must_use]
    pub fn matches_package(&self, package: &str) -> bool {
        let has_include = !self.include.is_empty() || self.app_only_prefix.is_some();
        let included = !has_include
            || self.app_only_prefix.as_deref().is_some_and(|pref| {
                package == pref
                    || (package.starts_with(pref)
                        && package.as_bytes().get(pref.len()) == Some(&b'.'))
            })
            || self.include.iter().any(|r| r.is_match(package));
        if !included {
            return false;
        }
        !self.exclude.iter().any(|r| r.is_match(package))
    }
}

fn compile_deduped(patterns: &[String]) -> Result<Vec<PackageRegex>, FilterError> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(patterns.len());
    for pat in patterns {
        if seen.insert(pat.as_str()) {
            out.push(PackageRegex::compile(pat)?);
        }
    }
    Ok(out)
}

/// Summary statistics describing the effect of a package filter on a project's classes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PackageFilterStats {
    /// Total number of classes in the project.
    pub total_classes: usize,
    /// Number of classes allowed by the active filter.
    pub allowed_classes: usize,
    /// Number of classes hidden by the active filter.
    pub hidden_classes: usize,
    /// Number of distinct packages evaluated (`0` on the unfiltered fast path).
    pub total_packages: usize,
    /// Number of distinct packages allowed (`0` on the unfiltered fast path).
    pub allowed_packages: usize,
    /// Number of distinct packages hidden (`0` on the unfiltered fast path).
    pub hidden_packages: usize,
}

impl PackageFilterStats {
    /// Serializes these statistics to a [`JsonValue`].
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object([
            (
                "total_classes",
                JsonValue::Number(self.total_classes.to_string()),
            ),
            (
                "allowed_classes",
                JsonValue::Number(self.allowed_classes.to_string()),
            ),
            (
                "hidden_classes",
                JsonValue::Number(self.hidden_classes.to_string()),
            ),
            (
                "total_packages",
                JsonValue::Number(self.total_packages.to_string()),
            ),
            (
                "allowed_packages",
                JsonValue::Number(self.allowed_packages.to_string()),
            ),
            (
                "hidden_packages",
                JsonValue::Number(self.hidden_packages.to_string()),
            ),
        ])
    }
}

/// Dense per-class visibility bitset built from a [`CompiledFilter`].
///
/// When unfiltered, stores `None` internally so construction and membership checks do zero
/// regex evaluation and zero bitset allocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllowedClassBitSet {
    bits: Option<Vec<u64>>,
    id_space: usize,
    total_classes: usize,
    allowed_classes: usize,
    total_packages: usize,
    allowed_packages: usize,
}

impl AllowedClassBitSet {
    /// Creates an unfiltered bitset allowing all `total_classes` classes (`0..total_classes`).
    #[must_use]
    pub const fn allow_all(total_classes: usize) -> Self {
        Self {
            bits: None,
            id_space: total_classes,
            total_classes,
            allowed_classes: total_classes,
            total_packages: 0,
            allowed_packages: 0,
        }
    }

    /// Evaluates `filter` over `class_packages`, deduplicating regex evaluation per distinct
    /// package name.
    #[must_use]
    pub fn build_from_packages<'a>(
        filter: &CompiledFilter,
        class_packages: impl ExactSizeIterator<Item = &'a str>,
    ) -> Self {
        let total_classes = class_packages.len();
        if filter.is_unfiltered() {
            return Self::allow_all(total_classes);
        }
        Self::build_from_indexed(filter, total_classes, class_packages.enumerate())
    }

    /// Evaluates `filter` over `(class_id_index, package)` pairs with an arbitrary sparse ID
    /// space `0..id_space` (for example, `ClassId::index()` when shadowed DEX classes create
    /// gaps), reporting exact counts over the provided classes.
    #[must_use]
    pub fn build_from_indexed<'a>(
        filter: &CompiledFilter,
        id_space: usize,
        items: impl Iterator<Item = (usize, &'a str)>,
    ) -> Self {
        let mut total_classes = 0usize;
        let mut pkg_cache: HashMap<&'a str, bool> = HashMap::new();
        let mut allowed_packages = 0usize;

        if filter.is_unfiltered() {
            for (_idx, pkg) in items {
                total_classes += 1;
                if pkg_cache.insert(pkg, true).is_none() {
                    allowed_packages += 1;
                }
            }
            return Self {
                bits: None,
                id_space,
                total_classes,
                allowed_classes: total_classes,
                total_packages: pkg_cache.len(),
                allowed_packages,
            };
        }

        let words = id_space.div_ceil(64);
        let mut bits = vec![0u64; words];
        let mut allowed_classes = 0usize;

        for (idx, pkg) in items {
            total_classes += 1;
            let allowed = *pkg_cache.entry(pkg).or_insert_with(|| {
                let ok = filter.matches_package(pkg);
                if ok {
                    allowed_packages += 1;
                }
                ok
            });
            if allowed {
                if let Some(word) = bits.get_mut(idx >> 6) {
                    *word |= 1u64 << (idx & 63);
                }
                allowed_classes += 1;
            }
        }

        let total_packages = pkg_cache.len();
        Self {
            bits: Some(bits),
            id_space,
            total_classes,
            allowed_classes,
            total_packages,
            allowed_packages,
        }
    }

    /// Returns `true` if `class_idx` is within bounds and allowed by the filter.
    #[inline]
    #[must_use]
    pub fn allows(&self, class_idx: usize) -> bool {
        if class_idx >= self.id_space {
            return false;
        }
        match &self.bits {
            None => true,
            Some(words) => words
                .get(class_idx >> 6)
                .is_some_and(|w| (w & (1u64 << (class_idx & 63))) != 0),
        }
    }

    /// Returns `true` if this bitset represents the unfiltered fast path.
    #[inline]
    #[must_use]
    pub const fn is_unfiltered(&self) -> bool {
        self.bits.is_none()
    }

    /// Total number of classes tracked by this bitset.
    #[must_use]
    pub const fn total_classes(&self) -> usize {
        self.total_classes
    }

    /// Number of classes allowed by this bitset.
    #[must_use]
    pub const fn allowed_classes(&self) -> usize {
        self.allowed_classes
    }

    /// Number of classes hidden by this bitset.
    #[must_use]
    pub const fn hidden_classes(&self) -> usize {
        self.total_classes.saturating_sub(self.allowed_classes)
    }

    /// Returns summary statistics for this bitset.
    #[must_use]
    pub const fn stats(&self) -> PackageFilterStats {
        PackageFilterStats {
            total_classes: self.total_classes,
            allowed_classes: self.allowed_classes,
            hidden_classes: self.hidden_classes(),
            total_packages: self.total_packages,
            allowed_packages: self.allowed_packages,
            hidden_packages: self.total_packages.saturating_sub(self.allowed_packages),
        }
    }
}
