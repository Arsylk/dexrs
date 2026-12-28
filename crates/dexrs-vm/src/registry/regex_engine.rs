//! A backtracking matcher for `java.util.regex`, with the rules of ICU, which Android uses.
//!
//! It works on code points and reports UTF-16 indices. What it cannot decide as ICU would (an
//! unusual construct, a class of a character the standard library has no data for) is an
//! [`RegexError::Unsupported`], never a guess. Work and memory are bounded.

/// `Pattern.CASE_INSENSITIVE`, ...
pub(crate) const UNIX_LINES: i32 = 1;
pub(crate) const CASE_INSENSITIVE: i32 = 2;
pub(crate) const COMMENTS: i32 = 4;
pub(crate) const MULTILINE: i32 = 8;
pub(crate) const LITERAL: i32 = 16;
pub(crate) const DOTALL: i32 = 32;
/// ICU always folds Unicode case, with or without `UNICODE_CASE`.
pub(crate) const UNICODE_CASE: i32 = 64;

/// Instructions one pattern may compile to.
const MAX_PROGRAM: usize = 20_000;
/// Nesting of groups in a pattern, which also bounds the recursion of the matcher.
const MAX_NESTING: usize = 60;
/// Entries of the backtracking stack.
const MAX_STACK: usize = 1 << 20;
/// Steps of one search.
const MAX_STEPS: u64 = 20_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RegexError {
    /// A construct or a decision this engine leaves to another one.
    Unsupported,
    /// The search took too many steps.
    Budget,
}

type Res<T> = Result<T, RegexError>;

const fn unsupported<T>() -> Res<T> {
    Err(RegexError::Unsupported)
}

/// Capture slots: start and end of every group, group 0 first.
pub(crate) type Captures = Vec<Option<usize>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Digit,
    Space,
    Word,
    Letter,
    Upper,
    Lower,
    Alnum,
    AsciiAny,
    Hex,
    Blank,
    Control,
}

#[derive(Clone, Debug)]
enum Item {
    Range(u32, u32),
    Class(Class, bool),
    Set(Set),
}

#[derive(Clone, Debug, Default)]
struct Set {
    negated: bool,
    items: Vec<Item>,
    /// Operands of `&&`.
    and: Vec<Set>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Greed {
    Greedy,
    Lazy,
    Possessive,
}

#[derive(Clone, Debug)]
enum Node {
    Empty,
    Char(u32, bool),
    Any {
        all: bool,
        unix: bool,
    },
    Set(Set, bool),
    /// `^` in multiline mode, `$` in either mode, `\A`, `\z`, `\b`.
    LineStart {
        unix: bool,
    },
    LineEnd {
        multi: bool,
        unix: bool,
    },
    TextStart,
    TextEnd,
    Boundary(bool),
    Group(usize, Box<Node>),
    Cat(Vec<Node>),
    Alt(Vec<Node>),
    Repeat(Box<Node>, u32, Option<u32>, Greed),
    Look {
        ahead: bool,
        negated: bool,
        node: Box<Node>,
    },
    Atomic(Box<Node>),
    Back(usize, bool),
}

#[derive(Clone, Debug)]
enum Inst {
    Char(u32, bool),
    Any {
        all: bool,
        unix: bool,
    },
    Set(Box<Set>, bool),
    LineStart {
        unix: bool,
    },
    LineEnd {
        multi: bool,
        unix: bool,
    },
    TextStart,
    TextEnd,
    Boundary(bool),
    Save(usize),
    /// Tries the first target, then the second.
    Split(usize, usize),
    Jump(usize),
    /// Remembers the position at the start of a loop's round.
    Mark(usize),
    /// Leaves the loop when the round matched nothing.
    LoopIfMoved(usize, usize),
    /// Runs the instructions up to `end`, whose last one is `Accept`.
    Look {
        ahead: bool,
        negated: bool,
        min: usize,
        max: usize,
        end: usize,
    },
    Atomic(usize),
    Back(usize, bool),
    Accept,
}

/// A compiled pattern.
#[derive(Debug)]
pub(crate) struct Regex {
    program: Vec<Inst>,
    /// Capturing groups, without group 0.
    pub(crate) groups: usize,
    pub(crate) names: Vec<(String, usize)>,
    marks: usize,
}

// ---------------------------------------------------------------------------
// Characters
// ---------------------------------------------------------------------------

fn char_of(c: u32) -> Option<char> {
    char::from_u32(c)
}

/// Whether `c` is in `class`, if the standard library's tables decide it.
fn in_class(class: Class, c: u32) -> Res<bool> {
    if let Some(a) = u8::try_from(c).ok().filter(u8::is_ascii) {
        return Ok(match class {
            Class::Digit => a.is_ascii_digit(),
            Class::Space => matches!(a, b' ' | 9..=13),
            Class::Word => a.is_ascii_alphanumeric() || a == b'_',
            Class::Letter => a.is_ascii_alphabetic(),
            Class::Upper => a.is_ascii_uppercase(),
            Class::Lower => a.is_ascii_lowercase(),
            Class::Alnum => a.is_ascii_alphanumeric(),
            Class::AsciiAny => true,
            Class::Hex => a.is_ascii_hexdigit(),
            Class::Blank => matches!(a, b' ' | b'\t'),
            Class::Control => a.is_ascii_control(),
        });
    }
    let Some(ch) = char_of(c) else {
        return match class {
            Class::AsciiAny | Class::Space => Ok(false),
            _ => unsupported(),
        };
    };
    // Letters whose general category is certainly a letter's.
    let letter = ch.is_alphabetic()
        && (c < 0x300
            || matches!(c, 0x3041..=0x3096 | 0x30a1..=0x30fa | 0x3400..=0x9fff | 0xac00..=0xd7a3));
    let cased = ch.is_lowercase() || ch.is_uppercase();
    // Symbols and punctuation in no class: neither letters, digits, marks nor connectors.
    let symbol = !ch.is_alphanumeric()
        && matches!(c, 0x80..=0x2ff | 0x2010..=0x203e | 0x2190..=0x2bff | 0x3001..=0x3003 | 0x1f000..=0x1faff);
    match class {
        Class::Space => Ok(ch.is_whitespace()),
        Class::AsciiAny => Ok(false),
        Class::Control => Ok(ch.is_control()),
        Class::Digit if letter || symbol || c < 0x300 => Ok(false),
        Class::Word if ch.is_alphabetic() || matches!(c, 0x200c | 0x200d) => Ok(true),
        Class::Letter | Class::Alnum if letter => Ok(true),
        Class::Word | Class::Letter | Class::Alnum if symbol || c < 0x300 => Ok(false),
        // The ordinals ª and º are lower case, but not of category Ll.
        Class::Upper | Class::Lower if matches!(c, 0xaa | 0xba) => unsupported(),
        Class::Upper if cased && c < 0x530 => Ok(ch.is_uppercase()),
        Class::Lower if cased && c < 0x530 => Ok(ch.is_lowercase()),
        Class::Upper | Class::Lower if letter || symbol => Ok(false),
        _ => unsupported(),
    }
}

/// `c` with its case folded, for the characters that fold to one.
fn fold(c: u32) -> u32 {
    match c {
        0x41..=0x5a => c + 0x20,
        0..=0x7f => c,
        // The Kelvin sign, the long s, the final sigma.
        0x212a => 0x6b,
        0x17f => 0x73,
        0x3c2 => 0x3c3,
        _ => char_of(c)
            .map(char::to_lowercase)
            .and_then(|mut l| match (l.next(), l.next()) {
                (Some(l), None) => Some(u32::from(l)),
                _ => None,
            })
            .unwrap_or(c),
    }
}

impl Set {
    fn has(&self, c: u32, icase: bool) -> Res<bool> {
        let mut found = false;
        for item in &self.items {
            found |= match item {
                Item::Range(a, b) => {
                    (*a..=*b).contains(&c) || (icase && Self::range_folded(*a, *b, c)?)
                }
                Item::Class(class, negated) => {
                    if icase && matches!(class, Class::Upper | Class::Lower) {
                        return unsupported();
                    }
                    in_class(*class, c)? != *negated
                }
                Item::Set(s) => s.has(c, icase)?,
            };
            if found {
                break;
            }
        }
        for other in &self.and {
            found = found && other.has(c, icase)?;
        }
        Ok(found != self.negated)
    }

    fn range_folded(a: u32, b: u32, c: u32) -> Res<bool> {
        let f = fold(c);
        if a == b {
            return Ok(fold(a) == f);
        }
        if (a..=b).contains(&f) {
            return Ok(true);
        }
        let upper = char_of(f).map(char::to_uppercase).and_then(|mut u| {
            let first = u.next()?;
            u.next().is_none().then(|| u32::from(first))
        });
        Ok(upper.is_some_and(|u| (a..=b).contains(&u)))
    }
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

struct Parser {
    src: Vec<u32>,
    at: usize,
    flags: i32,
    groups: usize,
    names: Vec<(String, usize)>,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.src.get(self.at).copied().and_then(char_of)
    }

    fn peek_at(&self, n: usize) -> Option<char> {
        self.src.get(self.at + n).copied().and_then(char_of)
    }

    fn eat(&mut self, c: char) -> bool {
        let hit = self.peek() == Some(c);
        self.at += usize::from(hit);
        hit
    }

    fn eat_str(&mut self, s: &str) -> bool {
        let hit = s
            .chars()
            .enumerate()
            .all(|(i, c)| self.peek_at(i) == Some(c));
        if hit {
            self.at += s.chars().count();
        }
        hit
    }

    const fn has(&self, flag: i32) -> bool {
        self.flags & flag != 0
    }

    fn skip_comments(&mut self) {
        while self.has(COMMENTS) {
            match self.peek() {
                Some(' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}') => self.at += 1,
                Some('#') => {
                    while self.peek().is_some_and(|c| c != '\n') {
                        self.at += 1;
                    }
                }
                _ => break,
            }
        }
    }

    fn alternation(&mut self) -> Res<Node> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return unsupported();
        }
        let mut options = vec![self.sequence()?];
        while self.eat('|') {
            options.push(self.sequence()?);
        }
        self.depth -= 1;
        Ok(if options.len() == 1 {
            options.pop().unwrap_or(Node::Empty)
        } else {
            Node::Alt(options)
        })
    }

    fn sequence(&mut self) -> Res<Node> {
        let mut parts = Vec::new();
        loop {
            self.skip_comments();
            match self.peek() {
                None if self.at < self.src.len() => {
                    // A lone surrogate.
                    return unsupported();
                }
                None | Some('|' | ')') => break,
                _ => {}
            }
            if self.eat_str("\\Q") {
                while self.at < self.src.len() && !self.eat_str("\\E") {
                    let c = self.src.get(self.at).copied().unwrap_or(0);
                    self.at += 1;
                    parts.push(Node::Char(c, self.has(CASE_INSENSITIVE)));
                }
                // A quantifier after a quotation belongs to its last character.
                if let Some(last) = parts.pop() {
                    let last = self.quantified(last)?;
                    parts.push(last);
                }
                continue;
            }
            let atom = self.atom()?;
            let atom = self.quantified(atom)?;
            parts.push(atom);
        }
        Ok(match parts.len() {
            0 => Node::Empty,
            1 => parts.pop().unwrap_or(Node::Empty),
            _ => Node::Cat(parts),
        })
    }

    fn quantified(&mut self, atom: Node) -> Res<Node> {
        self.skip_comments();
        let (min, max) = match self.peek() {
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('?') => (0, Some(1)),
            Some('{') => {
                self.at += 1;
                let Some(min) = self.number() else {
                    return unsupported();
                };
                let max = if self.eat(',') {
                    self.number()
                } else {
                    Some(min)
                };
                if self.peek() != Some('}') || max.is_some_and(|m| m < min) {
                    return unsupported();
                }
                (min, max)
            }
            _ => return Ok(atom),
        };
        self.at += 1;
        let greed = if self.eat('?') {
            Greed::Lazy
        } else if self.eat('+') {
            Greed::Possessive
        } else {
            Greed::Greedy
        };
        self.skip_comments();
        if matches!(self.peek(), Some('*' | '+' | '?' | '{')) {
            return unsupported();
        }
        Ok(Node::Repeat(Box::new(atom), min, max, greed))
    }

    fn number(&mut self) -> Option<u32> {
        let mut n: Option<u32> = None;
        while let Some(d) = self.peek().and_then(|c| c.to_digit(10)) {
            n = Some(n.unwrap_or(0).checked_mul(10)?.checked_add(d)?);
            self.at += 1;
        }
        n
    }

    fn atom(&mut self) -> Res<Node> {
        let Some(c) = self.peek() else {
            return unsupported();
        };
        self.at += 1;
        let unix = self.has(UNIX_LINES);
        Ok(match c {
            '.' => Node::Any {
                all: self.has(DOTALL),
                unix,
            },
            '^' if self.has(MULTILINE) => Node::LineStart { unix },
            '^' => Node::TextStart,
            '$' => Node::LineEnd {
                multi: self.has(MULTILINE),
                unix,
            },
            '(' => return self.group(),
            '[' => Node::Set(self.set()?, self.has(CASE_INSENSITIVE)),
            '\\' => return self.escape(),
            '*' | '+' | '?' | '{' => return unsupported(),
            c => Node::Char(u32::from(c), self.has(CASE_INSENSITIVE)),
        })
    }

    fn group(&mut self) -> Res<Node> {
        let saved = self.flags;
        let mut index = None;
        let mut look = None;
        let mut atomic = false;
        if self.eat('?') {
            if self.eat_str("<=") {
                look = Some((false, false));
            } else if self.eat_str("<!") {
                look = Some((false, true));
            } else if self.eat('=') {
                look = Some((true, false));
            } else if self.eat('!') {
                look = Some((true, true));
            } else if self.eat('>') {
                atomic = true;
            } else if self.eat('<') {
                let mut name = String::new();
                while let Some(c) = self.peek().filter(char::is_ascii_alphanumeric) {
                    name.push(c);
                    self.at += 1;
                }
                let bad = name.starts_with(|c: char| c.is_ascii_digit()) || name.is_empty();
                if bad || !self.eat('>') || self.names.iter().any(|n| n.0 == name) {
                    return unsupported();
                }
                self.groups += 1;
                self.names.push((name, self.groups));
                index = Some(self.groups);
            } else if self.flag_group()? {
                // `(?i)` holds to the end of the enclosing group.
                return Ok(Node::Empty);
            }
        } else {
            self.groups += 1;
            index = Some(self.groups);
        }
        let node = Box::new(self.alternation()?);
        if !self.eat(')') {
            return unsupported();
        }
        self.flags = saved;
        Ok(match (index, look) {
            (Some(i), _) => Node::Group(i, node),
            (_, Some((ahead, negated))) => Node::Look {
                ahead,
                negated,
                node,
            },
            _ if atomic => Node::Atomic(node),
            _ => *node,
        })
    }

    /// The flags of `(?idmsx-idmsx)` and `(?idmsx-idmsx:X)`: whether it was the first form.
    fn flag_group(&mut self) -> Res<bool> {
        let mut on = true;
        loop {
            let Some(c) = self.peek() else {
                return unsupported();
            };
            self.at += 1;
            let flag = match c {
                ')' => return Ok(true),
                ':' => return Ok(false),
                '-' if on => {
                    on = false;
                    continue;
                }
                'i' => CASE_INSENSITIVE,
                'd' => UNIX_LINES,
                'm' => MULTILINE,
                's' => DOTALL,
                'x' => COMMENTS,
                'u' => UNICODE_CASE,
                _ => return unsupported(),
            };
            if on {
                self.flags |= flag;
            } else {
                self.flags &= !flag;
            }
        }
    }

    fn escape(&mut self) -> Res<Node> {
        let Some(c) = self.peek() else {
            return unsupported();
        };
        let icase = self.has(CASE_INSENSITIVE);
        let simple = match c {
            'b' => Some(Node::Boundary(false)),
            'B' => Some(Node::Boundary(true)),
            'A' => Some(Node::TextStart),
            'z' => Some(Node::TextEnd),
            'Z' => Some(Node::LineEnd {
                multi: false,
                unix: self.has(UNIX_LINES),
            }),
            _ => None,
        };
        if let Some(node) = simple {
            self.at += 1;
            return Ok(node);
        }
        if c == 'k' {
            self.at += 1;
            if !self.eat('<') {
                return unsupported();
            }
            let mut name = String::new();
            while let Some(c) = self.peek().filter(char::is_ascii_alphanumeric) {
                name.push(c);
                self.at += 1;
            }
            let group = self.names.iter().find(|n| n.0 == name).map(|n| n.1);
            return match group {
                Some(g) if self.eat('>') => Ok(Node::Back(g, icase)),
                _ => unsupported(),
            };
        }
        if let Some(mut group) = c.to_digit(10).filter(|d| *d > 0).map(|d| d as usize) {
            self.at += 1;
            // Further digits belong to it while there are that many groups.
            while let Some(d) = self.peek().and_then(|c| c.to_digit(10)) {
                let next = group * 10 + d as usize;
                if next > self.groups {
                    break;
                }
                group = next;
                self.at += 1;
            }
            // A reference to a later group is not usual enough to be sure of.
            return if group <= self.groups {
                Ok(Node::Back(group, icase))
            } else {
                unsupported()
            };
        }
        Ok(match self.class_escape()? {
            Item::Range(a, _) => Node::Char(a, icase),
            item => Node::Set(
                Set {
                    items: vec![item],
                    ..Set::default()
                },
                icase,
            ),
        })
    }

    /// An escape that stands for a character or a class, after the backslash.
    fn class_escape(&mut self) -> Res<Item> {
        let Some(c) = self.peek() else {
            return unsupported();
        };
        self.at += 1;
        let one = |c: u32| Ok(Item::Range(c, c));
        match c {
            'd' => Ok(Item::Class(Class::Digit, false)),
            'D' => Ok(Item::Class(Class::Digit, true)),
            's' => Ok(Item::Class(Class::Space, false)),
            'S' => Ok(Item::Class(Class::Space, true)),
            'w' => Ok(Item::Class(Class::Word, false)),
            'W' => Ok(Item::Class(Class::Word, true)),
            'p' | 'P' => self.property(c == 'P'),
            't' => one(9),
            'n' => one(10),
            'r' => one(13),
            'f' => one(12),
            'a' => one(7),
            'e' => one(27),
            'x' if self.peek() != Some('{') => self.hex(2).map(|c| Item::Range(c, c)),
            'x' => {
                self.at += 1;
                let mut n = 0u32;
                while let Some(d) = self.peek().and_then(|c| c.to_digit(16)) {
                    n = n * 16 + d;
                    self.at += 1;
                    if n > 0x10_ffff {
                        return unsupported();
                    }
                }
                if self.eat('}') { one(n) } else { unsupported() }
            }
            'u' => {
                let hi = self.hex(4)?;
                if (0xd800..0xdc00).contains(&hi) {
                    if !self.eat_str("\\u") {
                        return unsupported();
                    }
                    let lo = self.hex(4)?;
                    if !(0xdc00..0xe000).contains(&lo) {
                        return unsupported();
                    }
                    return one(0x1_0000 + ((hi - 0xd800) << 10) + (lo - 0xdc00));
                }
                one(hi)
            }
            c if c.is_ascii_alphanumeric() => unsupported(),
            c => one(u32::from(c)),
        }
    }

    fn hex(&mut self, digits: usize) -> Res<u32> {
        let mut n = 0;
        for _ in 0..digits {
            let Some(d) = self.peek().and_then(|c| c.to_digit(16)) else {
                return unsupported();
            };
            n = n * 16 + d;
            self.at += 1;
        }
        Ok(n)
    }

    fn property(&mut self, negated: bool) -> Res<Item> {
        let mut name = String::new();
        if self.eat('{') {
            while let Some(c) = self.peek().filter(|c| *c != '}') {
                name.push(c);
                self.at += 1;
            }
            if !self.eat('}') {
                return unsupported();
            }
        } else if let Some(c) = self.peek() {
            name.push(c);
            self.at += 1;
        }
        // Not `Punct`, `Graph`, `Print`: Java and ICU disagree about them.
        let class = match name.as_str() {
            "L" | "Alpha" | "IsAlphabetic" | "IsL" => Class::Letter,
            "Lu" | "Upper" | "IsUppercase" | "IsLu" | "javaUpperCase" => Class::Upper,
            "Ll" | "Lower" | "IsLowercase" | "IsLl" | "javaLowerCase" => Class::Lower,
            "Nd" | "Digit" | "IsDigit" => Class::Digit,
            "Alnum" => Class::Alnum,
            "Space" | "IsWhite_Space" => Class::Space,
            "ASCII" => Class::AsciiAny,
            "XDigit" => Class::Hex,
            "Blank" => Class::Blank,
            "Cntrl" | "Cc" => Class::Control,
            _ => return unsupported(),
        };
        Ok(Item::Class(class, negated))
    }

    /// A set, after its `[`.
    fn set(&mut self) -> Res<Set> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return unsupported();
        }
        let mut set = Set {
            negated: self.eat('^'),
            ..Set::default()
        };
        let mut operands: Vec<Vec<Item>> = vec![Vec::new()];
        loop {
            let Some(c) = self.peek() else {
                return unsupported();
            };
            let empty = operands.last().is_none_or(Vec::is_empty);
            if c == ']' {
                // `[]a]` means different things to different engines.
                if empty {
                    return unsupported();
                }
                self.at += 1;
                break;
            }
            if self.eat_str("&&") {
                if empty {
                    return unsupported();
                }
                operands.push(Vec::new());
                continue;
            }
            self.at += 1;
            let item = match c {
                '[' if self.peek() == Some(':') => return unsupported(),
                '[' => Item::Set(self.set()?),
                '\\' => self.class_escape()?,
                ' ' | '\t' | '\n' | '#' if self.has(COMMENTS) => return unsupported(),
                c => Item::Range(u32::from(c), u32::from(c)),
            };
            let item = match item {
                Item::Range(a, _)
                    if self.peek() == Some('-')
                        && !matches!(self.peek_at(1), Some(']' | '[') | None) =>
                {
                    self.at += 1;
                    let end = match self.peek() {
                        Some('\\') => {
                            self.at += 1;
                            self.class_escape()?
                        }
                        Some(c) => {
                            self.at += 1;
                            Item::Range(u32::from(c), u32::from(c))
                        }
                        None => return unsupported(),
                    };
                    match end {
                        Item::Range(b, _) if a <= b => Item::Range(a, b),
                        _ => return unsupported(),
                    }
                }
                item => item,
            };
            if let Some(items) = operands.last_mut() {
                items.push(item);
            }
        }
        self.depth -= 1;
        let mut operands = operands.into_iter();
        set.items = operands.next().unwrap_or_default();
        for items in operands {
            if items.is_empty() {
                return unsupported();
            }
            set.and.push(Set {
                items,
                ..Set::default()
            });
        }
        Ok(set)
    }
}

// ---------------------------------------------------------------------------
// Compiler
// ---------------------------------------------------------------------------

/// The fewest and most code points `node` matches, `None` without a bound.
fn width(node: &Node) -> Option<(usize, usize)> {
    Some(match node {
        Node::Char(..) | Node::Any { .. } | Node::Set(..) => (1, 1),
        Node::Group(_, n) | Node::Atomic(n) => width(n)?,
        Node::Cat(parts) => parts.iter().try_fold((0, 0), |(a, b), n| {
            let (min, max) = width(n)?;
            Some((a + min, b + max))
        })?,
        Node::Alt(parts) => {
            parts
                .iter()
                .try_fold((usize::MAX, 0), |(a, b): (usize, usize), n| {
                    let (min, max) = width(n)?;
                    Some((a.min(min), b.max(max)))
                })?
        }
        Node::Repeat(n, min, max, _) => {
            let (a, b) = width(n)?;
            (
                a.checked_mul(*min as usize)?,
                b.checked_mul((*max)? as usize)?,
            )
        }
        Node::Back(..) => return None,
        _ => (0, 0),
    })
}

struct Compiler {
    program: Vec<Inst>,
    marks: usize,
}

impl Compiler {
    fn emit(&mut self, inst: Inst) -> Res<usize> {
        if self.program.len() >= MAX_PROGRAM {
            return unsupported();
        }
        self.program.push(inst);
        Ok(self.program.len() - 1)
    }

    fn patch(&mut self, at: usize, inst: Inst) {
        if let Some(slot) = self.program.get_mut(at) {
            *slot = inst;
        }
    }

    fn split(&mut self, at: usize, body: usize, out: usize, lazy: bool) {
        self.patch(
            at,
            if lazy {
                Inst::Split(out, body)
            } else {
                Inst::Split(body, out)
            },
        );
    }

    fn node(&mut self, node: &Node) -> Res<()> {
        match node {
            Node::Empty => {}
            Node::Char(c, i) => {
                self.emit(Inst::Char(if *i { fold(*c) } else { *c }, *i))?;
            }
            Node::Any { all, unix } => {
                self.emit(Inst::Any {
                    all: *all,
                    unix: *unix,
                })?;
            }
            Node::Set(s, i) => {
                self.emit(Inst::Set(Box::new(s.clone()), *i))?;
            }
            Node::LineStart { unix } => {
                self.emit(Inst::LineStart { unix: *unix })?;
            }
            Node::LineEnd { multi, unix } => {
                self.emit(Inst::LineEnd {
                    multi: *multi,
                    unix: *unix,
                })?;
            }
            Node::TextStart => {
                self.emit(Inst::TextStart)?;
            }
            Node::TextEnd => {
                self.emit(Inst::TextEnd)?;
            }
            Node::Boundary(n) => {
                self.emit(Inst::Boundary(*n))?;
            }
            Node::Back(g, i) => {
                self.emit(Inst::Back(*g, *i))?;
            }
            Node::Group(g, n) => {
                self.emit(Inst::Save(2 * g))?;
                self.node(n)?;
                self.emit(Inst::Save(2 * g + 1))?;
            }
            Node::Cat(parts) => {
                for p in parts {
                    self.node(p)?;
                }
            }
            Node::Alt(parts) => {
                let mut ends = Vec::new();
                for (i, p) in parts.iter().enumerate() {
                    if i + 1 == parts.len() {
                        self.node(p)?;
                        break;
                    }
                    let split = self.emit(Inst::Accept)?;
                    self.node(p)?;
                    ends.push(self.emit(Inst::Accept)?);
                    let next = self.program.len();
                    self.patch(split, Inst::Split(split + 1, next));
                }
                let end = self.program.len();
                for e in ends {
                    self.patch(e, Inst::Jump(end));
                }
            }
            Node::Atomic(n) => {
                let at = self.emit(Inst::Accept)?;
                self.node(n)?;
                let end = self.emit(Inst::Accept)?;
                self.patch(at, Inst::Atomic(end));
            }
            Node::Look {
                ahead,
                negated,
                node,
            } => {
                let Some((min, max)) = (if *ahead { Some((0, 0)) } else { width(node) }) else {
                    return unsupported();
                };
                let at = self.emit(Inst::Accept)?;
                self.node(node)?;
                let end = self.emit(Inst::Accept)?;
                self.patch(
                    at,
                    Inst::Look {
                        ahead: *ahead,
                        negated: *negated,
                        min,
                        max,
                        end,
                    },
                );
            }
            Node::Repeat(n, min, max, Greed::Possessive) => {
                let greedy = Node::Repeat(n.clone(), *min, *max, Greed::Greedy);
                self.node(&Node::Atomic(Box::new(greedy)))?;
            }
            Node::Repeat(n, min, max, greed) => {
                let lazy = *greed == Greed::Lazy;
                for _ in 0..*min {
                    self.node(n)?;
                }
                if let Some(max) = max {
                    let mut splits = Vec::new();
                    for _ in *min..*max {
                        splits.push(self.emit(Inst::Accept)?);
                        self.node(n)?;
                    }
                    let end = self.program.len();
                    for s in splits {
                        self.split(s, s + 1, end, lazy);
                    }
                } else {
                    let mark = self.marks;
                    self.marks += 1;
                    let split = self.emit(Inst::Accept)?;
                    self.emit(Inst::Mark(mark))?;
                    self.node(n)?;
                    self.emit(Inst::LoopIfMoved(mark, split))?;
                    let end = self.program.len();
                    self.split(split, split + 1, end, lazy);
                }
            }
        }
        Ok(())
    }
}

impl Regex {
    pub(crate) fn new(pattern: &[u16], flags: i32) -> Res<Self> {
        const KNOWN: i32 =
            UNIX_LINES | CASE_INSENSITIVE | COMMENTS | MULTILINE | LITERAL | DOTALL | UNICODE_CASE;
        if flags & !KNOWN != 0 {
            return unsupported();
        }
        let src: Vec<u32> = char::decode_utf16(pattern.iter().copied())
            .map(|c| c.map_or_else(|e| u32::from(e.unpaired_surrogate()), u32::from))
            .collect();
        let mut p = Parser {
            src,
            at: 0,
            flags,
            groups: 0,
            names: Vec::new(),
            depth: 0,
        };
        let node = if flags & LITERAL != 0 {
            let icase = flags & CASE_INSENSITIVE != 0;
            Node::Cat(p.src.iter().map(|&c| Node::Char(c, icase)).collect())
        } else {
            let node = p.alternation()?;
            if p.at < p.src.len() {
                return unsupported();
            }
            node
        };
        let mut c = Compiler {
            program: Vec::new(),
            marks: 0,
        };
        c.node(&node)?;
        c.emit(Inst::Accept)?;
        Ok(Self {
            program: c.program,
            groups: p.groups,
            names: p.names,
            marks: c.marks,
        })
    }

    /// The first match in `text[lo..hi]` that starts at `from` or, unless `here`, later.
    /// `whole` requires it to end at `hi`. `steps` counts the work.
    pub(crate) fn search(
        &self,
        text: &[u16],
        (lo, hi): (usize, usize),
        from: usize,
        (here, whole): (bool, bool),
        steps: &mut u64,
    ) -> Res<Option<Captures>> {
        let mut m = Matcher {
            re: self,
            text: text.get(..hi).unwrap_or(text),
            lo,
            caps: vec![None; 2 * (self.groups + 1)],
            marks: vec![usize::MAX; self.marks],
            steps: 0,
        };
        let mut at = from;
        let out = loop {
            m.caps.fill(None);
            match m.run(0, at, whole.then_some(hi)) {
                Ok(Some(end)) => {
                    m.caps.splice(0..2, [Some(at), Some(end)]);
                    break Ok(Some(std::mem::take(&mut m.caps)));
                }
                Ok(None) if here || at >= hi => break Ok(None),
                Ok(None) => at = m.next(at).map_or(hi, |(_, n)| n),
                Err(e) => break Err(e),
            }
        };
        *steps += m.steps;
        out
    }
}

// ---------------------------------------------------------------------------
// Matcher
// ---------------------------------------------------------------------------

struct Matcher<'a> {
    re: &'a Regex,
    /// The text up to the end of the region.
    text: &'a [u16],
    lo: usize,
    caps: Captures,
    marks: Vec<usize>,
    steps: u64,
}

/// What to do when the current path fails.
enum Back {
    Try(usize, usize),
    Cap(usize, Option<usize>),
    Mark(usize, usize),
}

const fn terminator(c: u32, unix: bool) -> bool {
    if unix {
        return c == 10;
    }
    matches!(c, 10..=13 | 0x85 | 0x2028 | 0x2029)
}

impl Matcher<'_> {
    /// The code point at `at` and the index after it.
    fn next(&self, at: usize) -> Option<(u32, usize)> {
        let hi = u32::from(*self.text.get(at)?);
        if (0xd800..0xdc00).contains(&hi) {
            if let Some(lo) = self.text.get(at + 1).map(|&u| u32::from(u)) {
                if (0xdc00..0xe000).contains(&lo) {
                    return Some((0x1_0000 + ((hi - 0xd800) << 10) + (lo - 0xdc00), at + 2));
                }
            }
        }
        Some((hi, at + 1))
    }

    /// The code point before `at` and its index.
    fn prev(&self, at: usize) -> Option<(u32, usize)> {
        if at <= self.lo {
            return None;
        }
        if at >= self.lo + 2 {
            if let Some((c, end)) = self.next(at - 2) {
                if end == at && c >= 0x1_0000 {
                    return Some((c, at - 2));
                }
            }
        }
        self.text.get(at - 1).map(|&u| (u32::from(u), at - 1))
    }

    /// Whether `at` is the end, or the start of the line terminator that ends the text.
    fn last_line_end(&self, at: usize, unix: bool) -> bool {
        match self.next(at) {
            None => true,
            Some((c, end)) if terminator(c, unix) => {
                let inside = c == 10 && !unix && self.prev(at).is_some_and(|p| p.0 == 13);
                let crlf = c == 13 && !unix && self.next(end).map(|n| n.0) == Some(10);
                !inside && (end == self.text.len() || (crlf && end + 1 == self.text.len()))
            }
            Some(_) => false,
        }
    }

    /// Whether the zero-width instruction holds at `at`.
    fn holds(&self, inst: &Inst, at: usize) -> Res<bool> {
        Ok(match inst {
            Inst::TextStart => at == self.lo,
            Inst::TextEnd => at == self.text.len(),
            Inst::LineStart { unix } => match self.prev(at) {
                None => true,
                Some((c, _)) => {
                    let next = self.next(at).map(|n| n.0);
                    // Not inside `\r\n`, and not after the terminator that ends the text.
                    terminator(c, *unix)
                        && next.is_some()
                        && (*unix || !(c == 13 && next == Some(10)))
                }
            },
            Inst::LineEnd { multi: false, unix } => self.last_line_end(at, *unix),
            Inst::LineEnd { unix, .. } => match self.next(at) {
                None => true,
                Some((c, _)) => {
                    terminator(c, *unix)
                        && (*unix || !(c == 10 && self.prev(at).is_some_and(|p| p.0 == 13)))
                }
            },
            Inst::Boundary(negated) => {
                let word =
                    |c: Option<(u32, usize)>| c.map_or(Ok(false), |c| in_class(Class::Word, c.0));
                (word(self.prev(at))? != word(self.next(at))?) != *negated
            }
            _ => false,
        })
    }

    /// Runs from instruction `pc` at `at` to the next `Accept`: where the match ends. `end`
    /// requires that place.
    #[allow(clippy::too_many_lines, reason = "one arm per instruction")]
    fn run(&mut self, mut pc: usize, mut at: usize, end: Option<usize>) -> Res<Option<usize>> {
        let re = self.re;
        let mut stack: Vec<Back> = Vec::new();
        loop {
            self.steps += 1;
            if self.steps > MAX_STEPS || stack.len() > MAX_STACK {
                return Err(RegexError::Budget);
            }
            let Some(inst) = re.program.get(pc) else {
                return unsupported();
            };
            let mut ok = true;
            match inst {
                Inst::Accept => {
                    if end.is_none_or(|e| e == at) {
                        return Ok(Some(at));
                    }
                    ok = false;
                }
                Inst::Char(want, icase) => match self.next(at) {
                    Some((c, n)) if c == *want || (*icase && fold(c) == *want) => at = n,
                    _ => ok = false,
                },
                Inst::Any { all, unix } => match self.next(at) {
                    Some((13, n)) if *all && !*unix && self.next(n).map(|c| c.0) == Some(10) => {
                        // ICU's dot takes `\r\n` as one in this mode.
                        at = n + 1;
                    }
                    Some((c, n)) if *all || !terminator(c, *unix) => at = n,
                    _ => ok = false,
                },
                Inst::Set(set, icase) => match self.next(at) {
                    Some((c, n)) if set.has(c, *icase)? => at = n,
                    _ => ok = false,
                },
                Inst::Save(slot) => {
                    if let Some(c) = self.caps.get_mut(*slot) {
                        stack.push(Back::Cap(*slot, *c));
                        *c = Some(at);
                    }
                }
                Inst::Split(first, second) => {
                    stack.push(Back::Try(*second, at));
                    pc = *first;
                    continue;
                }
                Inst::Jump(to) => {
                    pc = *to;
                    continue;
                }
                Inst::Mark(slot) => {
                    if let Some(m) = self.marks.get_mut(*slot) {
                        stack.push(Back::Mark(*slot, *m));
                        *m = at;
                    }
                }
                Inst::LoopIfMoved(slot, to) => {
                    if self.marks.get(*slot) != Some(&at) {
                        pc = *to;
                        continue;
                    }
                }
                Inst::Back(group, icase) => {
                    let span = (
                        self.caps.get(2 * group).copied().flatten(),
                        self.caps.get(2 * group + 1).copied().flatten(),
                    );
                    let (Some(mut from), Some(to)) = span else {
                        // Fails, in ICU as in Java.
                        if !self.fail(&mut stack, &mut pc, &mut at) {
                            return Ok(None);
                        }
                        continue;
                    };
                    while ok && from < to {
                        match (self.next(from), self.next(at)) {
                            (Some((a, f)), Some((b, n)))
                                if a == b || (*icase && fold(a) == fold(b)) =>
                            {
                                (from, at) = (f, n);
                            }
                            _ => ok = false,
                        }
                    }
                }
                Inst::Atomic(end) => {
                    let saved = (self.caps.clone(), self.marks.clone());
                    if let Some(n) = self.run(pc + 1, at, None)? {
                        for (i, old) in saved.0.into_iter().enumerate() {
                            stack.push(Back::Cap(i, old));
                        }
                        at = n;
                        pc = end + 1;
                        continue;
                    }
                    (self.caps, self.marks) = saved;
                    ok = false;
                }
                Inst::Look {
                    ahead,
                    negated,
                    min,
                    max,
                    end,
                } => {
                    let saved = (self.caps.clone(), self.marks.clone());
                    let found = if *ahead {
                        self.run(pc + 1, at, None)?.is_some()
                    } else {
                        self.behind(pc + 1, at, *min, *max)?
                    };
                    if found && !*negated {
                        for (i, old) in saved.0.into_iter().enumerate() {
                            stack.push(Back::Cap(i, old));
                        }
                    } else {
                        (self.caps, self.marks) = saved;
                    }
                    if found != *negated {
                        pc = end + 1;
                        continue;
                    }
                    ok = false;
                }
                zero_width => ok = self.holds(zero_width, at)?,
            }
            if ok {
                pc += 1;
            } else if !self.fail(&mut stack, &mut pc, &mut at) {
                return Ok(None);
            }
        }
    }

    /// Goes back to the last alternative; `false` if none is left.
    fn fail(&mut self, stack: &mut Vec<Back>, pc: &mut usize, at: &mut usize) -> bool {
        while let Some(back) = stack.pop() {
            match back {
                Back::Try(p, a) => {
                    (*pc, *at) = (p, a);
                    return true;
                }
                Back::Cap(slot, old) => {
                    if let Some(c) = self.caps.get_mut(slot) {
                        *c = old;
                    }
                }
                Back::Mark(slot, old) => {
                    if let Some(m) = self.marks.get_mut(slot) {
                        *m = old;
                    }
                }
            }
        }
        false
    }

    /// Whether the instructions at `pc` match some text of `min..=max` code points before `at`.
    fn behind(&mut self, pc: usize, at: usize, min: usize, max: usize) -> Res<bool> {
        let mut start = at;
        for n in 0..=max {
            if n >= min && self.run(pc, start, Some(at))?.is_some() {
                return Ok(true);
            }
            match self.prev(start) {
                Some((_, p)) => start = p,
                None => break,
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first match of `pattern` in `text`, its groups joined with `|`.
    fn first(pattern: &str, text: &str) -> Result<Option<String>, RegexError> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let re = Regex::new(&pattern.encode_utf16().collect::<Vec<_>>(), 0)?;
        let span = (0, units.len());
        let caps = re.search(&units, span, 0, (false, false), &mut 0)?;
        Ok(caps.map(|c| {
            c.chunks(2)
                .map(|g| match g {
                    [Some(a), Some(b)] => String::from_utf16_lossy(&units[*a..*b]),
                    _ => "-".to_owned(),
                })
                .collect::<Vec<_>>()
                .join("|")
        }))
    }

    #[test]
    fn matches_as_java_does() {
        for (pattern, text, want) in [
            ("(a|ab)(c|bcd)(d*)", "abcd", Some("abcd|a|bcd|")),
            (
                "(\\w+)@(\\w+)\\.com",
                "x bob@site.com",
                Some("bob@site.com|bob|site"),
            ),
            ("<.+?>", "<a><b>", Some("<a>")),
            ("(?i)HeLLo\\b", "say hello!", Some("hello")),
            ("(a*)*b", "aaab", Some("aaab|")),
            ("(?<=\\$)\\d{2,3}", "cost $1234", Some("123")),
            ("(?<!x)y", "xy y", Some("y")),
            ("(.)\\1", "hello", Some("ll|l")),
            ("[a-c&&[^b]]+", "bacb", Some("ac")),
            ("a++a", "aaa", None),
            ("(?m)^b$", "a\nb\nc", Some("b")),
            ("\\Qa.b\\E+", "a.bbb", Some("a.bbb")),
            ("^(?:(\\d+)|(\\w+))$", "abc", Some("abc|-|abc")),
            ("é\\w", "caféx", Some("éx")),
        ] {
            assert_eq!(
                first(pattern, text),
                Ok(want.map(str::to_owned)),
                "{pattern}"
            );
        }
        assert_eq!(first("[]a]", "a"), Err(RegexError::Unsupported));
        assert_eq!(
            first("(a+)+$", &("a".repeat(40) + "b")),
            Err(RegexError::Budget)
        );
    }
}
