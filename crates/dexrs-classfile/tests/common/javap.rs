//! The javap oracle: run `javap -p -s -v` over many class files per JVM,
//! parse what it prints, and compare it with what `dexrs-classfile` reads.
//!
//! Only forms that javap prints without pretty-printing are compared, so
//! that the comparison checks the reader and not a reimplementation of
//! javap's type printer:
//!
//! - the version, the access flags as their hexadecimal value, `this_class`
//!   and `super_class` with their indices and names, and the four counts;
//! - every constant pool entry: its tag and, as javap prints them, its
//!   index operands or its value (strings escaped as javap escapes them,
//!   floating-point values parsed back and compared by bits);
//! - the superinterfaces named in the declaration line (with generic
//!   arguments removed when a `Signature` printed it);
//! - per field and method, in file order: the name in the declaration line,
//!   the descriptor, the flags, `Signature` (index and text),
//!   `ConstantValue`, `Exceptions`, `MethodParameters` rows,
//!   `AnnotationDefault` and every annotation and parameter annotation in
//!   javap's raw index form (`#12(#13=s#14,#15=[e#16.#17])`);
//! - the class attributes `Signature`, `InnerClasses` (flags as javap's
//!   modifier words, indices), `EnclosingMethod` (indices), `NestHost`,
//!   `NestMembers`, `PermittedSubclasses` (names), `Record` (per component
//!   the name, descriptor, `Signature` and annotations) and the class
//!   annotations;
//! - that javap prints each of these attributes exactly when the reader
//!   decodes one.
//!
//! Code, type annotations, `BootstrapMethods`, `SourceFile` and the module
//! attributes are javap's business only.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use dexrs_classfile::{
    CfAnnotation, CfElementValue, ClassFile, CpEntry, CpTag, CpUtf8, CpValue, JvmAccess,
};

use super::{ClassEntry, Jdk};

/// The javap options: UTF-8 output whatever the locale, a quick-starting
/// JVM, and the declarations in full.
pub const JAVAP_ARGS: &[&str] = &[
    "-J-Dstdout.encoding=UTF-8",
    "-J-Dfile.encoding=UTF-8",
    "-J-XX:+UseSerialGC",
    "-J-XX:TieredStopAtLevel=1",
    "-J-Xshare:auto",
    "-p",
    "-s",
    "-v",
];

/// What a run compared and found.
#[derive(Debug, Default, Clone)]
pub struct Summary {
    /// Class files given.
    pub classes: usize,
    /// Class files the reader read.
    pub parsed: usize,
    /// Class files javap printed.
    pub javap_printed: usize,
    /// Classes compared with no difference.
    pub agreed: usize,
    /// Constant pool entries compared.
    pub pool_entries: usize,
    /// Fields compared.
    pub fields: usize,
    /// Methods compared.
    pub methods: usize,
    /// Annotations compared (class, member, parameter, component, nested
    /// ones counted once with their outermost annotation).
    pub annotations: usize,
    /// Individual comparisons made.
    pub checks: usize,
    /// One line per difference, prefixed with the class.
    pub differences: Vec<String>,
    /// Classes with at least one difference.
    pub disagreeing: usize,
    /// Classes the reader rejected, with the error.
    pub reader_errors: Vec<String>,
    /// Classes javap printed nothing for, with its error output.
    pub javap_errors: Vec<String>,
    /// Wall time spent waiting for javap, summed over workers.
    pub javap_time: Duration,
    /// Wall time spent parsing javap's output and comparing.
    pub compare_time: Duration,
}

impl Summary {
    fn merge(&mut self, o: Self) {
        self.classes += o.classes;
        self.parsed += o.parsed;
        self.javap_printed += o.javap_printed;
        self.agreed += o.agreed;
        self.pool_entries += o.pool_entries;
        self.fields += o.fields;
        self.methods += o.methods;
        self.annotations += o.annotations;
        self.checks += o.checks;
        self.differences.extend(o.differences);
        self.disagreeing += o.disagreeing;
        self.reader_errors.extend(o.reader_errors);
        self.javap_errors.extend(o.javap_errors);
        self.javap_time += o.javap_time;
        self.compare_time += o.compare_time;
    }

    /// A multi-line report of the counts and the first differences.
    pub fn report(&self, label: &str) -> String {
        let mut s = String::new();
        let _ = writeln!(
            s,
            "{label}: {} classes, {} read, {} printed by javap, {} agree, {} disagree; \
             compared {} pool entries, {} fields, {} methods, {} annotations ({} checks); \
             javap {:.1}s, compare {:.1}s",
            self.classes,
            self.parsed,
            self.javap_printed,
            self.agreed,
            self.disagreeing,
            self.pool_entries,
            self.fields,
            self.methods,
            self.annotations,
            self.checks,
            self.javap_time.as_secs_f64(),
            self.compare_time.as_secs_f64(),
        );
        for e in self.reader_errors.iter().take(20) {
            let _ = writeln!(s, "  reader error: {e}");
        }
        for e in self.javap_errors.iter().take(20) {
            let _ = writeln!(s, "  javap error: {e}");
        }
        for d in self.differences.iter().take(60) {
            let _ = writeln!(s, "  difference: {d}");
        }
        if self.differences.len() > 60 {
            let _ = writeln!(s, "  ... {} more differences", self.differences.len() - 60);
        }
        s
    }

    /// Whether everything javap printed agrees and both sides read every
    /// class.
    pub fn clean(&self) -> bool {
        self.differences.is_empty()
            && self.reader_errors.is_empty()
            && self.javap_errors.is_empty()
            && self.agreed == self.classes
    }
}

/// Runs javap over `entries` in batches of `batch` files, `workers` JVMs at
/// a time, writing the class files under `scratch`, and compares each
/// class.
pub fn run(
    jdk: &Jdk,
    entries: &[ClassEntry],
    batch: usize,
    workers: usize,
    scratch: &Path,
) -> Summary {
    let batches: Vec<&[ClassEntry]> = entries.chunks(batch.max(1)).collect();
    let next = AtomicUsize::new(0);
    let total = Mutex::new(Summary::default());
    std::thread::scope(|scope| {
        for _ in 0..workers.max(1).min(batches.len().max(1)) {
            scope.spawn(|| {
                loop {
                    let b = next.fetch_add(1, Ordering::Relaxed);
                    let Some(chunk) = batches.get(b) else {
                        break;
                    };
                    let dir = scratch.join(format!("batch-{b}"));
                    let s = run_batch(jdk, chunk, None, &dir);
                    let _ = std::fs::remove_dir_all(&dir);
                    total.lock().unwrap().merge(s);
                }
            });
        }
    });
    total.into_inner().unwrap()
}

/// Runs one javap over `entries` but gives the reader `reader[i]` in place
/// of `entries[i]`: the oracle's own check that a difference is found.
pub fn run_crossed(
    jdk: &Jdk,
    entries: &[ClassEntry],
    reader: &[Vec<u8>],
    scratch: &Path,
) -> Summary {
    assert_eq!(entries.len(), reader.len());
    let s = run_batch(jdk, entries, Some(reader), scratch);
    let _ = std::fs::remove_dir_all(scratch);
    s
}

/// Writes `chunk` to `dir`, runs one javap over it and compares each class
/// with what the reader reads from it, or from `reader[i]` when given.
fn run_batch(jdk: &Jdk, chunk: &[ClassEntry], reader: Option<&[Vec<u8>]>, dir: &Path) -> Summary {
    let mut s = Summary {
        classes: chunk.len(),
        ..Summary::default()
    };
    std::fs::create_dir_all(dir).unwrap();
    let paths: Vec<PathBuf> = chunk
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let p = dir.join(format!("{i}.class"));
            std::fs::write(&p, &e.bytes).unwrap();
            p
        })
        .collect();
    let started = Instant::now();
    let out = Command::new(&jdk.javap)
        .args(JAVAP_ARGS)
        .args(&paths)
        .env("LC_ALL", "C.UTF-8")
        .output()
        .unwrap_or_else(|e| panic!("cannot run {}: {e}", jdk.javap.display()));
    s.javap_time = started.elapsed();
    let started = Instant::now();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let mut printed: HashMap<usize, Vec<&str>> = HashMap::new();
    let mut current: Option<usize> = None;
    for line in stdout.lines() {
        if let Some(path) = line.strip_prefix("Classfile ") {
            current = Path::new(path)
                .file_stem()
                .and_then(|n| n.to_str())
                .and_then(|n| n.parse().ok());
            if let Some(i) = current {
                printed.insert(i, vec![line]);
            }
            continue;
        }
        if let Some(lines) = current.and_then(|i| printed.get_mut(&i)) {
            lines.push(line);
        }
    }
    for (i, entry) in chunk.iter().enumerate() {
        let label = format!("{}:{}", entry.corpus, entry.name);
        let bytes = reader.and_then(|r| r.get(i)).unwrap_or(&entry.bytes);
        let parsed = ClassFile::parse(bytes);
        if parsed.is_ok() {
            s.parsed += 1;
        }
        let Some(lines) = printed.get(&i) else {
            let why = stderr
                .lines()
                .find(|l| l.contains(&format!("/{i}.class")))
                .unwrap_or("no output");
            s.javap_errors.push(format!("{label}: {why}"));
            if let Err(e) = parsed {
                s.reader_errors.push(format!("{label}: {e}"));
            }
            continue;
        };
        s.javap_printed += 1;
        let cf = match parsed {
            Ok(cf) => cf,
            Err(e) => {
                s.reader_errors.push(format!("{label}: {e}"));
                continue;
            }
        };
        let text = JClass::parse(lines);
        let mut cmp = Cmp::new(label);
        cmp.class(&cf, &text);
        s.checks += cmp.checks;
        s.pool_entries += cmp.pool_entries;
        s.fields += cf.fields().len();
        s.methods += cf.methods().len();
        s.annotations += cmp.annotations;
        if cmp.diffs.is_empty() {
            s.agreed += 1;
        } else {
            s.disagreeing += 1;
            s.differences.extend(cmp.diffs);
        }
    }
    s.compare_time = started.elapsed();
    s
}

// ---------------------------------------------------------------------------
// javap's output, split into blocks.

/// The number of leading spaces.
fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// `line` without its first `n` spaces (or all of them, if fewer).
fn strip(line: &str, n: usize) -> &str {
    &line[indent(line).min(n)..]
}

/// A line at some indentation and the lines below it that are indented
/// deeper (or blank).
#[derive(Debug, Clone, Default)]
struct Block<'t> {
    head: &'t str,
    body: Vec<&'t str>,
}

impl<'t> Block<'t> {
    /// For an attribute header `Name: rest`, the name and the rest.
    fn attr(&self) -> (&'t str, &'t str) {
        match self.head.split_once(':') {
            Some((n, r)) => (n, r.trim_start()),
            None => (self.head, ""),
        }
    }

    /// The body lines at exactly indentation `n`, without it.
    fn at(&self, n: usize) -> impl Iterator<Item = &'t str> + '_ {
        self.body
            .iter()
            .filter(move |l| !l.trim().is_empty() && indent(l) == n)
            .map(move |l| &l[n..])
    }
}

/// Splits `lines` into blocks headed by the lines at indentation `n`.
fn blocks<'t>(lines: &[&'t str], n: usize) -> Vec<Block<'t>> {
    let mut out: Vec<Block<'t>> = Vec::new();
    for &line in lines {
        if !line.trim().is_empty() && indent(line) == n {
            out.push(Block {
                head: &line[n..],
                body: Vec::new(),
            });
        } else if let Some(b) = out.last_mut() {
            b.body.push(line);
        }
    }
    out
}

/// Attribute blocks by name; javap prints one block per attribute.
fn by_name<'b, 't>(attrs: &'b [Block<'t>]) -> HashMap<&'t str, Vec<&'b Block<'t>>> {
    let mut map: HashMap<&'t str, Vec<&'b Block<'t>>> = HashMap::new();
    for a in attrs {
        map.entry(a.attr().0).or_default().push(a);
    }
    map
}

/// One class as javap printed it.
#[derive(Debug, Default)]
struct JClass<'t> {
    /// The declaration line (`public class A extends B implements C`).
    header: &'t str,
    /// `minor version`, `flags`, `this_class`, ... lines, by key.
    info: HashMap<&'t str, &'t str>,
    /// The constant pool lines.
    pool: Vec<&'t str>,
    /// Fields then methods: declaration line and attribute blocks.
    members: Vec<(&'t str, Vec<Block<'t>>)>,
    /// The class attributes.
    attrs: Vec<Block<'t>>,
}

impl<'t> JClass<'t> {
    fn parse(lines: &[&'t str]) -> Self {
        let mut c = Self::default();
        let mut i = 1;
        // Preamble at indentation 2, then the declaration line.
        while let Some(l) = lines.get(i) {
            i += 1;
            if indent(l) == 0 && !l.is_empty() {
                c.header = l;
                break;
            }
        }
        while let Some(l) = lines.get(i) {
            if *l == "Constant pool:" {
                i += 1;
                break;
            }
            if let Some((k, v)) = l.trim_start().split_once(':') {
                c.info.insert(k, v.trim_start());
            }
            i += 1;
        }
        while let Some(l) = lines.get(i) {
            i += 1;
            if *l == "{" {
                break;
            }
            c.pool.push(l);
        }
        let start = i;
        while let Some(l) = lines.get(i) {
            if *l == "}" {
                break;
            }
            i += 1;
        }
        let members = lines.get(start..i).unwrap_or_default();
        c.members = blocks(members, 2)
            .into_iter()
            .map(|b| (b.head, blocks(&b.body, 4)))
            .collect();
        c.attrs = blocks(lines.get(i + 1..).unwrap_or_default(), 0);
        c
    }
}

// ---------------------------------------------------------------------------
// Rendering what the reader read the way javap prints it.

/// The UTF-16 units of `s`, or `None` when they do not decode.
fn units(s: CpUtf8<'_>) -> Option<Vec<u16>> {
    s.utf16().collect::<Result<Vec<_>, _>>().ok()
}

/// Java's `String` of `units` printed to a UTF-8 stream: a lone surrogate
/// becomes `?`, as the JDK's encoder writes it. `escape` applies javap's
/// escapes for `Utf8` constants first.
fn java_string(units: &[u16], escape: bool) -> String {
    let mut out = String::with_capacity(units.len());
    for r in char::decode_utf16(units.iter().copied()) {
        let c = r.unwrap_or('?');
        if !escape {
            out.push(c);
            continue;
        }
        match c {
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            '"' => out.push_str("\\\""),
            '\'' => out.push_str("\\'"),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) <= 0x1F || (0x7F..=0x9F).contains(&(c as u32)) => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

/// javap's `stringValue` of a `Utf8` entry.
fn escaped(s: CpUtf8<'_>) -> String {
    units(s).map_or_else(|| "<undecodable>".into(), |u| java_string(&u, true))
}

/// The string as javap prints it unescaped (descriptors, signatures, names).
fn raw(s: CpUtf8<'_>) -> String {
    units(s).map_or_else(|| "<undecodable>".into(), |u| java_string(&u, false))
}

/// javap drops trailing spaces from every line.
fn trim_end_spaces(s: &str) -> &str {
    s.trim_end_matches(' ')
}

/// Undoes javap's `checkName` quoting of a class name.
fn unquote(name: &str) -> String {
    let Some(inner) = name
        .strip_prefix('"')
        .and_then(|n| n.strip_suffix('"'))
        .filter(|_| name.len() >= 2)
    else {
        return name.to_owned();
    };
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(c) => out.push(c),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// javap's raw (index) form of an element value.
fn raw_value(v: &CfElementValue<'_>) -> String {
    match v {
        CfElementValue::Const { tag, index, .. } => format!("{tag}#{}", index.0),
        CfElementValue::Enum {
            type_descriptor,
            const_name,
        } => format!("e#{}.#{}", type_descriptor.index().0, const_name.index().0),
        CfElementValue::Class { return_descriptor } => {
            format!("c#{}", return_descriptor.index().0)
        }
        CfElementValue::Annotation(a) => format!("@{}", raw_annotation(a)),
        CfElementValue::Array(vs) => {
            let inner: Vec<String> = vs.iter().map(raw_value).collect();
            format!("[{}]", inner.join(","))
        }
        _ => "<unknown element value>".into(),
    }
}

/// javap's raw (index) form of an annotation.
fn raw_annotation(a: &CfAnnotation<'_>) -> String {
    let pairs: Vec<String> = a
        .elements
        .iter()
        .map(|p| format!("#{}={}", p.name.index().0, raw_value(&p.value)))
        .collect();
    format!("#{}({})", a.type_descriptor.index().0, pairs.join(","))
}

/// The flags of an `InnerClasses` entry as javap's modifier words.
fn inner_modifiers(access: JvmAccess) -> String {
    let mut s = String::new();
    for (flag, word) in [
        (JvmAccess::PUBLIC, "public"),
        (JvmAccess::PRIVATE, "private"),
        (JvmAccess::PROTECTED, "protected"),
        (JvmAccess::STATIC, "static"),
        (JvmAccess::FINAL, "final"),
        (JvmAccess::ABSTRACT, "abstract"),
    ] {
        if !access.contains(flag) {
            continue;
        }
        if flag == JvmAccess::ABSTRACT && access.contains(JvmAccess::INTERFACE) {
            continue;
        }
        s.push_str(word);
        s.push(' ');
    }
    s
}

/// Parses a javap floating-point value without its suffix.
fn parse_f64(text: &str) -> Option<f64> {
    text.parse().ok()
}

// ---------------------------------------------------------------------------
// The comparison.

struct Cmp {
    label: String,
    diffs: Vec<String>,
    checks: usize,
    pool_entries: usize,
    annotations: usize,
}

impl Cmp {
    fn new(label: String) -> Self {
        Self {
            label,
            diffs: Vec::new(),
            checks: 0,
            pool_entries: 0,
            annotations: 0,
        }
    }

    fn diff(&mut self, what: impl std::fmt::Display) {
        if self.diffs.len() < 20 {
            self.diffs.push(format!("{}: {what}", self.label));
        }
    }

    /// Records one comparison of `want` (the reader) with `got` (javap).
    fn eq(&mut self, what: &str, want: &str, got: &str) {
        self.checks += 1;
        if want != got {
            self.diff(format_args!("{what}: reader {want:?}, javap {got:?}"));
        }
    }

    fn class(&mut self, cf: &ClassFile<'_>, j: &JClass<'_>) {
        let info = |k: &str| j.info.get(k).copied().unwrap_or("<missing>");
        self.eq(
            "minor version",
            &cf.minor_version().to_string(),
            info("minor version"),
        );
        self.eq(
            "major version",
            &cf.major_version().to_string(),
            info("major version"),
        );
        self.eq(
            "flags",
            &format!("(0x{:04x})", cf.access().bits()),
            first_word(info("flags")),
        );
        let this = cf.this_class();
        self.eq(
            "this_class",
            &format!("#{} // {}", this.index.0, raw(this.name)),
            &squeeze(info("this_class")),
        );
        let sup = cf.super_class().map_or_else(
            || "#0".to_owned(),
            |s| format!("#{} // {}", s.index.0, raw(s.name)),
        );
        self.eq("super_class", &sup, &squeeze(info("super_class")));
        self.eq(
            "counts",
            &format!(
                "{}, fields: {}, methods: {}, attributes: {}",
                cf.interfaces().len(),
                cf.fields().len(),
                cf.methods().len(),
                cf.attributes().len()
            ),
            info("interfaces"),
        );
        self.pool(cf, j);
        self.interfaces(cf, j);
        self.members(cf, j);
        self.class_attributes(cf, j);
    }

    fn pool(&mut self, cf: &ClassFile<'_>, j: &JClass<'_>) {
        let pool = cf.pool();
        let mut seen = 0usize;
        let mut lines = j.pool.iter();
        for (index, entry) in pool.entries() {
            seen += 1;
            self.pool_entries += 1;
            let Some(line) = lines.next() else {
                self.diff(format_args!("pool entry #{} missing from javap", index.0));
                return;
            };
            let Some((jindex, after)) = line.trim_start().split_once(" = ") else {
                self.diff(format_args!("unparsed pool line {line:?}"));
                return;
            };
            self.eq("pool index", &format!("#{}", index.0), jindex);
            let jtag = after.split(' ').next().unwrap_or("");
            // javap 25 names Module and Package entries "Unknown"; older
            // javap names them.
            let tag_name = match entry.tag() {
                CpTag::Module | CpTag::Package if jtag == "Unknown" => "Unknown",
                t => t.name(),
            };
            self.eq("pool tag", tag_name, jtag);
            let value = after.get(19..).unwrap_or("");
            let operand = value.split_whitespace().next().unwrap_or("");
            let what = format!("pool #{}", index.0);
            match entry {
                CpEntry::Utf8(s) => {
                    self.eq(&what, trim_end_spaces(&escaped(s)), value);
                }
                CpEntry::Integer(v) => self.eq(&what, &v.to_string(), value),
                CpEntry::Long(v) => self.eq(&what, &format!("{v}l"), value),
                CpEntry::Float(v) => {
                    let got = value.strip_suffix('f').and_then(parse_f64);
                    self.float(&what, f64::from(v), v.is_nan(), got, value, true);
                }
                CpEntry::Double(v) => {
                    let got = value.strip_suffix('d').and_then(parse_f64);
                    self.float(&what, v, v.is_nan(), got, value, false);
                }
                CpEntry::Class { name: i }
                | CpEntry::String { string: i }
                | CpEntry::MethodType { descriptor: i }
                | CpEntry::Module { name: i }
                | CpEntry::Package { name: i } => self.eq(&what, &format!("#{}", i.0), operand),
                CpEntry::Fieldref {
                    class,
                    name_and_type,
                }
                | CpEntry::Methodref {
                    class,
                    name_and_type,
                }
                | CpEntry::InterfaceMethodref {
                    class,
                    name_and_type,
                } => self.eq(
                    &what,
                    &format!("#{}.#{}", class.0, name_and_type.0),
                    operand,
                ),
                CpEntry::NameAndType { name, descriptor } => {
                    self.eq(&what, &format!("#{}:#{}", name.0, descriptor.0), operand);
                }
                CpEntry::MethodHandle { kind, reference } => self.eq(
                    &what,
                    &format!("{}:#{}", kind.as_u8(), reference.0),
                    operand,
                ),
                CpEntry::Dynamic {
                    bootstrap_method,
                    name_and_type,
                }
                | CpEntry::InvokeDynamic {
                    bootstrap_method,
                    name_and_type,
                } => self.eq(
                    &what,
                    &format!("#{bootstrap_method}:#{}", name_and_type.0),
                    operand,
                ),
                _ => self.diff(format_args!("{what}: entry kind unknown to the oracle")),
            }
        }
        let extra = lines.count();
        if extra > 0 {
            self.diff(format_args!(
                "javap lists {extra} more pool entries than the reader's {seen}"
            ));
        }
    }

    fn float(
        &mut self,
        what: &str,
        want: f64,
        nan: bool,
        got: Option<f64>,
        text: &str,
        single: bool,
    ) {
        self.checks += 1;
        let same = match got {
            Some(g) if nan => g.is_nan(),
            Some(g) if single => (g as f32).to_bits() == (want as f32).to_bits(),
            Some(g) => g.to_bits() == want.to_bits(),
            None => false,
        };
        if !same {
            self.diff(format_args!("{what}: reader {want:e}, javap {text:?}"));
        }
    }

    fn interfaces(&mut self, cf: &ClassFile<'_>, j: &JClass<'_>) {
        if cf.access().contains(JvmAccess::MODULE) {
            return;
        }
        let generic = cf.signature().is_some();
        let header = strip_generics(j.header);
        let keyword = if cf.access().contains(JvmAccess::INTERFACE) {
            " extends "
        } else {
            " implements "
        };
        let listed: Vec<String> = header
            .split_once(keyword)
            .map(|(_, list)| {
                list.split(',')
                    .map(|n| n.trim().to_owned())
                    .filter(|n| !n.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let norm = |s: &str| {
            let s = s.replace('/', ".");
            if generic { s.replace('$', ".") } else { s }
        };
        let want: Vec<String> = cf.interfaces().iter().map(|i| norm(&raw(i.name))).collect();
        let got: Vec<String> = listed.iter().map(|n| norm(n)).collect();
        self.eq("interfaces", &want.join(","), &got.join(","));
    }

    fn members(&mut self, cf: &ClassFile<'_>, j: &JClass<'_>) {
        let total = cf.fields().len() + cf.methods().len();
        if j.members.len() != total {
            self.diff(format_args!(
                "javap prints {} members, the reader has {total}",
                j.members.len()
            ));
            return;
        }
        let this_java = raw(cf.name()).replace('/', ".");
        for (f, (decl, attrs)) in cf.fields().iter().zip(&j.members) {
            let what = format!("field {}", raw(f.name));
            self.checks += 1;
            if !decl.ends_with(&format!(" {};", raw(f.name))) {
                self.diff(format_args!("{what}: declaration {decl:?}"));
            }
            let a = by_name(attrs);
            self.common(&what, &a, f.descriptor, f.access, f.signature);
            self.annotation_lists(
                &what,
                &a,
                f.visible_annotations.as_deref(),
                f.invisible_annotations.as_deref(),
                6,
            );
            match (&f.constant_value, a.get("ConstantValue")) {
                (None, None) => {}
                (Some(c), Some(b)) => {
                    let got = b[0].attr().1;
                    self.constant(&what, c.value, got);
                }
                (want, got) => self.diff(format_args!(
                    "{what}: ConstantValue reader {}, javap {}",
                    want.is_some(),
                    got.is_some()
                )),
            }
        }
        for (m, (decl, attrs)) in cf.methods().iter().zip(&j.members[cf.fields().len()..]) {
            let name = raw(m.name);
            let what = format!("method {name}{}", raw(m.descriptor));
            self.checks += 1;
            let named = match name.as_str() {
                "<init>" => decl.contains(&format!("{this_java}(")),
                "<clinit>" => decl.ends_with("{};"),
                _ => decl.contains(&format!(" {name}(")),
            };
            if !named {
                self.diff(format_args!("{what}: declaration {decl:?}"));
            }
            let a = by_name(attrs);
            self.common(&what, &a, m.descriptor, m.access, m.signature);
            self.annotation_lists(
                &what,
                &a,
                m.visible_annotations.as_deref(),
                m.invisible_annotations.as_deref(),
                6,
            );
            for (key, list) in [
                (
                    "RuntimeVisibleParameterAnnotations",
                    m.visible_parameter_annotations.as_deref(),
                ),
                (
                    "RuntimeInvisibleParameterAnnotations",
                    m.invisible_parameter_annotations.as_deref(),
                ),
            ] {
                self.parameter_annotations(&what, key, list, a.get(key).map(|v| v[0]));
            }
            match (&m.exceptions, a.get("Exceptions")) {
                (None, None) => {}
                (Some(list), Some(b)) => {
                    let names: Vec<String> =
                        list.iter().map(|c| raw(c.name).replace('/', ".")).collect();
                    let got = b[0].at(6).next().unwrap_or("");
                    self.eq(
                        &format!("{what}: Exceptions"),
                        &format!("throws {}", names.join(", ")),
                        got,
                    );
                }
                (want, got) => self.diff(format_args!(
                    "{what}: Exceptions reader {}, javap {}",
                    want.is_some(),
                    got.is_some()
                )),
            }
            match (&m.parameters, a.get("MethodParameters")) {
                (None, None) => {}
                (Some(list), Some(b)) => {
                    let rows: Vec<&str> = b[0].at(6).skip(1).collect();
                    if rows.len() < list.len() {
                        self.diff(format_args!("{what}: MethodParameters rows {rows:?}"));
                    }
                    for (p, got) in list.iter().zip(rows) {
                        let name = p.name.map_or_else(|| "<no name>".to_owned(), escaped);
                        let mut flags = String::new();
                        if p.access.contains(JvmAccess::FINAL) {
                            flags.push_str("final ");
                        }
                        if p.access.contains(JvmAccess::MANDATED) {
                            flags.push_str("mandated ");
                        }
                        if p.access.contains(JvmAccess::SYNTHETIC) {
                            flags.push_str("synthetic");
                        }
                        let pad = 31usize.saturating_sub(name.encode_utf16().count());
                        let row = format!("{name}{}{flags}", " ".repeat(pad));
                        self.eq(
                            &format!("{what}: MethodParameters"),
                            trim_end_spaces(&row),
                            got,
                        );
                    }
                }
                (want, got) => self.diff(format_args!(
                    "{what}: MethodParameters reader {}, javap {}",
                    want.is_some(),
                    got.is_some()
                )),
            }
            match (&m.annotation_default, a.get("AnnotationDefault")) {
                (None, None) => {}
                (Some(v), Some(b)) => {
                    let got = b[0].at(6).next().unwrap_or("");
                    self.eq(
                        &format!("{what}: AnnotationDefault"),
                        &format!("default_value: {}", raw_value(v)),
                        got,
                    );
                }
                (want, got) => self.diff(format_args!(
                    "{what}: AnnotationDefault reader {}, javap {}",
                    want.is_some(),
                    got.is_some()
                )),
            }
        }
    }

    /// Descriptor, flags and signature, which fields, methods and record
    /// components share (components have no flags).
    fn common(
        &mut self,
        what: &str,
        a: &HashMap<&str, Vec<&Block<'_>>>,
        descriptor: CpUtf8<'_>,
        access: JvmAccess,
        signature: Option<CpUtf8<'_>>,
    ) {
        let get = |k: &str| a.get(k).map_or("<missing>", |b| b[0].attr().1);
        self.eq(
            &format!("{what}: descriptor"),
            trim_end_spaces(&raw(descriptor)),
            get("descriptor"),
        );
        self.eq(
            &format!("{what}: flags"),
            &format!("(0x{:04x})", access.bits()),
            first_word(get("flags")),
        );
        self.signature(what, a, signature);
    }

    fn signature(
        &mut self,
        what: &str,
        a: &HashMap<&str, Vec<&Block<'_>>>,
        signature: Option<CpUtf8<'_>>,
    ) {
        match (signature, a.get("Signature")) {
            (None, None) => {}
            (Some(s), Some(b)) => self.eq(
                &format!("{what}: Signature"),
                trim_end_spaces(&format!("#{} // {}", s.index().0, raw(s))),
                &squeeze(b[0].attr().1),
            ),
            (want, got) => self.diff(format_args!(
                "{what}: Signature reader {}, javap {}",
                want.is_some(),
                got.is_some()
            )),
        }
    }

    fn constant(&mut self, what: &str, value: CpValue<'_>, got: &str) {
        let what = format!("{what}: ConstantValue");
        match value {
            CpValue::Integer(v) => self.eq(&what, &format!("int {v}"), got),
            CpValue::Long(v) => self.eq(&what, &format!("long {v}l"), got),
            CpValue::Float(v) => {
                let parsed = got
                    .strip_prefix("float ")
                    .and_then(|t| t.strip_suffix('f'))
                    .and_then(parse_f64);
                self.float(&what, f64::from(v), v.is_nan(), parsed, got, true);
            }
            CpValue::Double(v) => {
                let parsed = got
                    .strip_prefix("double ")
                    .and_then(|t| t.strip_suffix('d'))
                    .and_then(parse_f64);
                self.float(&what, v, v.is_nan(), parsed, got, false);
            }
            CpValue::String(s) => {
                self.eq(
                    &what,
                    trim_end_spaces(&format!("String {}", escaped(s))),
                    got,
                );
            }
            _ => self.diff(format_args!("{what}: value kind unknown to the oracle")),
        }
    }

    /// The visible and invisible annotations of one element whose raw lines
    /// are at indentation `base` in javap's blocks.
    fn annotation_lists(
        &mut self,
        what: &str,
        a: &HashMap<&str, Vec<&Block<'_>>>,
        visible: Option<&[CfAnnotation<'_>]>,
        invisible: Option<&[CfAnnotation<'_>]>,
        base: usize,
    ) {
        for (key, list) in [
            ("RuntimeVisibleAnnotations", visible),
            ("RuntimeInvisibleAnnotations", invisible),
        ] {
            match (list, a.get(key)) {
                (None, None) => {}
                (Some(list), Some(b)) => {
                    let got: Vec<&str> = b[0].at(base).collect();
                    self.annotations(&format!("{what}: {key}"), list, &got);
                }
                (want, got) => self.diff(format_args!(
                    "{what}: {key} reader {}, javap {}",
                    want.is_some(),
                    got.is_some()
                )),
            }
        }
    }

    /// Compares annotations with javap's `N: raw` lines.
    fn annotations(&mut self, what: &str, list: &[CfAnnotation<'_>], got: &[&str]) {
        if got.len() != list.len() {
            self.diff(format_args!(
                "{what}: reader {} annotations, javap {got:?}",
                list.len()
            ));
            return;
        }
        for (i, (ann, line)) in list.iter().zip(got).enumerate() {
            self.annotations += 1;
            self.eq(what, &format!("{i}: {}", raw_annotation(ann)), line);
        }
    }

    fn parameter_annotations(
        &mut self,
        what: &str,
        key: &str,
        list: Option<&[Vec<CfAnnotation<'_>>]>,
        block: Option<&Block<'_>>,
    ) {
        match (list, block) {
            (None, None) => {}
            (Some(list), Some(b)) => {
                let mut groups: Vec<Vec<&str>> = Vec::new();
                for line in &b.body {
                    if line.trim().is_empty() {
                        continue;
                    }
                    match indent(line) {
                        6 if line.trim_start().starts_with("parameter ") => groups.push(Vec::new()),
                        8 => {
                            if let Some(g) = groups.last_mut() {
                                g.push(&line[8..]);
                            }
                        }
                        _ => {}
                    }
                }
                if groups.len() != list.len() {
                    self.diff(format_args!(
                        "{what}: {key}: reader {} parameters, javap {}",
                        list.len(),
                        groups.len()
                    ));
                    return;
                }
                for (i, (anns, got)) in list.iter().zip(&groups).enumerate() {
                    self.annotations(&format!("{what}: {key} parameter {i}"), anns, got);
                }
            }
            (want, got) => self.diff(format_args!(
                "{what}: {key} reader {}, javap {}",
                want.is_some(),
                got.is_some()
            )),
        }
    }

    fn class_attributes(&mut self, cf: &ClassFile<'_>, j: &JClass<'_>) {
        let a = by_name(&j.attrs);
        for (name, blocks) in &a {
            if blocks.len() > 1
                && !matches!(
                    *name,
                    "RuntimeVisibleTypeAnnotations" | "RuntimeInvisibleTypeAnnotations"
                )
            {
                self.diff(format_args!("javap prints {} {name} blocks", blocks.len()));
            }
        }
        self.signature("class", &a, cf.signature());
        self.annotation_lists(
            "class",
            &a,
            cf.visible_annotations(),
            cf.invisible_annotations(),
            2,
        );

        // InnerClasses: javap prints nothing for an empty table.
        let inner = cf.inner_classes().filter(|v| !v.is_empty());
        match (inner, a.get("InnerClasses")) {
            (None, None) => {}
            (Some(list), Some(b)) => {
                let got: Vec<&str> = b[0].at(2).collect();
                if got.len() != list.len() {
                    self.diff(format_args!(
                        "InnerClasses: reader {} entries, javap {got:?}",
                        list.len()
                    ));
                }
                for (e, line) in list.iter().zip(got) {
                    let mut want = inner_modifiers(e.access);
                    if let Some(n) = e.inner_name {
                        let _ = write!(want, "#{}= ", n.index().0);
                    }
                    let _ = write!(want, "#{}", e.inner_class.index.0);
                    if let Some(o) = e.outer_class {
                        let _ = write!(want, " of #{}", o.index.0);
                    }
                    want.push(';');
                    let got = line.split_once(';').map_or(line, |(g, _)| g);
                    self.eq("InnerClasses", &want, &format!("{got};"));
                }
            }
            (want, got) => self.diff(format_args!(
                "InnerClasses reader {}, javap {}",
                want.is_some(),
                got.is_some()
            )),
        }

        match (cf.enclosing_method(), a.get("EnclosingMethod")) {
            (None, None) => {}
            (Some(e), Some(b)) => {
                let want = format!(
                    "#{}.#{}",
                    e.class.index.0,
                    e.method.map_or(0, |m| m.index.0)
                );
                self.eq("EnclosingMethod", &want, first_word(b[0].attr().1));
            }
            (want, got) => self.diff(format_args!(
                "EnclosingMethod reader {}, javap {}",
                want.is_some(),
                got.is_some()
            )),
        }

        match (cf.nest_host(), a.get("NestHost")) {
            (None, None) => {}
            (Some(h), Some(b)) => {
                let got = b[0].attr().1.strip_prefix("class ").unwrap_or("<no class>");
                self.eq("NestHost", &raw(h.name), &unquote(got));
            }
            (want, got) => self.diff(format_args!(
                "NestHost reader {}, javap {}",
                want.is_some(),
                got.is_some()
            )),
        }

        for (key, list) in [
            ("NestMembers", cf.nest_members()),
            ("PermittedSubclasses", cf.permitted_subclasses()),
        ] {
            match (list, a.get(key)) {
                (None, None) => {}
                (Some(list), Some(b)) => {
                    let want: Vec<String> = list.iter().map(|c| raw(c.name)).collect();
                    let got: Vec<String> = b[0].at(2).map(unquote).collect();
                    self.eq(key, &want.join(" "), &got.join(" "));
                }
                (want, got) => self.diff(format_args!(
                    "{key} reader {}, javap {}",
                    want.is_some(),
                    got.is_some()
                )),
            }
        }

        match (cf.record(), a.get("Record")) {
            (None, None) => {}
            (Some(list), Some(b)) => {
                let components = blocks(&b[0].body, 2);
                if components.len() != list.len() {
                    self.diff(format_args!(
                        "Record: reader {} components, javap {}",
                        list.len(),
                        components.len()
                    ));
                    return;
                }
                for (c, jc) in list.iter().zip(&components) {
                    let what = format!("record component {}", raw(c.name));
                    self.checks += 1;
                    if !jc.head.ends_with(&format!(" {};", raw(c.name))) {
                        self.diff(format_args!("{what}: declaration {:?}", jc.head));
                    }
                    let attrs = blocks(&jc.body, 4);
                    let ca = by_name(&attrs);
                    let get = ca.get("descriptor").map_or("<missing>", |b| b[0].attr().1);
                    self.eq(&format!("{what}: descriptor"), &raw(c.descriptor), get);
                    self.signature(&what, &ca, c.signature);
                    self.annotation_lists(
                        &what,
                        &ca,
                        c.visible_annotations.as_deref(),
                        c.invisible_annotations.as_deref(),
                        6,
                    );
                }
            }
            (want, got) => self.diff(format_args!(
                "Record reader {}, javap {}",
                want.is_some(),
                got.is_some()
            )),
        }
    }
}

/// The first whitespace-separated word.
fn first_word(s: &str) -> &str {
    s.split_whitespace().next().unwrap_or("")
}

/// `s` with runs of spaces before a `//` comment reduced to one, as in
/// `#15 // Demo`.
fn squeeze(s: &str) -> String {
    match s.split_once("//") {
        Some((a, b)) => format!("{} //{}", a.trim_end(), b),
        None => s.trim_end().to_owned(),
    }
}

/// `s` without any balanced `<...>` groups.
fn strip_generics(s: &str) -> String {
    let mut depth = 0usize;
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers_render_as_javap_does() {
        assert_eq!(java_string(&[0x61, 0xD800, 0x62], false), "a?b");
        assert_eq!(
            java_string(
                &"\t\"'\\\u{0}\u{7f}é".encode_utf16().collect::<Vec<_>>(),
                true
            ),
            "\\t\\\"\\'\\\\\\u0000\\u007fé"
        );
        assert_eq!(unquote("\"a-b\\\"c\""), "a-b\"c");
        assert_eq!(unquote("java/lang/Object"), "java/lang/Object");
        assert_eq!(
            strip_generics("class A<T extends B<C>> implements D<T>, E"),
            "class A implements D, E"
        );
        assert_eq!(
            squeeze("#15                         // Demo"),
            "#15 // Demo"
        );
        assert_eq!(inner_modifiers(JvmAccess(0x0609)), "public static ");
    }
}
