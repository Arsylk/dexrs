//! A parser for `dexdump -d -f` listings, over bytes: the references hold the raw
//! MUTF-8 of strings and names, which is not always valid UTF-8.
//!
//! It keeps what the differential test compares: per logical file (one per `Opened`
//! line, so one per section of a DEX 041 container), the classes in `class_defs`
//! order, their direct and virtual methods with name, type and access flags, and for a
//! method with code the four sizes, the code header line, every instruction line, and
//! the `catches`, `positions` and `locals` blocks as they are written. The file header,
//! fields, interfaces and the trailing `Method handle #` and `Call site #` tables are
//! skipped. Inside a method every line must be one dexdump writes there; anything else
//! is recorded as an error with its line number, so that nothing is silently dropped.

use super::lines;

/// A parsed listing.
#[derive(Debug, Default)]
pub struct Listing<'a> {
    /// One per `Opened` line.
    pub sections: Vec<Section<'a>>,
    /// Lines the parser could not place, with their line numbers.
    pub errors: Vec<String>,
}

/// One logical DEX file of a listing.
#[derive(Debug)]
pub struct Section<'a> {
    /// The 1-based line number of the `Opened` line.
    pub line: usize,
    /// The classes, in listing order.
    pub classes: Vec<Class<'a>>,
}

/// One `Class #N` entry.
#[derive(Debug)]
pub struct Class<'a> {
    /// The 1-based line number of the `Class #` line.
    pub line: usize,
    /// `N`.
    pub index: Option<u32>,
    /// The quoted value of `Class descriptor`.
    pub descriptor: Option<&'a [u8]>,
    /// The value of `Access flags`.
    pub access: Option<u32>,
    /// The `Direct methods` entries.
    pub direct: Vec<Method<'a>>,
    /// The `Virtual methods` entries.
    pub virtual_: Vec<Method<'a>>,
}

/// One method entry.
#[derive(Debug)]
pub struct Method<'a> {
    /// The 1-based line number of the `#N` line.
    pub line: usize,
    /// `N`.
    pub index: Option<u32>,
    /// The class in `(in Lclass;)`.
    pub class: &'a [u8],
    /// The quoted value of `name`.
    pub name: Option<&'a [u8]>,
    /// The quoted value of `type`.
    pub type_: Option<&'a [u8]>,
    /// The value of `access`.
    pub access: Option<u32>,
    /// Whether a `code` line was seen.
    pub code_line: bool,
    /// The code block; `None` for `code : (none)`.
    pub code: Option<Code<'a>>,
}

/// The code block of a method.
#[derive(Debug, Default)]
pub struct Code<'a> {
    /// `registers`.
    pub registers: Option<u32>,
    /// `ins`.
    pub ins: Option<u32>,
    /// `outs`.
    pub outs: Option<u32>,
    /// `insns size`.
    pub insns_size: Option<u32>,
    /// The `|[offset] class.name:type` line.
    pub header: Option<&'a [u8]>,
    /// The instruction lines.
    pub insns: Vec<InsnLine<'a>>,
    /// The `catches` line and the lines after it.
    pub catches: Vec<&'a [u8]>,
    /// The `positions` line and the lines after it.
    pub positions: Vec<&'a [u8]>,
    /// The `locals` line and the lines after it.
    pub locals: Vec<&'a [u8]>,
}

/// One instruction line, `ffffff: hhhh hhhh ...|cccc: text`.
#[derive(Debug)]
pub struct InsnLine<'a> {
    /// The 1-based line number.
    pub number: usize,
    /// The whole line.
    pub line: &'a [u8],
    /// The code-unit offset after the `|`.
    pub at: u32,
    /// The instruction text after `cccc: `.
    pub text: &'a [u8],
}

/// Where in a class the parser is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Head,
    Skipped,
    Direct,
    Virtual,
}

/// Which block of a method's code the parser is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Block {
    None,
    Catches,
    Positions,
    Locals,
}

/// Where in the listing the parser is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Region {
    /// Before the first class of a section, or in the trailing tables.
    Outside,
    /// Inside a class.
    Class,
}

/// Parses a listing.
pub fn parse(text: &[u8]) -> Listing<'_> {
    let mut parser = Parser {
        listing: Listing::default(),
        region: Region::Outside,
        part: Part::Head,
        block: Block::None,
        in_method: false,
    };
    for (i, line) in lines(text).enumerate() {
        parser.line(i + 1, line);
    }
    parser.listing
}

struct Parser<'a> {
    listing: Listing<'a>,
    region: Region,
    part: Part,
    block: Block,
    in_method: bool,
}

impl<'a> Parser<'a> {
    fn error(&mut self, n: usize, what: &str, line: &[u8]) {
        self.listing
            .errors
            .push(format!("line {n}: {what}: `{}`", super::show(line)));
    }

    fn line(&mut self, n: usize, line: &'a [u8]) {
        if line.starts_with(b"Processing '") {
            return;
        }
        if line.starts_with(b"Opened '") {
            self.listing.sections.push(Section {
                line: n,
                classes: Vec::new(),
            });
            self.region = Region::Outside;
            self.in_method = false;
            return;
        }
        if let Some(rest) = line.strip_prefix(b"Class #") {
            let Some(section) = self.listing.sections.last_mut() else {
                self.error(n, "class before any `Opened` line", line);
                return;
            };
            section.classes.push(Class {
                line: n,
                index: leading_number(rest),
                descriptor: None,
                access: None,
                direct: Vec::new(),
                virtual_: Vec::new(),
            });
            self.region = Region::Class;
            self.part = Part::Head;
            self.in_method = false;
            return;
        }
        if line.starts_with(b"Method handle #") || line.starts_with(b"Call site #") {
            self.region = Region::Outside;
            self.in_method = false;
            return;
        }
        if self.region == Region::Class {
            self.class_line(n, line);
        }
    }

    fn class_line(&mut self, n: usize, line: &'a [u8]) {
        if let Some(rest) = line.strip_prefix(b"  ")
            && !rest.starts_with(b" ")
        {
            // A class-level key or the header of a member list ends any method.
            self.in_method = false;
            let (key, value) = split_key(rest);
            let Some(class) = self.class() else {
                return;
            };
            match key {
                b"Class descriptor" => class.descriptor = quoted(value),
                b"Access flags" => class.access = hex_flags(value),
                b"Direct methods" => self.part = Part::Direct,
                b"Virtual methods" => self.part = Part::Virtual,
                b"Interfaces" | b"Static fields" | b"Instance fields" | b"source_file_idx" => {
                    self.part = Part::Skipped;
                }
                _ => {}
            }
            return;
        }
        if matches!(self.part, Part::Direct | Part::Virtual) {
            self.method_line(n, line);
        }
    }

    fn class(&mut self) -> Option<&mut Class<'a>> {
        self.listing.sections.last_mut()?.classes.last_mut()
    }

    fn method(&mut self) -> Option<&mut Method<'a>> {
        let part = self.part;
        let class = self.class()?;
        match part {
            Part::Direct => class.direct.last_mut(),
            Part::Virtual => class.virtual_.last_mut(),
            Part::Head | Part::Skipped => None,
        }
    }

    fn method_line(&mut self, n: usize, line: &'a [u8]) {
        if line.is_empty() {
            self.in_method = false;
            return;
        }
        if let Some(rest) = line.strip_prefix(b"    #") {
            let class = rest
                .windows(4)
                .position(|w| w == b"(in ")
                .and_then(|i| rest.get(i + 4..))
                .and_then(|r| r.strip_suffix(b")"))
                .unwrap_or_default();
            let method = Method {
                line: n,
                index: leading_number(rest),
                class,
                name: None,
                type_: None,
                access: None,
                code_line: false,
                code: None,
            };
            let part = self.part;
            if let Some(c) = self.class() {
                match part {
                    Part::Direct => c.direct.push(method),
                    _ => c.virtual_.push(method),
                }
            }
            self.in_method = true;
            self.block = Block::None;
            return;
        }
        if !self.in_method {
            self.error(n, "line outside a method entry", line);
            return;
        }
        if let Some(rest) = line.strip_prefix(b"      ")
            && !rest.starts_with(b" ")
        {
            self.method_key(n, line, rest);
            return;
        }
        let block = self.block;
        if line.starts_with(b"        ") {
            let Some(code) = self.method().and_then(|m| m.code.as_mut()) else {
                self.error(n, "block entry outside a code block", line);
                return;
            };
            match block {
                Block::Catches => code.catches.push(line),
                Block::Positions => code.positions.push(line),
                Block::Locals => code.locals.push(line),
                Block::None => self.error(n, "block entry outside a block", line),
            }
            return;
        }
        if line.first().is_some_and(u8::is_ascii_hexdigit) {
            self.code_line(n, line);
            return;
        }
        self.error(n, "unrecognised line in a method", line);
    }

    fn method_key(&mut self, n: usize, line: &'a [u8], rest: &'a [u8]) {
        let (key, value) = split_key(rest);
        let Some(method) = self.method() else {
            return;
        };
        let number = || leading_number(value);
        let mut block = None;
        let mut bad = false;
        match key {
            b"name" => method.name = quoted(value),
            b"type" => method.type_ = quoted(value),
            b"access" => method.access = hex_flags(value),
            // Not compared: the hidden-API flags and the method index of `-h`.
            b"hiddenapi" | b"method_idx" => {}
            b"code" => {
                method.code_line = true;
                match value {
                    b"(none)" => method.code = None,
                    b"-" => method.code = Some(Code::default()),
                    _ => bad = true,
                }
            }
            b"registers" | b"ins" | b"outs" | b"insns size" | b"catches" | b"positions"
            | b"locals" => {
                let Some(code) = method.code.as_mut() else {
                    self.error(n, "code key outside a code block", line);
                    return;
                };
                match key {
                    b"registers" => code.registers = number(),
                    b"ins" => code.ins = number(),
                    b"outs" => code.outs = number(),
                    b"insns size" => code.insns_size = number(),
                    b"catches" => {
                        code.catches.push(line);
                        block = Some(Block::Catches);
                    }
                    b"positions" => {
                        code.positions.push(line);
                        block = Some(Block::Positions);
                    }
                    _ => {
                        code.locals.push(line);
                        block = Some(Block::Locals);
                    }
                }
            }
            _ => bad = true,
        }
        if bad {
            self.error(n, "unexpected method key", line);
        }
        if let Some(block) = block {
            self.block = block;
        }
    }

    fn code_line(&mut self, n: usize, line: &'a [u8]) {
        let Some(code) = self.method().and_then(|m| m.code.as_mut()) else {
            self.error(n, "instruction outside a code block", line);
            return;
        };
        let Some(bar) = line.iter().position(|&b| b == b'|') else {
            self.error(n, "code line without `|`", line);
            return;
        };
        let right = line.get(bar + 1..).unwrap_or_default();
        if right.starts_with(b"[") {
            if code.header.replace(line).is_some() {
                self.error(n, "second code header", line);
            }
            return;
        }
        let parsed = right.iter().position(|&b| b == b':').and_then(|colon| {
            let at = parse_hex(right.get(..colon)?)?;
            let text = right.get(colon + 1..)?.strip_prefix(b" ")?;
            Some((u32::try_from(at).ok()?, text))
        });
        match parsed {
            Some((at, text)) => code.insns.push(InsnLine {
                number: n,
                line,
                at,
                text,
            }),
            None => self.error(n, "malformed instruction line", line),
        }
    }
}

/// Splits `key   : value` or `key   -` into the key and the value (`-` for the second
/// form).
fn split_key(rest: &[u8]) -> (&[u8], &[u8]) {
    if let Some(colon) = rest.iter().position(|&b| b == b':') {
        let key = rest.get(..colon).unwrap_or_default().trim_ascii_end();
        let value = rest.get(colon + 1..).unwrap_or_default();
        return (key, value.strip_prefix(b" ").unwrap_or(value));
    }
    match rest.strip_suffix(b"-") {
        Some(key) => (key.trim_ascii_end(), b"-"),
        None => (rest.trim_ascii_end(), b""),
    }
}

/// The text between the first and the last `'` of `value`.
fn quoted(value: &[u8]) -> Option<&[u8]> {
    value.strip_prefix(b"'")?.strip_suffix(b"'")
}

/// The number in `0x1234 (FLAGS)`.
fn hex_flags(value: &[u8]) -> Option<u32> {
    let digits = value.strip_prefix(b"0x")?;
    let end = digits
        .iter()
        .position(|b| !b.is_ascii_hexdigit())
        .unwrap_or(digits.len());
    u32::try_from(parse_hex(digits.get(..end)?)?).ok()
}

/// The decimal number at the start of `text`.
fn leading_number(text: &[u8]) -> Option<u32> {
    let end = text
        .iter()
        .position(|b| !b.is_ascii_digit())
        .unwrap_or(text.len());
    std::str::from_utf8(text.get(..end)?).ok()?.parse().ok()
}

/// A whole hex number.
fn parse_hex(text: &[u8]) -> Option<u64> {
    u64::from_str_radix(std::str::from_utf8(text).ok()?, 16).ok()
}
