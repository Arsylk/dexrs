//! The Java printer (`docs/DECOMPILE.md` §7).
//!
//! Printing runs twice over the unit: a dry run collects every top-level type the text
//! names (and those named in an expression where a field has the name of their root
//! package), the imports are decided from it, and the real run writes the text and the
//! source map. Both runs take the same paths, so what is collected is what is printed.

mod decl;
mod expr;
mod flow;
mod kotlin;
mod names;
mod out;
mod stmt;
mod types;

use std::collections::{BTreeSet, HashMap, HashSet};

use dexrs_model::{ClassId, Symbols, TypeId};

use crate::alias::{AliasTable, ClassNesting};
use crate::env::NameEnv;
use crate::nav::{NavKind, NavSpans, NavTarget};
use crate::source_map::SourceMap;
use crate::stmt::LocalDecl;
use crate::unit::{ClassAst, MemberKey, UnitAst};

pub use flow::can_complete_normally;
pub use kotlin::{
    BuiltinForm, KOTLIN_HARD_KEYWORDS, KotlinOutput, MappedBuiltin, is_kotlin_hard_keyword,
    is_kotlin_identifier, java_property_name, kotlin_accessor_name_prints,
    kotlin_cast_prints_non_null, kotlin_name, mapped_builtin, print_kotlin,
};

use flow::ConstLocals;
use names::LocalNames;
use out::Out;

/// The deepest cumulative nesting the printer follows: the statement and expression levels
/// of every enclosing body plus [`CLASS_COST`] per enclosing class. It bounds the stack
/// when local and anonymous classes nest code inside code, which [`crate::verify()`],
/// checking one body at a time, cannot see. Sized, like [`crate::MAX_DEPTH`], for a 2 MiB
/// stack in a debug build.
const MAX_TOTAL_DEPTH: usize = 300;

/// The deepest nesting of classes inside classes the printer follows.
const MAX_CLASS_NESTING: usize = 64;

/// What one enclosing class counts toward [`MAX_TOTAL_DEPTH`]: a class level takes about
/// twice the stack of a statement level.
const CLASS_COST: usize = 2;

/// Options of the printer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrintOptions {
    /// Units, named by their top-level class, whose every type prints fully qualified
    /// (no imports), except a type whose qualified name would not mean it because its first
    /// segment names a type or variable in scope (JLS §6.4.2), which is still imported, or,
    /// the unit's own top-level class, printed by its simple name; the recompilation oracle
    /// retries a unit whose imports fail with it.
    pub qualify_all: BTreeSet<ClassId>,
    /// Whether a local name base that several locals of a piece of code take is numbered
    /// from 1 for every one of them (`str1`, `str2`) instead of leaving the first plain
    /// (`str`, `str2`); a base one local takes stays plain either way
    /// (`docs/PLUGINS.md` §4.3, which also turns numbering on when a plugin asks through
    /// `Hooks::number_duplicates`; the CLI never sets this option itself).
    pub number_duplicates: bool,
    /// The printing forms of the tidy passes (`docs/DECOMPILE.md` §8.1), set from the
    /// decompiler's tidy option (`DecompileOptions::tidy`, on by default; `--no-tidy` clears
    /// it): hex literals (every `byte` value, `(byte) 0xF4`, and `0x7F` without a cast as an
    /// element of a `byte[]` initialiser; an `int` or `long` operand of `&`, `|`, `^` and `~`,
    /// the left operand of a shift and the right operand of `&=`, `|=` and `^=`, outside
    /// `-9 .. 9`), and calls on `this` printed unqualified wherever the call still resolves
    /// to the same method (JLS §15.12.1). `false`, the default, prints as before the tidy
    /// passes existed.
    pub tidy: bool,
    /// Collect exact UTF-16 identifier navigation spans ([`JavaOutput::nav`],
    /// [`KotlinOutput::nav`]). Default `false`: when `false`, printing performs zero
    /// navigation work and allocates nothing for it.
    pub nav: bool,
}

/// Everything the printer reads besides the unit.
#[derive(Clone, Copy, Debug)]
pub struct PrintContext<'a> {
    /// The program's symbols, for descriptors and the names of unaliased members.
    pub symbols: &'a Symbols,
    /// The printed names.
    pub aliases: &'a AliasTable,
    /// The name environment.
    pub env: &'a NameEnv,
    /// The options.
    pub options: &'a PrintOptions,
}

/// A printed unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JavaOutput {
    /// The Java source, UTF-8, lines ended by `\n`.
    pub text: String,
    /// Its source map.
    pub source_map: SourceMap,
    /// The path of the file relative to the export root: the package's directories and
    /// the top-level class's simple name, `com/x/Top.java`. The map goes beside it as
    /// `<path>.map`.
    pub path: String,
    /// The members whose text holds a nesting marker, sorted: a statement, expression or
    /// type nested past [`crate::MAX_DEPTH`] or [`crate::MAX_TYPE_DEPTH`], code nested
    /// inside other bodies past the printer's cumulative limit (300 statement and
    /// expression levels, two per enclosing class), or a class nested more than 64 classes
    /// deep (listed as the class). A marker is something javac rejects, never a silent
    /// omission. A body that passed [`crate::verify()`] holds one only through the
    /// cumulative limits, when local or anonymous classes place it inside deep code; finish
    /// drops such a method a tier and prints the unit again.
    pub too_deep: Vec<MemberKey>,
    /// The classes the text could not name somewhere (`pkg.Outer.Inner`; a local class by
    /// its simple name), sorted, each once. Where no name means the class (JLS §6.4.2: a
    /// variable in scope has its simple name, and its qualified name starts with the name
    /// of a type or variable in scope, or it has none), the printer writes a marker javac
    /// rejects, `/* dex-rs: class <name> is obscured .. */ dexrs$obscured`, never a name
    /// javac would read as another type or variable. The printer imports a type whose
    /// package is obscured when its simple name is free or can be freed, and qualifies a
    /// static member through a cast where only a field obscures its class
    /// (`docs/DECOMPILE.md` §7); these are what neither could help: two types the unit
    /// needs by one simple name, a name a member type or the unit's own class holds, a
    /// static method of an interface whose name a field obscures (no cast reaches it, JLS
    /// §15.12.3), a method reference or annotation value naming a class a field obscures.
    /// The plan's aliases are to prevent them; a unit that lists one does not compile.
    pub obscured: Vec<String>,
    /// Identifier navigation spans relative to [`text`](Self::text), in canonical order,
    /// when [`PrintOptions::nav`] is `true`; `None` when `false`.
    pub nav: Option<NavSpans>,
}

/// Prints `unit` as one Java compilation unit with its source map.
#[must_use]
pub fn print_java(unit: &UnitAst, ctx: &PrintContext<'_>) -> JavaOutput {
    let mut dry = Printer::new(unit, ctx, false);
    dry.unit();
    let referenced = std::mem::take(&mut dry.referenced);
    let field_obscured = std::mem::take(&mut dry.field_obscured);
    let mut heads = std::mem::take(&mut dry.heads);
    let top_targets = std::mem::take(&mut dry.top_targets);
    drop(dry);

    let mut p = Printer::new(unit, ctx, true);
    p.top_targets = top_targets;
    let _ = p.decide_imports(&referenced, &field_obscured);
    heads.extend(p.unit_names.iter().cloned());
    heads.extend(p.type_params.iter().cloned());
    p.avoid = heads;
    p.unit();
    let mut source_map = SourceMap {
        spans: std::mem::take(&mut p.out.spans),
        absorbed: p.absorbed(),
        synthesised: std::mem::take(&mut p.out.synthesised),
    };
    source_map.normalize();
    let nav = p.out.nav.take().map(|spans| {
        let mut ns = NavSpans { spans };
        ns.normalize();
        ns
    });
    let path = p.path();
    JavaOutput {
        text: std::mem::take(&mut p.out.buf),
        source_map,
        path,
        too_deep: std::mem::take(&mut p.too_deep).into_iter().collect(),
        obscured: std::mem::take(&mut p.obscured_names).into_iter().collect(),
        nav,
    }
}

/// One level of the lexical context.
enum Frame<'a> {
    /// The body of a class.
    Class(&'a ClassAst),
    /// A piece of code: a method body, a field initialiser, an enum constant's arguments.
    Code(CodeFrame<'a>),
}

/// What [`Printer::enter_class`] saves for [`Printer::leave_class`].
#[derive(Clone, Copy)]
struct ClassState {
    depth: usize,
    member: Option<MemberKey>,
}

struct CodeFrame<'a> {
    names: LocalNames,
    locals: &'a [LocalDecl],
    /// A field initialiser, an enum constant's arguments or the static initialiser: static
    /// fields of the class are read qualified there.
    init_ctx: bool,
    consts: ConstLocals,
}

/// The printer's state for one run.
struct Printer<'a> {
    unit: &'a UnitAst,
    symbols: &'a Symbols,
    aliases: &'a AliasTable,
    env: &'a NameEnv,
    classes: HashMap<ClassId, &'a ClassAst>,
    /// The unit's classes by type.
    by_type: HashMap<TypeId, &'a ClassAst>,
    out: Out,
    /// The unit's package, dotted.
    pkg: String,
    /// Whether every type prints fully qualified.
    qualify_all: bool,
    /// Whether duplicate local name bases are numbered from 1.
    number_duplicates: bool,
    /// Whether the tidy printing forms are on ([`PrintOptions::tidy`]).
    tidy: bool,
    /// Whether identifier navigation spans are enabled ([`PrintOptions::nav`]).
    nav_enabled: bool,
    /// Import decisions: the top-level types that print by simple name.
    simple_types: HashSet<(String, String)>,
    /// The simple names of `simple_types`.
    simple_names: HashSet<Box<str>>,
    /// The imports to write.
    imports: Vec<String>,
    /// Dry run (only when `nav_enabled`): resolved targets for referenced top-level names.
    top_targets: HashMap<(String, String), NavTarget>,
    /// Emit run (only when `nav_enabled`): Java imports paired with their resolved target,
    /// in the same sorted order as `imports`.
    import_targets: Vec<(String, Option<NavTarget>)>,
    /// Dry run: the top-level types named, as (package, simple name).
    referenced: BTreeSet<(String, String)>,
    /// Dry run: the first identifiers of every printed type name.
    heads: HashSet<Box<str>>,
    /// Dry run: the top-level types named where an expression name may stand while a field
    /// in scope has the name of their package's first segment.
    field_obscured: BTreeSet<(String, String)>,
    /// The qualified names printed although their first segment is obscured there.
    obscured_names: BTreeSet<String>,
    /// The names locals avoid.
    avoid: HashSet<Box<str>>,
    /// The simple names of the unit's classes.
    unit_names: HashSet<Box<str>>,
    /// The names of every type parameter in the unit.
    type_params: HashSet<Box<str>>,
    /// The member types of the unit's classes and their supertypes.
    member_types: HashSet<Box<str>>,
    /// The simple names of the unit's local classes; a local class in scope shadows a member
    /// type of that name (JLS §6.4.1), so such member types always print qualified.
    local_names: HashSet<Box<str>>,
    /// The simple name of the unit's top-level class, in scope in the whole file.
    top_simple: Option<Box<str>>,
    /// The simple names of the unit's member classes, by enclosing class.
    unit_members: HashMap<TypeId, HashSet<Box<str>>>,
    frames: Vec<Frame<'a>>,
    /// Classes being printed, against a class printed inside itself.
    printing: HashSet<ClassId>,
    /// Labels to write before the next statement.
    pending_labels: Vec<crate::stmt::LabelId>,
    /// Nesting depth of statements and expressions in the current body.
    depth: usize,
    /// Nesting depth of statements and expressions in all enclosing bodies, plus
    /// [`CLASS_COST`] per enclosing class.
    total: usize,
    /// Nesting depth of the type being printed.
    ty_depth: usize,
    /// The number of enclosing classes.
    class_nesting: usize,
    /// The innermost member being printed.
    member: Option<MemberKey>,
    /// The members whose text holds a nesting marker.
    too_deep: BTreeSet<MemberKey>,
    /// The printed names of each class's declared fields, computed on first use.
    field_names: HashMap<ClassId, HashSet<Box<str>>>,
    /// The printed names of each class's printed methods (synthesised ones included),
    /// computed on first use.
    method_names: HashMap<ClassId, HashSet<Box<str>>>,
    /// Whether this run is printing Kotlin (`print_kotlin`).
    kt: bool,
    /// Kotlin printer state (`print_kotlin` only).
    ktp: kotlin::KtPrint<'a>,
}

impl<'a> Printer<'a> {
    fn new(unit: &'a UnitAst, ctx: &PrintContext<'a>, emit: bool) -> Self {
        let classes: HashMap<ClassId, &ClassAst> = unit.classes.iter().map(|c| (c.id, c)).collect();
        let by_type: HashMap<TypeId, &ClassAst> = unit.classes.iter().map(|c| (c.ty, c)).collect();
        let top_ty = classes.get(&unit.top).map(|c| c.ty);
        let pkg = top_ty.map_or_else(String::new, |t| {
            ctx.aliases.class_name(ctx.symbols, t).package.into_owned()
        });
        let top_simple = top_ty.map(|t| {
            ctx.aliases
                .class_name(ctx.symbols, t)
                .simple
                .as_ref()
                .into()
        });
        let mut unit_names = HashSet::new();
        let mut type_params = HashSet::new();
        let mut member_types = HashSet::new();
        let mut local_names = HashSet::new();
        let mut unit_members: HashMap<TypeId, HashSet<Box<str>>> = HashMap::new();
        for c in &unit.classes {
            let name = ctx.aliases.class_name(ctx.symbols, c.ty);
            if name.nesting == ClassNesting::Local {
                local_names.insert(name.simple.as_ref().into());
            }
            if let (ClassNesting::Member, Some(outer)) = (name.nesting, name.outer) {
                unit_members
                    .entry(outer)
                    .or_default()
                    .insert(name.simple.as_ref().into());
            }
            unit_names.insert(name.simple.into());
            for tp in &c.type_params {
                type_params.insert(tp.name.clone());
            }
            if let Some(kd) = c.kotlin.as_deref() {
                for tp in &kd.type_params {
                    type_params.insert(tp.name.clone());
                }
            }
            for m in c.methods() {
                for tp in &m.type_params {
                    type_params.insert(tp.name.clone());
                }
                if let Some(kf) = m.kotlin.as_deref() {
                    for tp in &kf.type_params {
                        type_params.insert(tp.name.clone());
                    }
                }
            }
            for m in c.synth_methods() {
                for tp in &m.type_params {
                    type_params.insert(tp.name.clone());
                }
            }
            for n in ctx.env.member_types(c.ty) {
                member_types.insert(n.into());
            }
        }
        Self {
            unit,
            symbols: ctx.symbols,
            aliases: ctx.aliases,
            env: ctx.env,
            classes,
            by_type,
            out: Out::new(emit, ctx.options.nav),
            pkg,
            qualify_all: ctx.options.qualify_all.contains(&unit.top),
            number_duplicates: ctx.options.number_duplicates,
            tidy: ctx.options.tidy,
            nav_enabled: ctx.options.nav,
            simple_types: HashSet::new(),
            simple_names: HashSet::new(),
            imports: Vec::new(),
            top_targets: HashMap::new(),
            import_targets: Vec::new(),
            referenced: BTreeSet::new(),
            heads: HashSet::new(),
            field_obscured: BTreeSet::new(),
            obscured_names: BTreeSet::new(),
            avoid: HashSet::new(),
            unit_names,
            type_params,
            member_types,
            local_names,
            top_simple,
            unit_members,
            frames: Vec::new(),
            printing: HashSet::new(),
            pending_labels: Vec::new(),
            depth: 0,
            total: 0,
            ty_depth: 0,
            class_nesting: 0,
            member: None,
            too_deep: BTreeSet::new(),
            field_names: HashMap::new(),
            method_names: HashMap::new(),
            kt: false,
            ktp: kotlin::KtPrint::default(),
        }
    }

    fn emit(&self) -> bool {
        self.out.emit
    }

    /// The path of the unit's file.
    fn path(&self) -> String {
        let simple = self.classes.get(&self.unit.top).map_or_else(
            || "Unit".to_owned(),
            |c| {
                self.aliases
                    .class_name(self.symbols, c.ty)
                    .simple
                    .into_owned()
            },
        );
        let simple = sanitize_ident(&simple);
        if self.pkg.is_empty() {
            format!("{simple}.java")
        } else {
            let dirs: Vec<String> = self.pkg.split('.').map(sanitize_ident).collect();
            format!("{}/{simple}.java", dirs.join("/"))
        }
    }

    /// The hidden members recorded with the member that absorbed them.
    fn absorbed(&self) -> Vec<(MemberKey, MemberKey)> {
        let mut v = Vec::new();
        for c in &self.unit.classes {
            if let Some(by) = c.hidden.as_ref().and_then(|h| h.absorbed_by) {
                v.push((MemberKey::Class(c.id), by));
            }
            for m in &c.members {
                match m {
                    crate::unit::MemberAst::Field(f) => {
                        if let Some(by) = f.hidden.as_ref().and_then(|h| h.absorbed_by) {
                            v.push((MemberKey::Field(f.id), by));
                        }
                    }
                    crate::unit::MemberAst::Method(x) => {
                        if let Some(by) = x.hidden.as_ref().and_then(|h| h.absorbed_by) {
                            v.push((MemberKey::Method(x.id), by));
                        }
                    }
                    crate::unit::MemberAst::Class(_) | crate::unit::MemberAst::Synth(_) => {}
                }
            }
        }
        v
    }

    /// The innermost class being printed.
    fn current_class(&self) -> Option<&'a ClassAst> {
        self.frames.iter().rev().find_map(|f| match f {
            Frame::Class(c) => Some(*c),
            Frame::Code(_) => None,
        })
    }

    /// The innermost code frame, when it belongs to the innermost class.
    fn code(&self) -> Option<&CodeFrame<'a>> {
        match self.frames.last() {
            Some(Frame::Code(c)) => Some(c),
            _ => None,
        }
    }

    fn code_mut(&mut self) -> Option<&mut CodeFrame<'a>> {
        match self.frames.last_mut() {
            Some(Frame::Code(c)) => Some(c),
            _ => None,
        }
    }

    /// The names of the code lexically enclosing the innermost class (for captures).
    fn enclosing_names(&self) -> Option<&LocalNames> {
        let mut it = self.frames.iter().rev();
        // Skip to the innermost class frame, then take the code frame right below it.
        it.find(|f| matches!(f, Frame::Class(_)))?;
        match it.next() {
            Some(Frame::Code(c)) => Some(&c.names),
            _ => None,
        }
    }

    /// Whether `ty` is the type of the innermost class.
    fn is_current(&self, ty: TypeId) -> bool {
        self.current_class().is_some_and(|c| c.ty == ty)
    }

    /// Enters one nesting level of statements and expressions; false (and the member
    /// recorded as holding a marker) when too deep.
    fn enter(&mut self) -> bool {
        if self.depth >= crate::MAX_DEPTH || self.total >= MAX_TOTAL_DEPTH {
            self.mark_too_deep(None);
            return false;
        }
        self.depth += 1;
        self.total += 1;
        true
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
        self.total = self.total.saturating_sub(1);
    }

    /// The statement and expression levels code printed now may still nest: what is left of
    /// both the per-body and the cumulative budget.
    fn remaining_depth(&self) -> usize {
        crate::MAX_DEPTH
            .saturating_sub(self.depth)
            .min(MAX_TOTAL_DEPTH.saturating_sub(self.total))
    }

    /// Enters the declaration of class `id`: its body gets a fresh statement budget, as
    /// [`crate::verify()`] gives each body. `None` (and the class recorded as holding a
    /// marker) when classes nest too deep.
    fn enter_class(&mut self, id: ClassId) -> Option<ClassState> {
        if self.class_nesting >= MAX_CLASS_NESTING
            || self.total.saturating_add(CLASS_COST) > MAX_TOTAL_DEPTH
        {
            self.mark_too_deep(Some(MemberKey::Class(id)));
            return None;
        }
        let saved = ClassState {
            depth: self.depth,
            member: self.member,
        };
        self.depth = 0;
        self.total += CLASS_COST;
        self.class_nesting += 1;
        self.member = Some(MemberKey::Class(id));
        Some(saved)
    }

    fn leave_class(&mut self, saved: ClassState) {
        self.depth = saved.depth;
        self.total = self.total.saturating_sub(CLASS_COST);
        self.class_nesting = self.class_nesting.saturating_sub(1);
        self.member = saved.member;
    }

    /// Records that a nesting marker is printed in `key`, by default the innermost member.
    fn mark_too_deep(&mut self, key: Option<MemberKey>) {
        if self.emit() {
            if let Some(k) = key.or(self.member) {
                self.too_deep.insert(k);
            }
        }
    }

    /// Writes the marker of a statement nested too deep: a call javac cannot resolve.
    fn too_deep_stmt(&mut self) {
        self.pending_labels.clear();
        self.out
            .w("/* dex-rs: nesting too deep */ dexrs$tooDeep();");
    }

    /// Writes a comment on its own line(s): each line of `text` escaped, in one block
    /// comment.
    fn comment_lines(&mut self, text: &str) {
        let lines: Vec<&str> = text.split('\n').collect();
        if lines.len() <= 1 {
            self.out.w("/* ");
            self.out.w(&crate::literal::escape_comment(text));
            self.out.w(" */");
            self.out.nl();
            return;
        }
        self.out.w("/*");
        self.out.nl();
        for l in lines {
            let l = l.strip_suffix('\r').unwrap_or(l);
            self.out.w(" * ");
            self.out.w(&crate::literal::escape_comment(l));
            self.out.nl();
        }
        self.out.w(" */");
        self.out.nl();
    }

    /// Writes a method's notes (`docs/DECOMPILE.md` §7): one block comment, one line per
    /// note, each escaped as every comment is, with a newline inside a note written `\n`
    /// so that it stays one line. Nothing for no notes.
    fn notes(&mut self, notes: &[Box<str>]) {
        if notes.is_empty() {
            return;
        }
        self.out.w("/*");
        self.out.nl();
        for note in notes {
            self.out.w(" * ");
            for (k, part) in note.split('\n').enumerate() {
                if k > 0 {
                    self.out.w("\\n");
                }
                self.out.w(&crate::literal::escape_comment(part));
            }
            self.out.nl();
        }
        self.out.w(" */");
        self.out.nl();
    }

    /// Writes an inline comment `/* text */ ` (no line break).
    fn comment_inline(&mut self, text: &str) {
        self.out.w("/* ");
        self.out
            .w(&crate::literal::escape_comment(&text.replace('\n', " ")));
        self.out.w(" */ ");
    }

    /// Writes an identifier, replacing characters that would break the text.
    fn ident(&mut self, name: &str) {
        if name
            .chars()
            .all(|c| crate::literal::is_printable(c) && !matches!(c, '\\' | '/' | ' '))
        {
            self.out.w(name);
        } else {
            self.out.w(&sanitize_ident(name));
        }
    }

    /// Writes an identifier and records a navigation span for it when `PrintOptions::nav`
    /// is enabled.
    fn ident_nav(&mut self, name: &str, kind: NavKind, target: NavTarget) {
        if self.out.nav_enabled() && !name.is_empty() {
            let start = self.out.start();
            self.ident(name);
            self.out.nav_span(start, kind, target);
        } else {
            self.ident(name);
        }
    }
}

/// `name` with every character that is not printable, a backslash, a slash or a space
/// replaced by `_`, so that no name can open a comment, start a Unicode escape or break a
/// line. Names that need this were not renamed by the plan and do not compile anyway.
fn sanitize_ident(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if crate::literal::is_printable(c) && !matches!(c, '\\' | '/' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() { "_".into() } else { s }
}
