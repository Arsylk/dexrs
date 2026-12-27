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

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use dexrs_model::{ClassId, CodeUnit, FieldId, MethodId, Symbols, TypeId};

use crate::alias::{AliasTable, ClassNesting};
use crate::comments::UserComments;
use crate::env::NameEnv;
use crate::expr::{Expr, ExprKind, LambdaBody, LocalId};
use crate::kotlin::{KInit, KotlinClassDecl};
use crate::nav::{LocalNavSpan, NavKind, NavSpans, NavTarget, normalize_local_nav};
use crate::resources::ResourceAnnotations;
use crate::source_map::SourceMap;
use crate::stmt::{LocalDecl, LocalRole, Stmt};
use crate::unit::{ClassAst, MemberKey, UnitAst};

pub use flow::can_complete_normally;
pub use kotlin::{
    BuiltinForm, KOTLIN_HARD_KEYWORDS, KotlinOutput, MappedBuiltin, is_kotlin_hard_keyword,
    is_kotlin_identifier, java_property_name, kotlin_accessor_name_prints,
    kotlin_cast_prints_non_null, kotlin_name, mapped_builtin, print_kotlin,
};

use flow::ConstLocals;
use names::LocalNames;
use out::{Out, OutCheckpoint};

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
    /// Collect exact UTF-16 local variable and parameter navigation spans
    /// ([`JavaOutput::local_nav`], [`KotlinOutput::local_nav`]). Default `false`, kept
    /// separate from [`nav`](Self::nav) so `nav.jsonl` stays byte-identical.
    pub local_nav: bool,
    /// Optional analyst-authored comments rendered as sanitized `// <line>` lines during
    /// printing, kept outside [`UnitAst`] so semantic verification never sees them.
    /// Default `None`.
    pub user_comments: Option<Arc<UserComments>>,
    /// Optional Android `R.*` resource annotations rendered as sanitized inline
    /// `/* R.<type>.<name> */` comments beside matching 32-bit integer literals during
    /// printing, kept outside [`UnitAst`] so semantic verification never sees them.
    /// Default `None`.
    pub resources: Option<Arc<ResourceAnnotations>>,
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

impl<'a> PrintContext<'a> {
    /// The analyst-authored comments attached to [`options`](Self::options), if any.
    #[must_use]
    pub fn user_comments(&self) -> Option<&'a UserComments> {
        self.options.user_comments.as_deref()
    }

    /// The Android resource annotations attached to [`options`](Self::options), if any.
    #[must_use]
    pub fn resources(&self) -> Option<&'a ResourceAnnotations> {
        self.options.resources.as_deref()
    }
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
    /// Local variable and parameter navigation spans relative to [`text`](Self::text), in
    /// canonical order, when [`PrintOptions::local_nav`] is `true`; `None` when `false`.
    pub local_nav: Option<Vec<LocalNavSpan>>,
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
    let external = std::mem::take(&mut dry.external);
    drop(dry);

    let mut p = Printer::new(unit, ctx, true);
    p.top_targets = top_targets;
    p.external = external;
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
    let local_nav = p.out.local_nav.take().map(|mut spans| {
        normalize_local_nav(&mut spans);
        spans
    });
    let path = p.path();
    JavaOutput {
        text: std::mem::take(&mut p.out.buf),
        source_map,
        path,
        too_deep: std::mem::take(&mut p.too_deep).into_iter().collect(),
        obscured: std::mem::take(&mut p.obscured_names).into_iter().collect(),
        nav,
        local_nav,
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

/// Per-frame local navigation metadata allocated only when `PrintOptions::local_nav` is `true`.
pub(super) struct LocalNavMeta {
    /// Zero-based parameter index per `LocalId` index.
    pub param_indices: Vec<Option<u16>>,
    /// Best-effort bytecode definition offset per `LocalId` index from AST provenance.
    pub def_ats: Vec<Option<CodeUnit>>,
}

/// Prepared statement-attached and fallback offset comments for a method body.
pub(super) struct BodyComments<'a> {
    pub unmatched: Vec<&'a str>,
    pub by_stmt: HashMap<usize, Vec<(CodeUnit, &'a str)>>,
}

/// Prepared offset comments for a Kotlin primary constructor (`decl.primary.ctor`), split
/// across `KInit::Block` statements, property initialisers/delegates, and unmatched fallback
/// comments.
pub(super) struct PrimaryCtorComments<'a> {
    pub unmatched: Vec<&'a str>,
    pub by_stmt: HashMap<usize, Vec<(CodeUnit, &'a str)>>,
    pub by_prop: HashMap<usize, Vec<&'a str>>,
}

/// Resolved local navigation target from the active code frame(s).
struct ResolvedLocalNav {
    method: MethodId,
    local: LocalId,
    is_param: bool,
    param_index: Option<u16>,
    def_at: Option<CodeUnit>,
    ty: Option<TypeId>,
}

struct CodeFrame<'a> {
    names: LocalNames,
    locals: &'a [LocalDecl],
    /// A field initialiser, an enum constant's arguments or the static initialiser: static
    /// fields of the class are read qualified there.
    init_ctx: bool,
    consts: ConstLocals,
    /// The declaring method for this code frame, when it belongs to a method.
    method: Option<MethodId>,
    /// Whether the member whose code this is, is static.
    is_static: bool,
    /// Local navigation metadata; `None` (zero allocation) unless `local_nav` is enabled.
    local_nav: Option<Box<LocalNavMeta>>,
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
    /// Optional analyst-authored comments from [`PrintOptions::user_comments`].
    user_comments: Option<&'a UserComments>,
    /// Optional Android resource annotations from [`PrintOptions::resources`].
    resources: Option<&'a ResourceAnnotations>,
    /// Per-statement offset comments for the method body currently being printed, keyed by
    /// statement address (`names::addr`); `None` when `user_comments` is `None` or the
    /// current method has no offset comments.
    stmt_comments: Option<HashMap<usize, Vec<(CodeUnit, &'a str)>>>,
    /// Import decisions: the top-level types that print by simple name.
    simple_types: HashSet<(String, String)>,
    /// The simple names of `simple_types`.
    simple_names: HashSet<Box<str>>,
    /// The imports to write.
    imports: Vec<String>,
    /// Dry run (only when `nav_enabled`): resolved targets for referenced top-level names.
    top_targets: HashMap<(String, String), NavTarget>,
    /// Dry run: the original names of the renamed classes the program does not define that
    /// the unit names, by their printed qualified names.
    external: HashMap<String, Box<str>>,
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
    /// The classes the unit prints as member classes, local and anonymous ones that finish
    /// placed so included.
    member_classes: HashSet<TypeId>,
    /// The static fields and methods of the unit's classes, whose code has no enclosing
    /// instance.
    static_members: HashSet<MemberKey>,
    /// The simple name of the unit's top-level class, in scope in the whole file.
    top_simple: Option<Box<str>>,
    /// The simple names of the unit's member classes, by enclosing class.
    unit_members: HashMap<TypeId, HashSet<Box<str>>>,
    /// The class each member class of the unit prints in.
    enclosing: HashMap<ClassId, &'a ClassAst>,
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
        let member_classes: HashSet<TypeId> = unit
            .classes
            .iter()
            .flat_map(|c| &c.members)
            .filter_map(|m| match m {
                crate::unit::MemberAst::Class(k) => classes.get(k).map(|c| c.ty),
                _ => None,
            })
            .collect();
        let mut unit_names = HashSet::new();
        let mut type_params = HashSet::new();
        let mut member_types = HashSet::new();
        let mut local_names = HashSet::new();
        let mut static_members = HashSet::new();
        let mut unit_members: HashMap<TypeId, HashSet<Box<str>>> = HashMap::new();
        let mut enclosing: HashMap<ClassId, &ClassAst> = HashMap::new();
        for c in &unit.classes {
            for m in &c.members {
                if let crate::unit::MemberAst::Class(k) = m {
                    enclosing.insert(*k, c);
                }
            }
            let name = ctx.aliases.class_name(ctx.symbols, c.ty);
            if name.nesting == ClassNesting::Local && !member_classes.contains(&c.ty) {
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
            for m in &c.members {
                match m {
                    crate::unit::MemberAst::Field(f) if f.access.is_static() => {
                        static_members.insert(MemberKey::Field(f.id));
                    }
                    crate::unit::MemberAst::Method(m) if m.kind.is_static() => {
                        static_members.insert(MemberKey::Method(m.id));
                    }
                    _ => {}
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
            out: Out::new(emit, ctx.options.nav, ctx.options.local_nav),
            pkg,
            qualify_all: ctx.options.qualify_all.contains(&unit.top),
            number_duplicates: ctx.options.number_duplicates,
            tidy: ctx.options.tidy,
            nav_enabled: ctx.options.nav,
            user_comments: ctx.user_comments(),
            resources: ctx.resources(),
            stmt_comments: None,
            simple_types: HashSet::new(),
            simple_names: HashSet::new(),
            imports: Vec::new(),
            top_targets: HashMap::new(),
            external: HashMap::new(),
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
            member_classes,
            static_members,
            top_simple,
            unit_members,
            enclosing,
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

    /// Whether `x instanceof ty` does not compile in Java for want of a raw name for `ty`: a
    /// class of the unit without type parameters of its own, inner to (or local in an
    /// instance method of) a generic class, is `Outer<T>.C` where its simple name is in scope
    /// (JLS §4.7, §15.20.2). `C.class.isInstance(x)` is the same test: the same class, and
    /// `false` for `null`.
    fn unreifiable(&self, ty: &crate::JType) -> bool {
        let Some(c) = ty.class_id().and_then(|t| self.by_type.get(&t)).copied() else {
            return false;
        };
        if !c.type_params.is_empty() {
            return false;
        }
        let fixed = |c: &ClassAst| {
            c.access.is_static() || !matches!(c.kind, crate::unit::JClassKind::Class)
        };
        let mut at = c;
        for _ in 0..self.classes.len() {
            if fixed(at) {
                return false;
            }
            match self.enclosing.get(&at.id) {
                Some(outer) if !outer.type_params.is_empty() => return true,
                Some(outer) => at = outer,
                None => break,
            }
        }
        if at.id == self.unit.top {
            return false;
        }
        // A local class is named only in the code that declares it, so the classes enclosing
        // that code are among those being printed; one in a static method has no enclosing
        // instance, so no generic outer type.
        let mut code = None;
        for f in self.frames.iter().rev() {
            let k = match f {
                Frame::Code(c) => {
                    code = c.method;
                    continue;
                }
                Frame::Class(k) => k,
            };
            let from_static = code
                .take()
                .and_then(|m| k.methods().find(|x| x.id == m))
                .is_some_and(|m| m.access.is_static());
            if from_static {
                return false;
            }
            if !k.type_params.is_empty() && k.id != at.id {
                return true;
            }
            if fixed(k) {
                return false;
            }
        }
        false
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

    /// Whether the member being printed is static.
    fn member_is_static(&self) -> bool {
        self.member
            .is_some_and(|k| self.static_members.contains(&k))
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

    /// Writes the comment that gives the original name of something renamed that no
    /// declaration of the program names, right before its new name.
    fn original_name(&mut self, original: Option<&str>) {
        if let Some(o) = original {
            self.comment_inline(&format!("renamed from: {o}"));
        }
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

    /// Writes sanitized analyst-authored comment lines as `// <line>`.
    pub(super) fn user_comment_lines(&mut self, text: &str) {
        if !self.emit() {
            return;
        }
        for line in crate::comments::sanitize_user_comment_lines(text) {
            if line.is_empty() {
                self.out.w("//");
            } else {
                self.out.w("// ");
                self.out.w(&line);
            }
            self.out.nl();
        }
    }

    /// Emits any user comment attached to class `id`.
    pub(super) fn emit_class_user_comment(&mut self, id: ClassId) {
        if let Some(text) = self.user_comments.and_then(|uc| uc.class(id)) {
            self.user_comment_lines(text);
        }
    }

    /// Emits any user comment attached to field `id`.
    pub(super) fn emit_field_user_comment(&mut self, id: FieldId) {
        if let Some(text) = self.user_comments.and_then(|uc| uc.field(id)) {
            self.user_comment_lines(text);
        }
    }

    /// Emits any user comment attached to method `id`.
    pub(super) fn emit_method_user_comment(&mut self, id: MethodId) {
        if let Some(text) = self.user_comments.and_then(|uc| uc.method(id)) {
            self.user_comment_lines(text);
        }
    }

    /// Prepares statement-attached and unmatched (fallback) offset comments for `method`'s
    /// body `stmts`. Returns `None` with zero allocations when `user_comments` is `None`,
    /// during a dry run, or when `method` has no offset comments.
    pub(super) fn prepare_body_comments(
        &self,
        method: MethodId,
        stmts: &'a [Stmt],
    ) -> Option<BodyComments<'a>> {
        if !self.emit() {
            return None;
        }
        let uc = self.user_comments?;
        if !uc.has_method_offsets(method) {
            return None;
        }
        let wanted: BTreeMap<CodeUnit, &'a str> = uc.offsets_for_method(method).collect();
        if wanted.is_empty() {
            return None;
        }
        let mut remaining: BTreeSet<CodeUnit> = wanted.keys().copied().collect();
        let mut by_stmt: HashMap<usize, Vec<(CodeUnit, &'a str)>> = HashMap::new();
        let hoisted = self.code().map(|c| &c.names.hoisted);
        scan_stmts_for_offsets(
            stmts,
            method,
            &wanted,
            &mut remaining,
            &mut by_stmt,
            hoisted,
            self.kt,
            0,
        );
        let unmatched: Vec<&'a str> = remaining
            .into_iter()
            .filter_map(|cu| wanted.get(&cu).copied())
            .collect();
        Some(BodyComments { unmatched, by_stmt })
    }

    /// Prepares offset comments attached to a Kotlin primary constructor (`decl.primary.ctor`),
    /// scanning `KInit::Block` statements and non-primary property initialiser/delegate
    /// expressions in source print order. Returns `None` with zero allocations when
    /// `user_comments` is `None`, during a dry run, or when `method` has no offset comments.
    pub(super) fn prepare_primary_ctor_comments(
        &self,
        method: MethodId,
        decl: &'a KotlinClassDecl,
    ) -> Option<PrimaryCtorComments<'a>> {
        if !self.emit() {
            return None;
        }
        let uc = self.user_comments?;
        if !uc.has_method_offsets(method) {
            return None;
        }
        let wanted: BTreeMap<CodeUnit, &'a str> = uc.offsets_for_method(method).collect();
        if wanted.is_empty() {
            return None;
        }
        let mut remaining: BTreeSet<CodeUnit> = wanted.keys().copied().collect();
        let mut by_stmt: HashMap<usize, Vec<(CodeUnit, &'a str)>> = HashMap::new();
        let mut by_prop: HashMap<usize, Vec<&'a str>> = HashMap::new();
        let mut printed = vec![false; decl.properties.len()];
        if let Some(p) = &decl.primary {
            for &pi in p.property.iter().flatten() {
                if let Some(slot) = usize::try_from(pi).ok().and_then(|x| printed.get_mut(x)) {
                    *slot = true;
                }
            }
        }
        for init in &decl.init_order {
            if remaining.is_empty() {
                break;
            }
            match init {
                KInit::Property(i) => {
                    let Some(idx) = usize::try_from(*i).ok() else {
                        continue;
                    };
                    let Some(slot) = printed.get_mut(idx) else {
                        continue;
                    };
                    if *slot {
                        continue;
                    }
                    *slot = true;
                    if let Some(p) = decl.properties.get(idx) {
                        scan_prop_for_offsets(
                            idx,
                            p,
                            method,
                            &wanted,
                            &mut remaining,
                            &mut by_stmt,
                            &mut by_prop,
                        );
                    }
                }
                KInit::Block(stmts) => {
                    scan_stmts_for_offsets(
                        stmts,
                        method,
                        &wanted,
                        &mut remaining,
                        &mut by_stmt,
                        None,
                        true,
                        0,
                    );
                }
            }
        }
        for (idx, prop) in decl.properties.iter().enumerate() {
            if remaining.is_empty() {
                break;
            }
            if !printed.get(idx).copied().unwrap_or(false) {
                scan_prop_for_offsets(
                    idx,
                    prop,
                    method,
                    &wanted,
                    &mut remaining,
                    &mut by_stmt,
                    &mut by_prop,
                );
            }
        }
        let unmatched: Vec<&'a str> = remaining
            .into_iter()
            .filter_map(|cu| wanted.get(&cu).copied())
            .collect();
        Some(PrimaryCtorComments {
            unmatched,
            by_stmt,
            by_prop,
        })
    }

    /// Whether statement `s` has pending user offset comments attached to it.
    pub(super) fn has_stmt_user_comments(&self, s: &Stmt) -> bool {
        self.stmt_comments
            .as_ref()
            .is_some_and(|m| m.contains_key(&names::addr(s)))
    }

    /// Emits any user offset comments attached to statement `s`.
    pub(super) fn emit_stmt_user_comments(&mut self, s: &Stmt) {
        let Some(lines) = self
            .stmt_comments
            .as_mut()
            .and_then(|m| m.remove(&names::addr(s)))
        else {
            return;
        };
        for (_, text) in lines {
            self.user_comment_lines(text);
        }
    }

    /// Splices any remaining unconsumed statement offset comments (whose target statement was
    /// skipped due to non-completing flow, nesting depth limit, `FallthroughTooBig`, etc.)
    /// at `cp` with indentation `indent`, preserving ascending bytecode-offset order and
    /// keeping all recorded spans UTF-16-exact.
    pub(super) fn flush_unconsumed_stmt_comments(&mut self, cp: OutCheckpoint, indent: usize) {
        if !self.emit() {
            return;
        }
        let Some(map) = self.stmt_comments.as_mut() else {
            return;
        };
        if map.is_empty() {
            return;
        }
        let mut leftover: Vec<(CodeUnit, &'a str)> = map.drain().flat_map(|(_, v)| v).collect();
        leftover.sort_by_key(|(cu, _)| *cu);
        let pad = Out::indent_prefix(indent);
        let mut buf = String::new();
        for (_, text) in leftover {
            for line in crate::comments::sanitize_user_comment_lines(text) {
                buf.push_str(&pad);
                if line.is_empty() {
                    buf.push_str("//\n");
                } else {
                    buf.push_str("// ");
                    buf.push_str(&line);
                    buf.push('\n');
                }
            }
        }
        if !buf.is_empty() {
            self.out.insert_at(cp, &buf);
        }
    }

    /// Builds [`LocalNavMeta`] for a `CodeFrame` only when `local_nav` is enabled; returns
    /// `None` (zero allocation) otherwise.
    pub(super) fn build_local_nav_meta(
        &self,
        method: Option<MethodId>,
        locals: &[LocalDecl],
        params: &[(LocalId, u16)],
        stmts: &[Stmt],
        scoped_blocks: &[&[Stmt]],
        exprs: &[&Expr],
    ) -> Option<Box<LocalNavMeta>> {
        if !self.out.local_nav_enabled() {
            return None;
        }
        let mut param_indices = vec![None; locals.len()];
        for &(id, idx) in params {
            if let Some(slot) = param_indices.get_mut(id.index()) {
                *slot = Some(idx);
            }
        }
        let mut def_ats = vec![None; locals.len()];
        if let Some(m) = method {
            collect_local_def_ats(stmts, m, &mut def_ats, 0);
            for b in scoped_blocks {
                collect_local_def_ats(b, m, &mut def_ats, 0);
            }
            for e in exprs {
                collect_expr_local_def_ats(e, m, &mut def_ats, 0);
            }
        }
        Some(Box::new(LocalNavMeta {
            param_indices,
            def_ats,
        }))
    }

    /// Records a [`LocalNavSpan`] for `id` covering UTF-16 range `[start, end)` when
    /// `local_nav` is enabled.
    pub(super) fn record_local_nav(&mut self, id: LocalId, start: u32, end: u32, is_decl: bool) {
        if !self.out.local_nav_enabled() || start >= end {
            return;
        }
        let Some(res) = self.resolve_local_nav_target(id) else {
            return;
        };
        self.out.push_local_nav(LocalNavSpan {
            start,
            end,
            method: res.method,
            local: res.local,
            is_decl,
            is_param: res.is_param,
            param_index: res.param_index,
            def_at: res.def_at,
            ty: res.ty,
        });
    }

    /// Resolves `id` in the innermost code frame (following [`LocalRole::Captured`] up to
    /// its enclosing code frame).
    fn resolve_local_nav_target(&self, id: LocalId) -> Option<ResolvedLocalNav> {
        let mut frame_idx = self.frames.len().checked_sub(1)?;
        let mut cur_id = id;
        for _ in 0..MAX_CLASS_NESTING {
            let Some(Frame::Code(cf)) = self.frames.get(frame_idx) else {
                return None;
            };
            let decl = cf.locals.get(cur_id.index())?;
            if let LocalRole::Captured(outer_id) = decl.role {
                // Walk down to the enclosing code frame below the enclosing class frame.
                let mut prev = frame_idx;
                let mut found_class = false;
                let mut enclosing_code = None;
                while prev > 0 {
                    prev -= 1;
                    match self.frames.get(prev) {
                        Some(Frame::Class(_)) => found_class = true,
                        Some(Frame::Code(_)) if found_class => {
                            enclosing_code = Some(prev);
                            break;
                        }
                        _ => {}
                    }
                }
                if let Some(next_idx) = enclosing_code {
                    frame_idx = next_idx;
                    cur_id = outer_id;
                    continue;
                }
            }
            let method = decl.origin.or(cf.method)?;
            let is_param = decl.role == LocalRole::Param;
            let meta = cf.local_nav.as_deref();
            let param_index =
                meta.and_then(|m| m.param_indices.get(cur_id.index()).copied().flatten());
            let def_at = meta.and_then(|m| m.def_ats.get(cur_id.index()).copied().flatten());
            let ty = decl.ty.class_id();
            return Some(ResolvedLocalNav {
                method,
                local: cur_id,
                is_param,
                param_index,
                def_at,
                ty,
            });
        }
        None
    }
}

/// Scans a Kotlin property's delegate or initialiser expression for primary-constructor
/// offset comments, attributing direct offsets to `by_prop[idx]` and nested statement
/// offsets to `by_stmt`.
fn scan_prop_for_offsets<'c>(
    idx: usize,
    prop: &crate::kotlin::PropertyAst,
    method: MethodId,
    wanted: &BTreeMap<CodeUnit, &'c str>,
    remaining: &mut BTreeSet<CodeUnit>,
    by_stmt: &mut HashMap<usize, Vec<(CodeUnit, &'c str)>>,
    by_prop: &mut HashMap<usize, Vec<&'c str>>,
) {
    let mut found: BTreeSet<CodeUnit> = BTreeSet::new();
    let expr = prop.delegate.as_ref().or(prop.init.as_ref());
    if let Some(e) = expr {
        collect_expr_offsets(e, method, remaining, &mut found, 0);
        if !found.is_empty() {
            let slot = by_prop.entry(idx).or_default();
            for cu in found {
                remaining.remove(&cu);
                if let Some(&text) = wanted.get(&cu) {
                    slot.push(text);
                }
            }
        }
        scan_expr_nested_stmts(e, method, wanted, remaining, by_stmt, None, true, 0);
    }
}

/// Walks statements in print order attributing matching `(method, CodeUnit)` offset
/// comments to the first statement whose direct expression subtree contains them.
#[allow(
    clippy::too_many_arguments,
    reason = "recursive pre-scan state shared across statement and expression helpers"
)]
fn scan_stmts_for_offsets<'c>(
    stmts: &[Stmt],
    method: MethodId,
    wanted: &BTreeMap<CodeUnit, &'c str>,
    remaining: &mut BTreeSet<CodeUnit>,
    by_stmt: &mut HashMap<usize, Vec<(CodeUnit, &'c str)>>,
    hoisted: Option<&HashSet<usize>>,
    kotlin: bool,
    depth: usize,
) {
    if remaining.is_empty() || depth > crate::MAX_DEPTH {
        return;
    }
    let slice = if kotlin {
        let reach = stmts
            .iter()
            .position(|s| kotlin::kt_cannot_complete(s, 0))
            .map_or(stmts.len(), |i| i + 1);
        stmts.get(..reach).unwrap_or(stmts)
    } else {
        stmts
    };
    for s in slice {
        if remaining.is_empty() {
            return;
        }
        if matches!(s, Stmt::CtorCall { implicit: true, .. }) {
            continue;
        }
        // Check expressions owned directly by `s`.
        let mut found: BTreeSet<CodeUnit> = BTreeSet::new();
        s.for_each_expr(|e| collect_expr_offsets(e, method, remaining, &mut found, depth + 1));
        // A non-hoisted `for` init prints inside the `for (...)` header, not via `stmt()`,
        // so attribute its offsets to the `for` statement itself.
        if let Stmt::For { init, .. } = s {
            let is_hoisted = !kotlin && hoisted.is_some_and(|h| h.contains(&names::addr(s)));
            if !is_hoisted && !kotlin {
                for init_s in init {
                    init_s.for_each_expr(|e| {
                        collect_expr_offsets(e, method, remaining, &mut found, depth + 1);
                    });
                }
            }
        }
        if !found.is_empty() {
            let slot = by_stmt.entry(names::addr(s)).or_default();
            for cu in found {
                remaining.remove(&cu);
                if let Some(&text) = wanted.get(&cu) {
                    slot.push((cu, text));
                }
            }
        }
        // Recurse into nested statement lists inside expressions (block lambdas, KBlocks, etc.).
        s.for_each_expr(|e| {
            scan_expr_nested_stmts(
                e,
                method,
                wanted,
                remaining,
                by_stmt,
                hoisted,
                kotlin,
                depth + 1,
            );
        });
        // Recurse into child statement lists.
        if let Stmt::For { init, body, .. } = s {
            // In Kotlin, `kt_for_stmt` always emits `init` statements via `kt_stmt` before `while`.
            let scan_init = kotlin || hoisted.is_some_and(|h| h.contains(&names::addr(s)));
            if scan_init {
                scan_stmts_for_offsets(
                    init,
                    method,
                    wanted,
                    remaining,
                    by_stmt,
                    hoisted,
                    kotlin,
                    depth + 1,
                );
            }
            scan_stmts_for_offsets(
                body,
                method,
                wanted,
                remaining,
                by_stmt,
                hoisted,
                kotlin,
                depth + 1,
            );
        } else {
            for list in s.child_lists() {
                scan_stmts_for_offsets(
                    list,
                    method,
                    wanted,
                    remaining,
                    by_stmt,
                    hoisted,
                    kotlin,
                    depth + 1,
                );
            }
        }
    }
}

/// Collects matching `(method, CodeUnit)` offsets from `e` and its sub-expressions without
/// descending into nested statement lists (those are attributed to their own statements).
fn collect_expr_offsets(
    e: &Expr,
    method: MethodId,
    remaining: &BTreeSet<CodeUnit>,
    out: &mut BTreeSet<CodeUnit>,
    depth: usize,
) {
    if depth > crate::MAX_DEPTH {
        return;
    }
    if let Some(p) = e.prov {
        if p.method == method && remaining.contains(&p.at) {
            out.insert(p.at);
        }
    }
    e.for_each_child(|c| collect_expr_offsets(c, method, remaining, out, depth + 1));
    e.for_each_block(|b| {
        if let Some(v) = &b.value {
            collect_expr_offsets(v, method, remaining, out, depth + 1);
        }
    });
}

/// Recurses into statements nested inside expressions (`LambdaBody::Block`, `KBlock::stmts`,
/// `TryExpr::finally`).
#[allow(
    clippy::too_many_arguments,
    reason = "recursive pre-scan state shared across statement and expression helpers"
)]
fn scan_expr_nested_stmts<'c>(
    e: &Expr,
    method: MethodId,
    wanted: &BTreeMap<CodeUnit, &'c str>,
    remaining: &mut BTreeSet<CodeUnit>,
    by_stmt: &mut HashMap<usize, Vec<(CodeUnit, &'c str)>>,
    hoisted: Option<&HashSet<usize>>,
    kotlin: bool,
    depth: usize,
) {
    if remaining.is_empty() || depth > crate::MAX_DEPTH {
        return;
    }
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &e.kind
    {
        scan_stmts_for_offsets(
            stmts,
            method,
            wanted,
            remaining,
            by_stmt,
            hoisted,
            kotlin,
            depth + 1,
        );
    }
    e.for_each_child(|c| {
        scan_expr_nested_stmts(
            c,
            method,
            wanted,
            remaining,
            by_stmt,
            hoisted,
            kotlin,
            depth + 1,
        );
    });
    e.for_each_block(|b| {
        scan_stmts_for_offsets(
            &b.stmts,
            method,
            wanted,
            remaining,
            by_stmt,
            hoisted,
            kotlin,
            depth + 1,
        );
        if let Some(v) = &b.value {
            scan_expr_nested_stmts(
                v,
                method,
                wanted,
                remaining,
                by_stmt,
                hoisted,
                kotlin,
                depth + 1,
            );
        }
    });
    for list in e.kind.stmt_lists() {
        scan_stmts_for_offsets(
            list,
            method,
            wanted,
            remaining,
            by_stmt,
            hoisted,
            kotlin,
            depth + 1,
        );
    }
}

fn note_def_at(def_ats: &mut [Option<CodeUnit>], local: LocalId, at: Option<CodeUnit>) {
    if let (Some(cu), Some(slot)) = (at, def_ats.get_mut(local.index())) {
        *slot = Some(match *slot {
            Some(prev) => prev.min(cu),
            None => cu,
        });
    }
}

/// Records the earliest bytecode definition offset for each local from AST provenance.
fn collect_local_def_ats(
    stmts: &[Stmt],
    method: MethodId,
    def_ats: &mut [Option<CodeUnit>],
    depth: usize,
) {
    if depth > crate::MAX_DEPTH {
        return;
    }
    for s in stmts {
        match s {
            Stmt::Declare {
                local,
                init: Some(e),
            } => note_def_at(def_ats, *local, expr_min_prov(e, method, 0)),
            Stmt::ForEach { var, iter, .. }
            | Stmt::ForIn {
                var, range: iter, ..
            } => {
                note_def_at(def_ats, *var, expr_min_prov(iter, method, 0));
            }
            Stmt::Try { resources, .. } => {
                for r in resources {
                    if let Some(e) = &r.init {
                        note_def_at(def_ats, r.local, expr_min_prov(e, method, 0));
                    }
                }
            }
            _ => {}
        }
        s.for_each_expr(|e| collect_expr_local_def_ats(e, method, def_ats, depth + 1));
        for list in s.child_lists() {
            collect_local_def_ats(list, method, def_ats, depth + 1);
        }
    }
}

fn collect_expr_local_def_ats(
    e: &Expr,
    method: MethodId,
    def_ats: &mut [Option<CodeUnit>],
    depth: usize,
) {
    if depth > crate::MAX_DEPTH {
        return;
    }
    match &e.kind {
        ExprKind::Assign { target, value, .. } => {
            if let ExprKind::Local(id) = target.kind {
                let at = e
                    .prov
                    .filter(|p| p.method == method)
                    .map(|p| p.at)
                    .or_else(|| expr_min_prov(value, method, 0));
                note_def_at(def_ats, id, at);
            }
        }
        ExprKind::When(w) => {
            if let Some(s) = &w.subject {
                if let Some(b) = s.binding {
                    note_def_at(def_ats, b, expr_min_prov(&s.e, method, 0));
                }
            }
        }
        ExprKind::Lambda {
            body: LambdaBody::Block(stmts),
            ..
        } => collect_local_def_ats(stmts, method, def_ats, depth + 1),
        _ => {}
    }
    e.for_each_child(|c| collect_expr_local_def_ats(c, method, def_ats, depth + 1));
    e.for_each_block(|b| {
        collect_local_def_ats(&b.stmts, method, def_ats, depth + 1);
        if let Some(v) = &b.value {
            collect_expr_local_def_ats(v, method, def_ats, depth + 1);
        }
    });
    for list in e.kind.stmt_lists() {
        collect_local_def_ats(list, method, def_ats, depth + 1);
    }
}

fn expr_min_prov(e: &Expr, method: MethodId, depth: usize) -> Option<CodeUnit> {
    if depth > crate::MAX_DEPTH {
        return None;
    }
    let mut best = e.prov.filter(|p| p.method == method).map(|p| p.at);
    e.for_each_child(|c| {
        if let Some(at) = expr_min_prov(c, method, depth + 1) {
            best = Some(best.map_or(at, |b| b.min(at)));
        }
    });
    best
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
