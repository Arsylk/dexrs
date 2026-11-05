//! A reader for what the model's tests take from baksmali's output: the
//! system annotations of classes, methods and fields, the static values of
//! fields, and the call sites and method handles of instructions. It reads
//! the layout baksmali 3 writes and nothing more.

use std::collections::BTreeMap;
use std::path::Path;

use dexrs_format::mutf8::Utf16Units;
use dexrs_model::{Program, ProgramValue};

/// One annotation: its type and its elements as baksmali prints them, an
/// array as its items.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SmaliAnnotation {
    pub ty: String,
    pub elements: BTreeMap<String, SmaliValue>,
}

/// An annotation element's value: one literal, an array of them (a nested
/// annotation in an array is its `.subannotation` line), or a nested
/// annotation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SmaliValue {
    One(String),
    Array(Vec<String>),
    Sub(SmaliAnnotation),
}

impl SmaliValue {
    pub fn one(&self) -> &str {
        match self {
            SmaliValue::One(s) => s,
            _ => panic!("not a single value"),
        }
    }

    pub fn items(&self) -> &[String] {
        match self {
            SmaliValue::Array(v) => v,
            _ => panic!("not an array"),
        }
    }
}

/// A member: its spec (`name(params)ret` or `name:type`), its system
/// annotations, and for a field the static value text after ` = `.
#[derive(Clone, Debug, Default)]
pub struct SmaliMember {
    pub spec: String,
    pub annotations: Vec<SmaliAnnotation>,
    pub value: Option<String>,
    /// For a method: its instruction lines, trimmed.
    pub code: Vec<String>,
}

/// One class of a baksmali listing.
#[derive(Clone, Debug, Default)]
pub struct SmaliClass {
    pub descriptor: String,
    pub annotations: Vec<SmaliAnnotation>,
    pub fields: Vec<SmaliMember>,
    pub methods: Vec<SmaliMember>,
}

impl SmaliClass {
    pub fn annotation(&self, ty: &str) -> Option<&SmaliAnnotation> {
        self.annotations.iter().find(|a| a.ty == ty)
    }
}

impl SmaliMember {
    pub fn annotation(&self, ty: &str) -> Option<&SmaliAnnotation> {
        self.annotations.iter().find(|a| a.ty == ty)
    }
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// Reads the annotation that starts at `lines[*i]` (a `.annotation` line),
/// leaving `*i` after its `.end annotation`.
fn annotation(lines: &[&str], i: &mut usize) -> SmaliAnnotation {
    let ty = lines[*i].split_whitespace().last().unwrap().to_owned();
    *i += 1;
    let elements = elements(lines, i, ".end annotation");
    SmaliAnnotation { ty, elements }
}

/// Reads elements up to the line `end`, leaving `*i` after it.
fn elements(lines: &[&str], i: &mut usize, end: &str) -> BTreeMap<String, SmaliValue> {
    let mut out = BTreeMap::new();
    while *i < lines.len() {
        let trimmed = lines[*i].trim();
        if trimmed == end {
            *i += 1;
            return out;
        }
        *i += 1;
        let Some((name, rest)) = trimmed.split_once(" = ") else {
            continue;
        };
        let value = if rest == "{" {
            let mut items = Vec::new();
            while lines[*i].trim() != "}" {
                let item = lines[*i].trim().trim_end_matches(',');
                if !item.is_empty() {
                    items.push(item.to_owned());
                }
                if item.starts_with(".subannotation ") {
                    while !lines[*i].trim().starts_with(".end subannotation") {
                        *i += 1;
                    }
                }
                *i += 1;
            }
            *i += 1;
            SmaliValue::Array(items)
        } else if rest == "{}" {
            SmaliValue::Array(Vec::new())
        } else if let Some(ty) = rest.strip_prefix(".subannotation ") {
            SmaliValue::Sub(SmaliAnnotation {
                ty: ty.to_owned(),
                elements: elements(lines, i, ".end subannotation"),
            })
        } else {
            SmaliValue::One(rest.to_owned())
        };
        out.insert(name.to_owned(), value);
    }
    panic!("unterminated annotation, expected {end}");
}

/// Parses one `.smali` file.
pub fn parse(text: &str) -> SmaliClass {
    let lines: Vec<&str> = text.lines().collect();
    let mut class = SmaliClass::default();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if let Some(rest) = line.strip_prefix(".class ") {
            rest.split_whitespace()
                .last()
                .unwrap()
                .clone_into(&mut class.descriptor);
            i += 1;
        } else if line.starts_with(".annotation ") {
            class.annotations.push(annotation(&lines, &mut i));
        } else if let Some(rest) = line.strip_prefix(".field ") {
            let (decl, value) = match rest.split_once(" = ") {
                Some((d, v)) => (d, Some(v.to_owned())),
                None => (rest, None),
            };
            let mut field = SmaliMember {
                spec: decl.split_whitespace().last().unwrap().to_owned(),
                value,
                ..SmaliMember::default()
            };
            i += 1;
            // Annotations follow only when `.end field` closes them.
            let mut j = i;
            while j < lines.len() && lines[j].trim().is_empty() {
                j += 1;
            }
            if j < lines.len() && lines[j].trim_start().starts_with(".annotation ") {
                i = j;
                while lines[i].trim() != ".end field" {
                    if lines[i].trim_start().starts_with(".annotation ") {
                        field.annotations.push(annotation(&lines, &mut i));
                    } else {
                        i += 1;
                    }
                }
                i += 1;
            }
            class.fields.push(field);
        } else if let Some(rest) = line.strip_prefix(".method ") {
            let mut method = SmaliMember {
                spec: rest.split_whitespace().last().unwrap().to_owned(),
                ..SmaliMember::default()
            };
            i += 1;
            while lines[i] != ".end method" {
                let l = lines[i];
                if indent(l) == 4 && l.trim_start().starts_with(".annotation ") {
                    method.annotations.push(annotation(&lines, &mut i));
                    continue;
                }
                let t = l.trim();
                if !t.is_empty()
                    && !t.starts_with('.')
                    && !t.starts_with(':')
                    && !t.starts_with('#')
                {
                    method.code.push(t.to_owned());
                }
                i += 1;
            }
            class.methods.push(method);
            i += 1;
        } else {
            let _ = trimmed;
            i += 1;
        }
    }
    class
}

/// Whether `p` names a `.smali` file, plain or gzipped.
fn is_smali(p: &Path) -> bool {
    let ext = |p: &Path, e: &str| p.extension().is_some_and(|x| x.eq_ignore_ascii_case(e));
    ext(p, "smali") || (ext(p, "gz") && p.file_stem().is_some_and(|s| ext(Path::new(s), "smali")))
}

/// Every `.smali` file under `dir`, plain or gzipped, parsed, sorted by path.
pub fn parse_dir(dir: &Path) -> Vec<SmaliClass> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if is_smali(&p) {
                files.push(p);
            }
        }
    }
    files.sort();
    files
        .iter()
        .map(|p| parse(&String::from_utf8(dexrs_testkit::read_ref(p)).unwrap()))
        .collect()
}

/// The UTF-16 units of a baksmali string or character literal's body
/// (without its quotes).
pub fn unescape(body: &str) -> Vec<u16> {
    let mut out = Vec::new();
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut buf = [0u16; 2];
            out.extend_from_slice(c.encode_utf16(&mut buf));
            continue;
        }
        let unit = match chars.next().unwrap() {
            'n' => 0x0a,
            't' => 0x09,
            'r' => 0x0d,
            'b' => 0x08,
            'f' => 0x0c,
            'u' => {
                let hex: String = chars.by_ref().take(4).collect();
                u16::from_str_radix(&hex, 16).unwrap()
            }
            other => other as u16,
        };
        out.push(unit);
    }
    out
}

/// The body of a quoted literal: `"text"` or `'c'`.
pub fn unquote(literal: &str) -> Option<&str> {
    literal
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| {
            literal
                .strip_prefix('\'')
                .and_then(|s| s.strip_suffix('\''))
        })
}

/// A baksmali integer literal (`0x1f`, `-0x8t`, `0x0L`) without its suffix.
pub fn integer(literal: &str) -> Option<i128> {
    let s = literal.trim_end_matches(['t', 's', 'L']);
    let (neg, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s),
    };
    let v = i128::from_str_radix(s.strip_prefix("0x")?, 16).ok()?;
    Some(if neg { -v } else { v })
}

/// A baksmali floating-point literal (`1.5f`, `2.5`, `Infinity`, `NaNf`).
pub fn float(literal: &str) -> Option<f64> {
    let s = literal.strip_suffix('f').unwrap_or(literal);
    match s {
        "NaN" => Some(f64::NAN),
        "Infinity" => Some(f64::INFINITY),
        "-Infinity" => Some(f64::NEG_INFINITY),
        _ => s.parse().ok(),
    }
}

/// A baksmali `float` literal (`1.5f`, `NaNf`).
pub fn float32(literal: &str) -> Option<f32> {
    let s = literal.strip_suffix('f')?;
    match s {
        "NaN" => Some(f32::NAN),
        "Infinity" => Some(f32::INFINITY),
        "-Infinity" => Some(f32::NEG_INFINITY),
        _ => s.parse().ok(),
    }
}

/// A static value as baksmali prints it, where the comparison is textual;
/// numbers are compared by value instead.
pub fn matches_value(p: &Program<'_>, literal: &str, v: &ProgramValue) -> bool {
    let s = p.symbols();
    match v {
        ProgramValue::Null => literal == "null",
        ProgramValue::Boolean(b) => literal == b.to_string(),
        ProgramValue::Byte(x) => integer(literal) == Some(i128::from(*x)) && literal.ends_with('t'),
        ProgramValue::Short(x) => {
            integer(literal) == Some(i128::from(*x)) && literal.ends_with('s')
        }
        ProgramValue::Int(x) => integer(literal) == Some(i128::from(*x)),
        ProgramValue::Long(x) => integer(literal) == Some(i128::from(*x)) && literal.ends_with('L'),
        ProgramValue::Char(c) => unquote(literal).map(unescape) == Some(vec![*c]),
        ProgramValue::Float(x) => {
            literal.ends_with('f')
                && float32(literal)
                    .is_some_and(|f| (f.is_nan() && x.is_nan()) || f.to_bits() == x.to_bits())
        }
        ProgramValue::Double(x) => {
            float(literal).is_some_and(|f| (f.is_nan() && x.is_nan()) || f.to_bits() == x.to_bits())
        }
        ProgramValue::String(id) => {
            let units: Vec<u16> = Utf16Units::new(s.string_mutf8(*id)).collect();
            unquote(literal).map(unescape) == Some(units)
        }
        ProgramValue::Type(t) => literal == s.type_desc(*t),
        ProgramValue::Enum(f) => literal == format!(".enum {}", s.field_descriptor(*f)),
        // Other forms do not occur among static values of the fixtures.
        _ => false,
    }
}
