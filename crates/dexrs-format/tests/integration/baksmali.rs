//! The annotations, static values, parameter names and debug directives of
//! every class of every non-external fixture, rendered in baksmali's syntax,
//! equal baksmali's reference disassembly.
//!
//! The oracle is parsed per class into: the class annotation blocks; per
//! field its initial value text and annotation blocks; per method its
//! `.param` lines, parameter annotation blocks, method annotation blocks
//! and the debug directives (`.line`, `.local`, `.end local`, `.restart
//! local`, `.prologue`, `.source`) keyed by the index of the instruction
//! they precede. Ours is rendered the same way from the decoded items, with
//! dexlib2's register table and baksmali's value syntax (including that
//! baksmali prints `.prologue` for both prologue and epilogue markers).
//! Every mismatch is listed with its fixture, class, member and both texts.

// Tests assert on fixtures they read themselves; unwrap, indexing and panic are the intended
// failure mode here, and the match rate is printed on purpose.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use dexrs_format::{
    Annotation, AnnotationSet, ClassDefItem, CodeUnit, DebugEventKind, Dex, DexStr,
    EncodedAnnotation, EncodedMethod, EncodedValue, FieldIdx, MethodHandleTarget, MethodIdx,
    ProtoIdx, StringIdx, TypeIdx,
};
use dexrs_insn::{RefKind, insns};
use dexrs_testkit::dex_fixtures;

// ---------------------------------------------------------------------------
// The oracle: baksmali's .smali files
// ---------------------------------------------------------------------------

/// One `.annotation` ... `.end annotation` block, lines trimmed.
type Block = Vec<String>;

#[derive(Debug, Default)]
struct SmaliField {
    name: String,
    value: Option<String>,
    annotations: Vec<Block>,
}

#[derive(Debug, Default)]
struct SmaliMethod {
    /// `name(params)ret`.
    sig: String,
    params: Vec<String>,
    /// Annotation blocks per `.param` line, in order.
    param_annotations: Vec<Vec<Block>>,
    annotations: Vec<Block>,
    /// `(index of the next instruction line, directive)`.
    directives: Vec<(usize, String)>,
    instructions: usize,
}

#[derive(Debug, Default)]
struct SmaliClass {
    descriptor: String,
    annotations: Vec<Block>,
    static_fields: Vec<SmaliField>,
    instance_fields: Vec<SmaliField>,
    direct_methods: Vec<SmaliMethod>,
    virtual_methods: Vec<SmaliMethod>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    None,
    StaticFields,
    InstanceFields,
    DirectMethods,
    VirtualMethods,
}

/// Splits the body of a `.field` or `.method` line, `flags... name:type [= value]` or
/// `flags... name(parameters)return`, into the member name and the text after it.
/// baksmali puts a name that holds a space separator (allowed from DEX 040 on) in
/// backticks, which are not part of the name; any other name runs to the `:` or `(`.
fn split_member(body: &str) -> (String, &str) {
    let mut rest = body.trim_start_matches(' ');
    loop {
        if let Some(quoted) = rest.strip_prefix('`') {
            let end = quoted
                .find('`')
                .unwrap_or_else(|| panic!("unterminated name in {body:?}"));
            return (quoted[..end].to_string(), &quoted[end + 1..]);
        }
        let word = rest.split(' ').next().unwrap();
        if let Some(at) = word.find([':', '(']) {
            return (word[..at].to_string(), &rest[at..]);
        }
        assert!(!word.is_empty(), "no name in member line {body:?}");
        rest = rest[word.len()..].trim_start_matches(' ');
    }
}

fn parse_field_line(body: &str) -> SmaliField {
    let (name, after) = split_member(body);
    // `:type`, then ` = value` when the field has one.
    let value = after
        .split_once(" = ")
        .map(|(_, v)| v.trim_end().to_string());
    SmaliField {
        name,
        value,
        annotations: Vec::new(),
    }
}

#[test]
fn member_lines_are_split_at_the_name() {
    let f = parse_field_line("public static final NAME:Ljava/lang/String; = \"a = b\"");
    assert_eq!(
        (f.name.as_str(), f.value.as_deref()),
        ("NAME", Some("\"a = b\""))
    );
    let f = parse_field_line("public static `a b`:I = 0x5");
    assert_eq!((f.name.as_str(), f.value.as_deref()), ("a b", Some("0x5")));
    let f = parse_field_line("public ` `:J");
    assert_eq!((f.name.as_str(), f.value), (" ", None));
    assert_eq!(
        split_member("public static `m\u{2009}n`(I)I"),
        ("m\u{2009}n".to_string(), "(I)I")
    );
    assert_eq!(
        split_member("public constructor <init>()V"),
        ("<init>".to_string(), "()V")
    );
    assert_eq!(
        split_member("public ` x `()Ljava/lang/String;"),
        (" x ".to_string(), "()Ljava/lang/String;")
    );
}

fn is_debug_directive(line: &str) -> bool {
    line.starts_with(".line ")
        || line.starts_with(".local ")
        || line.starts_with(".end local")
        || line.starts_with(".restart local")
        || line == ".prologue"
        || line == ".epilogue"
        || line.starts_with(".source ")
}

fn parse_smali(text: &str) -> SmaliClass {
    let mut class = SmaliClass::default();
    let mut section = Section::None;
    let mut field: Option<SmaliField> = None;
    let mut method: Option<SmaliMethod> = None;
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let trimmed = trimmed.trim_end();
        if let Some(rest) = trimmed.strip_prefix(".class ") {
            class.descriptor = rest.split_whitespace().last().unwrap().to_string();
            continue;
        }
        if trimmed.starts_with(".annotation ") {
            let mut block = vec![trimmed.to_string()];
            for l in lines.by_ref() {
                let t = l.trim();
                block.push(t.to_string());
                if t == ".end annotation" {
                    break;
                }
            }
            if let Some(m) = method.as_mut() {
                if indent >= 8 {
                    m.param_annotations.last_mut().unwrap().push(block);
                } else {
                    m.annotations.push(block);
                }
            } else if let Some(f) = field.as_mut() {
                f.annotations.push(block);
            } else {
                class.annotations.push(block);
            }
            continue;
        }
        if method.is_none() {
            match trimmed {
                "# static fields" => section = Section::StaticFields,
                "# instance fields" => section = Section::InstanceFields,
                "# direct methods" => section = Section::DirectMethods,
                "# virtual methods" => section = Section::VirtualMethods,
                _ => {}
            }
        }
        if let Some(body) = trimmed.strip_prefix(".field ") {
            if let Some(f) = field.take() {
                push_field(&mut class, section, f);
            }
            field = Some(parse_field_line(body));
            // A field without annotations has no `.end field`.
            if lines.peek().is_none_or(|l| !l.starts_with("    ")) {
                push_field(&mut class, section, field.take().unwrap());
            }
            continue;
        }
        if trimmed == ".end field" {
            push_field(&mut class, section, field.take().unwrap());
            continue;
        }
        if let Some(body) = trimmed.strip_prefix(".method ") {
            let (name, proto) = split_member(body);
            method = Some(SmaliMethod {
                sig: name + proto,
                ..SmaliMethod::default()
            });
            continue;
        }
        if trimmed == ".end method" {
            let m = method.take().unwrap();
            match section {
                Section::DirectMethods => class.direct_methods.push(m),
                Section::VirtualMethods => class.virtual_methods.push(m),
                _ => panic!("method outside a method section"),
            }
            continue;
        }
        let Some(m) = method.as_mut() else {
            continue;
        };
        if trimmed.is_empty() || trimmed.starts_with(':') || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with(".param ") {
            m.params.push(trimmed.to_string());
            m.param_annotations.push(Vec::new());
            continue;
        }
        if is_debug_directive(trimmed) {
            m.directives.push((m.instructions, trimmed.to_string()));
            continue;
        }
        if trimmed.starts_with(".array-data")
            || trimmed.starts_with(".packed-switch")
            || trimmed.starts_with(".sparse-switch")
        {
            m.instructions += 1;
            for l in lines.by_ref() {
                if l.trim().starts_with(".end ") {
                    break;
                }
            }
            continue;
        }
        if trimmed.starts_with('.') {
            // .registers, .locals, .catch, .catchall, .end param
            continue;
        }
        m.instructions += 1;
    }
    if let Some(f) = field.take() {
        push_field(&mut class, section, f);
    }
    class
}

fn push_field(class: &mut SmaliClass, section: Section, f: SmaliField) {
    match section {
        Section::StaticFields => class.static_fields.push(f),
        Section::InstanceFields => class.instance_fields.push(f),
        _ => panic!("field {} outside a field section", f.name),
    }
}

fn smali_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            smali_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "smali") {
            out.push(path);
        }
    }
}

// ---------------------------------------------------------------------------
// Rendering ours in baksmali's syntax
// ---------------------------------------------------------------------------

/// Escapes UTF-16 units as baksmali's `writeEscapedString`/`writeEscapedChar`.
fn escape_units(units: impl Iterator<Item = u16>, out: &mut String) {
    for u in units {
        match u {
            0x20..=0x7E => {
                if u == u16::from(b'\'') || u == u16::from(b'"') || u == u16::from(b'\\') {
                    out.push('\\');
                }
                out.push(u as u8 as char);
            }
            0x0A => out.push_str("\\n"),
            0x0D => out.push_str("\\r"),
            0x09 => out.push_str("\\t"),
            _ => write!(out, "\\u{u:04x}").unwrap(),
        }
    }
}

fn quoted(s: DexStr<'_>) -> String {
    let mut out = String::from("\"");
    escape_units(s.utf16_units(), &mut out);
    out.push('"');
    out
}

/// A member or element name; baksmali backticks names holding a space
/// separator.
fn simple_name(s: DexStr<'_>) -> String {
    let text = s.to_string_lossy();
    let has_space = text.chars().any(|c| {
        matches!(
            c,
            '\u{20}' | '\u{A0}' | '\u{1680}' | '\u{2000}'
                ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
        )
    });
    if has_space {
        format!("`{text}`")
    } else {
        text.into_owned()
    }
}

fn hex_signed(v: i64) -> String {
    if v < 0 {
        format!("-0x{:x}", v.unsigned_abs())
    } else {
        format!("0x{v:x}")
    }
}

/// `Double.toString`/`Float.toString` from Rust's shortest digits: plain
/// notation for 10^-3 <= |v| < 10^7, else `d.dddE±n`.
fn java_number(sci: &str, negative: bool) -> String {
    let (mant, exp) = sci.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if digits == "0" {
        out.push_str("0.0");
    } else if (-3..7).contains(&exp) {
        if exp >= 0 {
            let int_len = exp as usize + 1;
            let mut d = digits.clone();
            while d.len() < int_len {
                d.push('0');
            }
            let (int_part, frac) = d.split_at(int_len);
            out.push_str(int_part);
            out.push('.');
            out.push_str(if frac.is_empty() { "0" } else { frac });
        } else {
            out.push_str("0.");
            for _ in 0..(-exp - 1) {
                out.push('0');
            }
            out.push_str(&digits);
        }
    } else {
        out.push_str(&digits[..1]);
        out.push('.');
        out.push_str(if digits.len() > 1 { &digits[1..] } else { "0" });
        write!(out, "E{exp}").unwrap();
    }
    out
}

fn java_double(v: f64) -> String {
    if v.is_nan() {
        "NaN".to_string()
    } else if v.is_infinite() {
        if v > 0.0 { "Infinity" } else { "-Infinity" }.to_string()
    } else {
        java_number(&format!("{:e}", v.abs()), v.is_sign_negative())
    }
}

fn java_float(v: f32) -> String {
    if v.is_nan() {
        "NaN".to_string()
    } else if v.is_infinite() {
        if v > 0.0 { "Infinity" } else { "-Infinity" }.to_string()
    } else {
        java_number(&format!("{:e}", v.abs()), v.is_sign_negative())
    }
}

fn type_text(dex: &Dex<'_>, t: TypeIdx) -> String {
    dex.type_desc(t).unwrap().to_string_lossy().into_owned()
}

fn proto_text(dex: &Dex<'_>, p: ProtoIdx) -> String {
    let proto = dex.proto(p).unwrap();
    let mut s = String::from("(");
    for t in &proto.params {
        s.push_str(&type_text(dex, t));
    }
    s.push(')');
    s.push_str(&type_text(dex, proto.return_type));
    s
}

fn field_ref(dex: &Dex<'_>, f: FieldIdx) -> String {
    let id = dex.field(f).unwrap();
    format!(
        "{}->{}:{}",
        type_text(dex, id.class),
        simple_name(dex.string(id.name).unwrap()),
        type_text(dex, id.type_)
    )
}

fn method_ref(dex: &Dex<'_>, m: MethodIdx) -> String {
    let id = dex.method(m).unwrap();
    format!(
        "{}->{}{}",
        type_text(dex, id.class),
        simple_name(dex.string(id.name).unwrap()),
        proto_text(dex, id.proto)
    )
}

/// Renders a value as one or more lines, baksmali style.
fn render_value(dex: &Dex<'_>, value: &EncodedValue<'_>, out: &mut Vec<String>) {
    match *value {
        EncodedValue::Byte(v) => out.push(format!("{}t", hex_signed(i64::from(v)))),
        EncodedValue::Short(v) => out.push(format!("{}s", hex_signed(i64::from(v)))),
        EncodedValue::Char(v) => {
            let mut s = String::from("'");
            escape_units(std::iter::once(v), &mut s);
            s.push('\'');
            out.push(s);
        }
        EncodedValue::Int(v) => out.push(hex_signed(i64::from(v))),
        EncodedValue::Long(v) => out.push(format!("{}L", hex_signed(v))),
        EncodedValue::Float(v) => out.push(format!("{}f", java_float(v))),
        EncodedValue::Double(v) => out.push(java_double(v)),
        EncodedValue::MethodType(p) => out.push(proto_text(dex, p)),
        EncodedValue::MethodHandle(h) => {
            let handle = dex.method_handle(h).unwrap();
            let target = match handle.target() {
                MethodHandleTarget::Field(f) => field_ref(dex, f),
                MethodHandleTarget::Method(m) => method_ref(dex, m),
                MethodHandleTarget::Unknown(v) => format!("unknown@{v}"),
            };
            out.push(format!("{}@{}", handle.kind, target));
        }
        EncodedValue::String(s) => out.push(quoted(dex.string(s).unwrap())),
        EncodedValue::Type(t) => out.push(type_text(dex, t)),
        EncodedValue::Field(f) => out.push(field_ref(dex, f)),
        EncodedValue::Method(m) => out.push(method_ref(dex, m)),
        EncodedValue::Enum(f) => out.push(format!(".enum {}", field_ref(dex, f))),
        EncodedValue::Array(array) => {
            let elements: Vec<EncodedValue<'_>> = array.iter().map(Result::unwrap).collect();
            if elements.is_empty() {
                out.push("{}".to_string());
                return;
            }
            out.push("{".to_string());
            for (i, element) in elements.iter().enumerate() {
                let mut lines = Vec::new();
                render_value(dex, element, &mut lines);
                if i + 1 < elements.len() {
                    lines.last_mut().unwrap().push(',');
                }
                out.extend(lines);
            }
            out.push("}".to_string());
        }
        EncodedValue::Annotation(a) => {
            out.push(format!(".subannotation {}", type_text(dex, a.type_idx)));
            render_elements(dex, &a, out);
            out.push(".end subannotation".to_string());
        }
        EncodedValue::Null => out.push("null".to_string()),
        EncodedValue::Boolean(b) => out.push(b.to_string()),
    }
}

fn render_elements(dex: &Dex<'_>, a: &EncodedAnnotation<'_>, out: &mut Vec<String>) {
    for element in a.elements() {
        let element = element.unwrap();
        let mut lines = Vec::new();
        render_value(dex, &element.value, &mut lines);
        let name = simple_name(dex.string(element.name).unwrap());
        out.push(format!("{name} = {}", lines[0]));
        out.extend(lines.into_iter().skip(1));
    }
}

fn render_annotation(dex: &Dex<'_>, a: &Annotation<'_>) -> Block {
    let mut out = vec![format!(
        ".annotation {} {}",
        a.visibility,
        type_text(dex, a.annotation.type_idx)
    )];
    render_elements(dex, &a.annotation, &mut out);
    out.push(".end annotation".to_string());
    out
}

fn render_set(dex: &Dex<'_>, set: Option<AnnotationSet<'_>>) -> Vec<Block> {
    set.map_or_else(Vec::new, |set| {
        set.iter()
            .map(|a| render_annotation(dex, &a.unwrap()))
            .collect()
    })
}

/// dexlib2's per-register local info while printing a method.
#[derive(Clone, Default)]
struct LocalInfo {
    name: Option<String>,
    type_: Option<String>,
    signature: Option<String>,
    ended: bool,
}

impl LocalInfo {
    fn is_empty(&self) -> bool {
        self.name.is_none() && self.type_.is_none() && self.signature.is_none()
    }

    /// baksmali's `LocalFormatter.writeLocal`.
    fn text(&self) -> String {
        let mut s = self.name.clone().unwrap_or_else(|| "null".to_string());
        s.push(':');
        s.push_str(self.type_.as_deref().unwrap_or("V"));
        if let Some(sig) = &self.signature {
            s.push_str(", ");
            s.push_str(sig);
        }
        s
    }
}

fn opt_string(dex: &Dex<'_>, idx: StringIdx) -> Option<String> {
    idx.is_some().then(|| quoted(dex.string(idx).unwrap()))
}

fn opt_type(dex: &Dex<'_>, idx: TypeIdx) -> Option<String> {
    idx.is_some().then(|| type_text(dex, idx))
}

fn render_method(
    dex: &Dex<'_>,
    def: &ClassDefItem,
    method: &EncodedMethod,
    param_blocks: &[Vec<Block>],
) -> SmaliMethod {
    let id = dex.method(method.method_idx).unwrap();
    let proto = dex.proto(id.proto).unwrap();
    let mut out = SmaliMethod {
        sig: format!(
            "{}{}",
            dex.string(id.name).unwrap().to_string_lossy(),
            proto_text(dex, id.proto)
        ),
        ..SmaliMethod::default()
    };
    let code = method.code_off.map(|off| dex.code(off).unwrap());
    let info = code
        .as_ref()
        .and_then(|c| c.debug_info_off)
        .map(|off| dex.debug_info(off).unwrap());
    let names: Vec<StringIdx> = info
        .as_ref()
        .map(|i| i.parameter_names().collect())
        .unwrap_or_default();
    // .param lines, numbered as baksmali numbers them.
    let mut reg = u32::from(!method.access.is_static());
    for (i, t) in proto.params.iter().enumerate() {
        let name = names.get(i).copied().filter(|n| n.is_some());
        let blocks = param_blocks.get(i).cloned().unwrap_or_default();
        if name.is_some() || !blocks.is_empty() {
            let mut line = format!(".param p{reg}");
            if let Some(name) = name {
                line.push_str(", ");
                line.push_str(&quoted(dex.string(name).unwrap()));
            }
            line.push_str("    # ");
            line.push_str(&type_text(dex, t));
            out.params.push(line);
            out.param_annotations.push(blocks);
        }
        reg += if matches!(dex.type_desc(t).unwrap().as_bytes(), [b'J' | b'D']) {
            2
        } else {
            1
        };
    }
    let Some(code) = code else {
        return out;
    };
    let mut starts: Vec<u32> = Vec::new();
    for insn in insns(code.insns) {
        match insn {
            Ok(insn) => starts.push(insn.at().0),
            Err(e) => {
                out.directives
                    .push((usize::MAX, format!("<decode error {e}>")));
                break;
            }
        }
    }
    out.instructions = starts.len();
    let Some(info) = info else {
        return out;
    };
    let regs = code.registers_size;
    let ins = code.ins_size;
    let reg_name = |r: u16| {
        if r >= regs - ins {
            format!("p{}", r - (regs - ins))
        } else {
            format!("v{r}")
        }
    };
    // dexlib2's register table: this and the parameters sit in the last
    // ins registers.
    let mut locals = vec![LocalInfo::default(); usize::from(regs)];
    let mut arg = usize::from(regs - ins);
    if !method.access.is_static() {
        locals[arg] = LocalInfo {
            name: Some("\"this\"".to_string()),
            type_: Some(type_text(dex, def.class)),
            ..LocalInfo::default()
        };
        arg += 1;
    }
    for (i, t) in proto.params.iter().enumerate() {
        if arg >= locals.len() {
            break;
        }
        locals[arg] = LocalInfo {
            name: names.get(i).copied().and_then(|n| opt_string(dex, n)),
            type_: Some(type_text(dex, t)),
            ..LocalInfo::default()
        };
        arg += if matches!(dex.type_desc(t).unwrap().as_bytes(), [b'J' | b'D']) {
            2
        } else {
            1
        };
    }
    let last = starts.last().copied();
    // (address, sort order, text), stable-sorted like baksmali's items.
    let mut items: Vec<(CodeUnit, i8, String)> = Vec::new();
    for event in info.events() {
        let event = event.unwrap();
        let addr = event.address;
        match event.kind {
            DebugEventKind::Position => {
                if last.is_none_or(|l| addr.0 > l) {
                    break;
                }
                items.push((addr, -2, format!(".line {}", event.line as i32)));
            }
            DebugEventKind::StartLocal {
                reg,
                name,
                type_,
                signature,
            } => {
                let local = LocalInfo {
                    name: opt_string(dex, name),
                    type_: opt_type(dex, type_),
                    signature: opt_string(dex, signature),
                    ended: false,
                };
                let mut text = format!(".local {}", reg_name(reg));
                if !local.is_empty() {
                    text.push_str(", ");
                    text.push_str(&local.text());
                }
                if let Some(slot) = locals.get_mut(usize::from(reg)) {
                    *slot = local;
                }
                items.push((addr, -1, text));
            }
            DebugEventKind::EndLocal { reg } => {
                let mut local = locals.get(usize::from(reg)).cloned().unwrap_or_default();
                if local.ended {
                    local = LocalInfo::default();
                } else if let Some(slot) = locals.get_mut(usize::from(reg)) {
                    slot.ended = true;
                }
                let mut text = format!(".end local {}", reg_name(reg));
                if !local.is_empty() {
                    text.push_str("    # ");
                    text.push_str(&local.text());
                }
                items.push((addr, -1, text));
            }
            DebugEventKind::RestartLocal { reg } => {
                let local = locals.get(usize::from(reg)).cloned().unwrap_or_default();
                if let Some(slot) = locals.get_mut(usize::from(reg)) {
                    slot.ended = false;
                }
                let mut text = format!(".restart local {}", reg_name(reg));
                if !local.is_empty() {
                    text.push_str("    # ");
                    text.push_str(&local.text());
                }
                items.push((addr, -1, text));
            }
            DebugEventKind::PrologueEnd | DebugEventKind::EpilogueBegin => {
                items.push((addr, -4, ".prologue".to_string()));
            }
            DebugEventKind::SetFile(name) => {
                let text = match opt_string(dex, name) {
                    Some(s) => format!(".source {s}"),
                    None => ".source".to_string(),
                };
                items.push((addr, -3, text));
            }
        }
    }
    items.sort_by_key(|(addr, order, _)| (*addr, *order));
    for (addr, _, text) in items {
        let index = starts.partition_point(|&s| s < addr.0);
        out.directives.push((index, text));
    }
    out
}

/// `name:type` of every own static field that `<clinit>` writes with an
/// `sput`, as baksmali's `findFieldsSetInStaticConstructor` collects them.
fn fields_set_in_clinit(dex: &Dex<'_>, def: &ClassDefItem) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Some(data) = dex.class_data(def).unwrap() else {
        return out;
    };
    for method in data.direct_methods() {
        let method = method.unwrap();
        let id = dex.method(method.method_idx).unwrap();
        if dex.string(id.name).unwrap() != "<clinit>" {
            continue;
        }
        let Some(off) = method.code_off else {
            continue;
        };
        let code = dex.code(off).unwrap();
        for insn in insns(code.insns) {
            let Ok(insn) = insn else { break };
            if !insn.name().starts_with("sput") {
                continue;
            }
            let Some((RefKind::Field, idx)) = insn.index() else {
                continue;
            };
            let field = dex.field(FieldIdx(idx)).unwrap();
            if field.class == def.class {
                out.insert(format!(
                    "{}:{}",
                    dex.string(field.name).unwrap().to_string_lossy(),
                    type_text(dex, field.type_)
                ));
            }
        }
    }
    out
}

/// dexlib2's `EncodedValueUtils.isDefaultValue`: zero (of either sign),
/// `false` or `null`.
fn is_java_default(value: &EncodedValue<'_>) -> bool {
    match *value {
        EncodedValue::Float(v) => v == 0.0,
        EncodedValue::Double(v) => v == 0.0,
        _ => value.is_default(),
    }
}

fn render_class(dex: &Dex<'_>, def: &ClassDefItem) -> SmaliClass {
    let dir = dex.annotations_directory(def).unwrap();
    let set_in_clinit = fields_set_in_clinit(dex, def);
    let mut class = SmaliClass {
        descriptor: type_text(dex, def.class),
        ..SmaliClass::default()
    };
    if let Some(dir) = &dir {
        class.annotations = render_set(dex, dir.class_annotations().unwrap());
    }
    let Some(data) = dex.class_data(def).unwrap() else {
        return class;
    };
    let values: Vec<EncodedValue<'_>> = dex
        .static_values(def)
        .unwrap()
        .map(|a| a.iter().map(Result::unwrap).collect())
        .unwrap_or_default();
    for (i, field) in data.static_fields().enumerate() {
        let field = field.unwrap();
        let id = dex.field(field.field_idx).unwrap();
        let name = dex.string(id.name).unwrap().to_string_lossy().into_owned();
        // A static final field that <clinit> assigns keeps a default
        // placeholder in static_values, which baksmali does not print.
        let hidden = field.access.is_static()
            && field.access.is_final()
            && set_in_clinit.contains(&format!("{name}:{}", type_text(dex, id.type_)));
        let value = values
            .get(i)
            .filter(|v| !(hidden && is_java_default(v)))
            .map(|v| {
                let mut lines = Vec::new();
                render_value(dex, v, &mut lines);
                lines.join("\n")
            });
        class.static_fields.push(SmaliField {
            name,
            value,
            annotations: dir
                .as_ref()
                .map(|d| render_set(dex, d.field_annotation_set(field.field_idx).unwrap()))
                .unwrap_or_default(),
        });
    }
    for field in data.instance_fields() {
        let field = field.unwrap();
        let id = dex.field(field.field_idx).unwrap();
        class.instance_fields.push(SmaliField {
            name: dex.string(id.name).unwrap().to_string_lossy().into_owned(),
            value: None,
            annotations: dir
                .as_ref()
                .map(|d| render_set(dex, d.field_annotation_set(field.field_idx).unwrap()))
                .unwrap_or_default(),
        });
    }
    for (list, virtual_) in [
        (data.direct_methods(), false),
        (data.virtual_methods(), true),
    ] {
        for method in list {
            let method = method.unwrap();
            let param_blocks: Vec<Vec<Block>> = dir
                .as_ref()
                .and_then(|d| d.parameter_annotation_list(method.method_idx).unwrap())
                .map(|list| {
                    list.iter()
                        .map(|set| render_set(dex, set.unwrap()))
                        .collect()
                })
                .unwrap_or_default();
            let mut m = render_method(dex, def, &method, &param_blocks);
            if let Some(d) = &dir {
                m.annotations =
                    render_set(dex, d.method_annotation_set(method.method_idx).unwrap());
            }
            if virtual_ {
                class.virtual_methods.push(m);
            } else {
                class.direct_methods.push(m);
            }
        }
    }
    class
}

// ---------------------------------------------------------------------------
// Comparison
// ---------------------------------------------------------------------------

struct Report {
    checks: usize,
    mismatches: Vec<String>,
}

impl Report {
    fn check<T: PartialEq + std::fmt::Debug>(&mut self, what: &str, expected: &T, actual: &T) {
        self.checks += 1;
        if expected != actual {
            self.mismatches.push(format!(
                "{what}:\n  expected: {expected:?}\n  actual:   {actual:?}"
            ));
        }
    }
}

fn compare_fields(report: &mut Report, ctx: &str, expected: &[SmaliField], actual: &[SmaliField]) {
    report.check(
        &format!("{ctx}: field names"),
        &expected.iter().map(|f| f.name.clone()).collect::<Vec<_>>(),
        &actual.iter().map(|f| f.name.clone()).collect::<Vec<_>>(),
    );
    for (e, a) in expected.iter().zip(actual) {
        report.check(
            &format!("{ctx}: field {} value", e.name),
            &e.value,
            &a.value,
        );
        report.check(
            &format!("{ctx}: field {} annotations", e.name),
            &e.annotations,
            &a.annotations,
        );
    }
}

fn compare_methods(
    report: &mut Report,
    ctx: &str,
    expected: &[SmaliMethod],
    actual: &[SmaliMethod],
) {
    report.check(
        &format!("{ctx}: method signatures"),
        &expected.iter().map(|m| m.sig.clone()).collect::<Vec<_>>(),
        &actual.iter().map(|m| m.sig.clone()).collect::<Vec<_>>(),
    );
    for (e, a) in expected.iter().zip(actual) {
        let m = format!("{ctx}: method {}", e.sig);
        report.check(&format!("{m} params"), &e.params, &a.params);
        report.check(
            &format!("{m} parameter annotations"),
            &e.param_annotations,
            &a.param_annotations,
        );
        report.check(&format!("{m} annotations"), &e.annotations, &a.annotations);
        report.check(
            &format!("{m} instruction count"),
            &e.instructions,
            &a.instructions,
        );
        report.check(
            &format!("{m} debug directives"),
            &e.directives,
            &a.directives,
        );
    }
}

#[test]
fn annotations_values_and_debug_directives_match_baksmali() {
    let mut report = Report {
        checks: 0,
        mismatches: Vec::new(),
    };
    let mut fixtures = 0;
    let mut classes = 0;
    for f in dex_fixtures() {
        if f.name.starts_with("external-") {
            continue;
        }
        let Some(dir) = f.baksmali_ref() else {
            panic!("{}: no baksmali reference", f.name);
        };
        let mut files = Vec::new();
        smali_files(&dir, &mut files);
        let mut oracle: BTreeMap<String, SmaliClass> = BTreeMap::new();
        for path in files {
            let text = std::fs::read_to_string(&path).unwrap();
            let class = parse_smali(&text);
            assert!(
                !class.descriptor.is_empty(),
                "{}: no .class line",
                path.display()
            );
            oracle.insert(class.descriptor.clone(), class);
        }
        let bytes = f.bytes();
        let dex = Dex::open(&bytes).unwrap();
        let mut seen = 0;
        for def in &dex.class_defs() {
            let ours = render_class(&dex, &def);
            let ctx = format!("{} {}", f.name, ours.descriptor);
            let Some(expected) = oracle.get(&ours.descriptor) else {
                report.mismatches.push(format!("{ctx}: no .smali file"));
                continue;
            };
            seen += 1;
            report.check(
                &format!("{ctx}: class annotations"),
                &expected.annotations,
                &ours.annotations,
            );
            compare_fields(
                &mut report,
                &format!("{ctx} static"),
                &expected.static_fields,
                &ours.static_fields,
            );
            compare_fields(
                &mut report,
                &format!("{ctx} instance"),
                &expected.instance_fields,
                &ours.instance_fields,
            );
            compare_methods(
                &mut report,
                &format!("{ctx} direct"),
                &expected.direct_methods,
                &ours.direct_methods,
            );
            compare_methods(
                &mut report,
                &format!("{ctx} virtual"),
                &expected.virtual_methods,
                &ours.virtual_methods,
            );
            classes += 1;
        }
        assert_eq!(seen, oracle.len(), "{}: classes vs .smali files", f.name);
        fixtures += 1;
    }
    let matched = report.checks - report.mismatches.len();
    println!(
        "baksmali oracle: {fixtures} fixtures, {classes} classes, {matched}/{} checks matched \
         ({:.2}%)",
        report.checks,
        100.0 * matched as f64 / report.checks as f64
    );
    assert!(
        fixtures >= 60 && classes >= 400,
        "{fixtures} fixtures, {classes} classes"
    );
    assert!(
        report.mismatches.is_empty(),
        "{} mismatches:\n{}",
        report.mismatches.len(),
        report.mismatches.join("\n")
    );
}

#[test]
fn java_number_formatting_matches_the_jdk() {
    assert_eq!(java_double(273.15), "273.15");
    assert_eq!(java_double(7.5), "7.5");
    assert_eq!(java_double(1.0), "1.0");
    assert_eq!(java_double(-2.5e10), "-2.5E10");
    assert_eq!(java_double(1e7), "1.0E7");
    assert_eq!(java_double(9_999_999.0), "9999999.0");
    assert_eq!(java_double(0.001), "0.001");
    assert_eq!(java_double(1e-4), "1.0E-4");
    assert_eq!(java_double(-0.0), "-0.0");
    assert_eq!(java_double(0.0), "0.0");
    assert_eq!(java_double(f64::NAN), "NaN");
    assert_eq!(java_double(f64::NEG_INFINITY), "-Infinity");
    assert_eq!(java_double(123_456.789), "123456.789");
    assert_eq!(java_double(1.0E-3), "0.001");
    assert_eq!(java_float(1.25), "1.25");
    assert_eq!(java_float(6.5), "6.5");
    assert_eq!(java_float(-1.5), "-1.5");
    assert_eq!(java_float(0.1), "0.1");
    assert_eq!(java_float(1e10), "1.0E10");
    assert_eq!(java_float(f32::INFINITY), "Infinity");
    assert_eq!(hex_signed(-128), "-0x80");
    assert_eq!(hex_signed(i64::MIN), "-0x8000000000000000");
    assert_eq!(hex_signed(0x7FFF), "0x7fff");
}
