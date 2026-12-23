//! The Kotlin printer (`docs/KOTLIN.md` §5).
//!
//! [`print_kotlin`] prints a unit over the same AST, [`PrintContext`] and alias table as
//! [`print_java`](crate::print_java), in two runs like it: a dry run collects the top-level
//! types the text names, the imports are decided from them, and the real run writes the
//! text and the source map. It shares the Java printer's frames, local naming (with
//! Kotlin's identifier rules), nesting budgets and source map; every syntactic decision is
//! Kotlin's and lives in this module:
//!
//! - names (§5.1): [`kotlin_name`] prints a name bare or in backticks, or finds it
//!   unprintable; packages and imports escape each segment; a member prints under its JVM
//!   name;
//! - declarations (§5.2): from [`ClassAst::kotlin`](crate::ClassAst::kotlin) and
//!   [`MethodAst::kotlin`](crate::MethodAst::kotlin) when a pass filled them, otherwise from
//!   the JVM declarations in their JVM-faithful form; a declaration with no Kotlin form
//!   prints a marker kotlinc rejects and is listed in [`KotlinOutput::no_form`];
//! - the static members a class keeps, in its companion object ([`statics`]);
//! - types (§5.3) through the mapped-types table, with `?` where the type is nullable;
//! - literals and comments (§5.4), every `/*` and `*/` of a comment's text broken;
//! - the statement and expression forms of §5.5;
//! - the binding rules of §5.6, among them [`mapped_builtin`]'s table.

mod decl;
mod expr;
mod names;
mod statics;
mod stmt;
mod types;

use std::collections::{BTreeSet, HashMap};

use dexrs_model::{FieldId, MethodId, Symbols, TypeId};

use super::{PrintContext, Printer};
use crate::env::NameEnv;
use crate::kotlin::KotlinUnit;
use crate::nav::{
    LocalNavSpan, NavKind, NavSpan, NavSpans, NavTarget, kotlin_import_ident_range,
    normalize_local_nav, shift_local_nav, utf16_len,
};
use crate::source_map::SourceMap;
use crate::unit::{MemberKey, UnitAst};
pub(super) use stmt::kt_cannot_complete;

pub use decl::kotlin_accessor_name_prints;
pub use expr::kotlin_cast_prints_non_null;
pub use names::{
    KOTLIN_HARD_KEYWORDS, is_kotlin_hard_keyword, is_kotlin_identifier, java_property_name,
    kotlin_name,
};

/// A unit printed as Kotlin (`docs/KOTLIN.md` §5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KotlinOutput {
    /// The file annotations, printed before the package header: `@file:JvmName("X")`,
    /// `@file:JvmMultifileClass` (`docs/KOTLIN.md` §1.3).
    pub file_annotations: Vec<String>,
    /// The package, dotted and unescaped; empty for the root package.
    pub package: String,
    /// The import paths, escaped as printed, without `import ` (sorted); `a.b.C as D` for
    /// an import under another name.
    pub imports: Vec<String>,
    /// The declarations, UTF-8, lines ended by `\n`; [`source_map`](Self::source_map) is
    /// relative to it.
    pub body: String,
    /// The source map of [`body`](Self::body).
    pub source_map: SourceMap,
    /// The path of the unit's own file (`com/x/Name.kt`): the top-level class's simple
    /// name, or for a facade its printed name without a trailing `Kt` (`docs/KOTLIN.md`
    /// §1.3). A file group's file is named by `export`.
    pub path: String,
    /// The members whose text holds a nesting marker, sorted (as
    /// [`JavaOutput::too_deep`](crate::JavaOutput::too_deep)).
    pub too_deep: Vec<MemberKey>,
    /// The classes the text could not name somewhere, sorted (as
    /// [`JavaOutput::obscured`](crate::JavaOutput::obscured)).
    pub obscured: Vec<String>,
    /// The simple names of the top-level types this unit printed qualified although it
    /// names them (`docs/KOTLIN.md` §1.3: a group whose units import a name another unit
    /// prints qualified splits), sorted.
    pub qualified: Vec<String>,
    /// The members whose text holds a "no Kotlin form" marker, with the reason
    /// (`no Kotlin form: <what>`), sorted. A [`MemberKey::Class`] entry is a class with no
    /// Kotlin form (`docs/KOTLIN.md` §5.2, §6.2): its unit falls back to Java. A method or
    /// field entry drops that member a tier (§6.1).
    pub no_form: Vec<(MemberKey, Box<str>)>,
    /// Identifier navigation spans relative to [`body`](Self::body) (matching
    /// [`source_map`](Self::source_map)), in canonical order, when
    /// [`PrintOptions::nav`](crate::PrintOptions::nav) is `true`; `None` when `false`.
    pub nav: Option<NavSpans>,
    /// Resolved navigation targets for entries in [`imports`](Self::imports), sorted by
    /// import path. Empty when [`PrintOptions::nav`](crate::PrintOptions::nav) is `false`.
    pub import_targets: Vec<(String, NavTarget)>,
    /// Local variable and parameter navigation spans relative to [`body`](Self::body)
    /// (matching [`source_map`](Self::source_map)), in canonical order, when
    /// [`PrintOptions::local_nav`](crate::PrintOptions::local_nav) is `true`; `None` when
    /// `false`.
    pub local_nav: Option<Vec<LocalNavSpan>>,
}

impl KotlinOutput {
    /// The text of the unit as a file of its own: the file annotations, the package
    /// header, the imports and the body.
    #[must_use]
    pub fn file_text(&self) -> String {
        let mut s = self.header();
        s.push_str(&self.body);
        s
    }

    /// The source map of [`file_text`](Self::file_text): [`source_map`](Self::source_map)
    /// moved past the header.
    #[must_use]
    pub fn file_source_map(&self) -> SourceMap {
        let shift = u32::try_from(self.header().encode_utf16().count()).unwrap_or(u32::MAX);
        let mut m = self.source_map.clone();
        for s in m.spans.iter_mut().chain(m.synthesised.iter_mut()) {
            s.start = s.start.saturating_add(shift);
            s.end = s.end.saturating_add(shift);
        }
        m
    }

    /// The navigation spans of [`file_text`](Self::file_text): header
    /// [`NavKind::Import`] spans combined with [`nav`](Self::nav) moved past the header,
    /// in canonical order. Returns `None` when [`nav`](Self::nav) is `None`.
    #[must_use]
    pub fn file_nav(&self) -> Option<NavSpans> {
        let body_nav = self.nav.as_ref()?;
        let mut out = NavSpans::new();
        let mut pos: u32 = 0;
        for a in &self.file_annotations {
            pos = pos.saturating_add(utf16_len(a)).saturating_add(1);
        }
        if !self.file_annotations.is_empty() {
            pos = pos.saturating_add(1);
        }
        if !self.package.is_empty() {
            pos = pos
                .saturating_add(utf16_len("package "))
                .saturating_add(utf16_len(&names::escape_path(&self.package)))
                .saturating_add(2);
        }
        for i in &self.imports {
            pos = pos.saturating_add(utf16_len("import "));
            let path_start = pos;
            pos = pos.saturating_add(utf16_len(i)).saturating_add(1);
            if let Ok(idx) = self
                .import_targets
                .binary_search_by(|(k, _)| k.as_str().cmp(i.as_str()))
            {
                if let Some((_, target)) = self.import_targets.get(idx) {
                    let (rs, re) = kotlin_import_ident_range(i);
                    let start = path_start.saturating_add(rs);
                    let end = path_start.saturating_add(re);
                    if start < end {
                        out.spans.push(NavSpan {
                            start,
                            end,
                            kind: NavKind::Import,
                            target: *target,
                        });
                    }
                }
            }
        }
        if !self.imports.is_empty() {
            pos = pos.saturating_add(1);
        }
        for s in &body_nav.spans {
            out.spans.push(NavSpan {
                start: s.start.saturating_add(pos),
                end: s.end.saturating_add(pos),
                kind: s.kind,
                target: s.target,
            });
        }
        out.normalize();
        Some(out)
    }

    /// The local variable navigation spans of [`file_text`](Self::file_text):
    /// [`local_nav`](Self::local_nav) shifted past the header. Returns `None` when
    /// [`local_nav`](Self::local_nav) is `None`.
    #[must_use]
    pub fn file_local_nav(&self) -> Option<Vec<LocalNavSpan>> {
        let mut spans = self.local_nav.clone()?;
        let shift = utf16_len(&self.header());
        shift_local_nav(&mut spans, shift);
        Some(spans)
    }

    /// The file annotations, the package header and the imports, each followed by a
    /// blank line when present.
    #[must_use]
    pub fn header(&self) -> String {
        let mut s = String::new();
        for a in &self.file_annotations {
            s.push_str(a);
            s.push('\n');
        }
        if !self.file_annotations.is_empty() {
            s.push('\n');
        }
        if !self.package.is_empty() {
            s.push_str("package ");
            s.push_str(&names::escape_path(&self.package));
            s.push_str("\n\n");
        }
        for i in &self.imports {
            s.push_str("import ");
            s.push_str(i);
            s.push('\n');
        }
        if !self.imports.is_empty() {
            s.push('\n');
        }
        s
    }
}

/// How a JDK member that Kotlin maps to a builtin prints (`docs/KOTLIN.md` §5.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BuiltinForm {
    /// A property, `recv.name`.
    Property,
    /// A call, `recv.name(args)`.
    Call,
    /// A member the Kotlin type does not expose: a call on the receiver cast to this Java
    /// class, `(recv as java.lang.Object).wait()`, under the JVM name.
    JavaReceiver(&'static str),
}

/// A JDK method's Kotlin name and form ([`mapped_builtin`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MappedBuiltin {
    /// The name printed.
    pub name: &'static str,
    /// How it prints.
    pub form: BuiltinForm,
}

/// One row of the mapped-builtins table: the declaring JDK class (a descriptor), the
/// method's name and descriptor, and how Kotlin prints it.
struct BuiltinRow {
    owner: &'static str,
    name: &'static str,
    desc: &'static str,
    kotlin: &'static str,
    form: BuiltinForm,
}

const fn row(
    owner: &'static str,
    name: &'static str,
    desc: &'static str,
    kotlin: &'static str,
    form: BuiltinForm,
) -> BuiltinRow {
    BuiltinRow {
        owner,
        name,
        desc,
        kotlin,
        form,
    }
}

use BuiltinForm::{Call, JavaReceiver, Property};

/// The mapped-builtins table of `docs/KOTLIN.md` §5.6.
const BUILTINS: &[BuiltinRow] = &[
    row(
        "Ljava/util/List;",
        "remove",
        "(I)Ljava/lang/Object;",
        "removeAt",
        Call,
    ),
    row("Ljava/lang/String;", "length", "()I", "length", Property),
    row(
        "Ljava/lang/CharSequence;",
        "length",
        "()I",
        "length",
        Property,
    ),
    row("Ljava/util/Collection;", "size", "()I", "size", Property),
    row("Ljava/util/Map;", "size", "()I", "size", Property),
    row(
        "Ljava/util/Map;",
        "keySet",
        "()Ljava/util/Set;",
        "keys",
        Property,
    ),
    row(
        "Ljava/util/Map;",
        "values",
        "()Ljava/util/Collection;",
        "values",
        Property,
    ),
    row(
        "Ljava/util/Map;",
        "entrySet",
        "()Ljava/util/Set;",
        "entries",
        Property,
    ),
    row("Ljava/lang/String;", "charAt", "(I)C", "get", Call),
    row("Ljava/lang/CharSequence;", "charAt", "(I)C", "get", Call),
    row("Ljava/lang/Number;", "intValue", "()I", "toInt", Call),
    row("Ljava/lang/Number;", "longValue", "()J", "toLong", Call),
    row("Ljava/lang/Number;", "shortValue", "()S", "toShort", Call),
    row("Ljava/lang/Number;", "byteValue", "()B", "toByte", Call),
    row("Ljava/lang/Number;", "floatValue", "()F", "toFloat", Call),
    row("Ljava/lang/Number;", "doubleValue", "()D", "toDouble", Call),
    row("Ljava/lang/Enum;", "ordinal", "()I", "ordinal", Property),
    row(
        "Ljava/lang/Enum;",
        "name",
        "()Ljava/lang/String;",
        "name",
        Property,
    ),
    row(
        "Ljava/lang/Throwable;",
        "getMessage",
        "()Ljava/lang/String;",
        "message",
        Property,
    ),
    row(
        "Ljava/lang/Throwable;",
        "getCause",
        "()Ljava/lang/Throwable;",
        "cause",
        Property,
    ),
    row(
        "Ljava/lang/Object;",
        "getClass",
        "()Ljava/lang/Class;",
        "javaClass",
        Property,
    ),
    row(
        "Ljava/util/Map$Entry;",
        "getKey",
        "()Ljava/lang/Object;",
        "key",
        Property,
    ),
    row(
        "Ljava/util/Map$Entry;",
        "getValue",
        "()Ljava/lang/Object;",
        "value",
        Property,
    ),
    row(
        "Ljava/lang/Object;",
        "wait",
        "()V",
        "wait",
        JavaReceiver("java.lang.Object"),
    ),
    row(
        "Ljava/lang/Object;",
        "wait",
        "(J)V",
        "wait",
        JavaReceiver("java.lang.Object"),
    ),
    row(
        "Ljava/lang/Object;",
        "wait",
        "(JI)V",
        "wait",
        JavaReceiver("java.lang.Object"),
    ),
    row(
        "Ljava/lang/Object;",
        "notify",
        "()V",
        "notify",
        JavaReceiver("java.lang.Object"),
    ),
    row(
        "Ljava/lang/Object;",
        "notifyAll",
        "()V",
        "notifyAll",
        JavaReceiver("java.lang.Object"),
    ),
    row(
        "Ljava/lang/Character;",
        "charValue",
        "()C",
        "charValue",
        JavaReceiver("java.lang.Character"),
    ),
    row(
        "Ljava/lang/Boolean;",
        "booleanValue",
        "()Z",
        "booleanValue",
        JavaReceiver("java.lang.Boolean"),
    ),
];

/// The boxes whose `xValue()` methods are [`Number`]'s (`Integer.intValue()` declared on
/// the box).
const NUMBER_BOXES: &[&str] = &[
    "Ljava/lang/Integer;",
    "Ljava/lang/Long;",
    "Ljava/lang/Short;",
    "Ljava/lang/Byte;",
    "Ljava/lang/Float;",
    "Ljava/lang/Double;",
];

/// How Kotlin prints JDK method `m`, when Kotlin maps it to a builtin member
/// (`docs/KOTLIN.md` §5.6): `List.remove(int)` as `removeAt`, `String.length()` as
/// `length`, `Collection.size()` as `size`, `CharSequence.charAt` as `get`,
/// `Number.intValue()` and the others as `toInt()` and the like, `Enum.ordinal()` and
/// `name()` as `ordinal` and `name`, `Throwable.getMessage()` and `getCause()` as `message`
/// and `cause`, `Object.getClass()` as `javaClass`, `Map.Entry.getKey()` and `getValue()` as
/// `key` and `value`, `Map.keySet()`, `values()` and `entrySet()` as `keys`, `values` and
/// `entries`, and `Object.wait`, `notify` and `notifyAll` (and the boxes' `charValue` and
/// `booleanValue`, which Kotlin does not expose either) on the receiver cast to the Java
/// class. The method matches when its declaring class is the row's JDK class or, by the
/// supertypes `env` records ([`NameEnv::add_supertypes`]), a subtype of it, with the
/// row's name and descriptor. `None` for every other method.
#[must_use]
pub fn mapped_builtin(symbols: &Symbols, env: &NameEnv, m: MethodId) -> Option<MappedBuiltin> {
    let sym = symbols.get_method(m)?;
    let name = symbols.get_string(sym.name)?;
    if !BUILTINS.iter().any(|r| r.name == name) {
        return None;
    }
    let class_desc = names::type_descriptor(symbols, sym.class);
    let is_ref = class_desc.is_some_and(|d| d.starts_with('L') || d.starts_with('['));
    for r in BUILTINS {
        if r.name != name || !names::proto_matches(symbols, sym.proto, r.desc) {
            continue;
        }
        // `java.lang.Object`'s final methods (`getClass`, `wait`, `notify`, `notifyAll`)
        // apply to every reference type (interfaces, arrays and classes alike) even when
        // `Ljava/lang/Object;` is absent from `env.supertypes`.
        let hit = if r.owner == "Ljava/lang/Object;" {
            is_ref
        } else {
            env.any_in_walk(sym.class, |t| {
                names::type_descriptor(symbols, t).is_some_and(|o| {
                    o == r.owner || (r.owner == "Ljava/lang/Number;" && NUMBER_BOXES.contains(&o))
                })
            })
        };
        if hit {
            return Some(MappedBuiltin {
                name: r.kotlin,
                form: r.form,
            });
        }
    }
    None
}

/// Prints `unit` as Kotlin (`docs/KOTLIN.md` §5), with the Kotlin facts of
/// [`UnitAst::kotlin`] (a facade prints as top-level declarations).
#[must_use]
pub fn print_kotlin(unit: &UnitAst, ctx: &PrintContext<'_>) -> KotlinOutput {
    let mut dry = Printer::new(unit, ctx, false);
    dry.kt = true;
    dry.ktp.field_props = field_props(unit);
    dry.kt_unit();
    let referenced = std::mem::take(&mut dry.referenced);
    let mut heads = std::mem::take(&mut dry.heads);
    let top_targets = std::mem::take(&mut dry.top_targets);
    let field_props = std::mem::take(&mut dry.ktp.field_props);
    drop(dry);

    let mut p = Printer::new(unit, ctx, true);
    p.kt = true;
    p.ktp.field_props = field_props;
    p.top_targets = top_targets;
    p.kt_decide_imports(&referenced);
    heads.extend(p.unit_names.iter().cloned());
    heads.extend(p.type_params.iter().cloned());
    p.avoid = heads;
    p.kt_unit();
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
    let path = p.kt_path();
    KotlinOutput {
        file_annotations: p.kt_file_annotations(),
        package: p.pkg.clone(),
        imports: std::mem::take(&mut p.imports),
        body: std::mem::take(&mut p.out.buf),
        source_map,
        path,
        too_deep: std::mem::take(&mut p.too_deep).into_iter().collect(),
        obscured: std::mem::take(&mut p.obscured_names).into_iter().collect(),
        qualified: std::mem::take(&mut p.ktp.qualified).into_iter().collect(),
        no_form: std::mem::take(&mut p.ktp.no_form).into_iter().collect(),
        nav,
        import_targets: std::mem::take(&mut p.ktp.import_targets),
        local_nav,
    }
}

/// The Kotlin printer's own state ([`Printer::ktp`]).
#[derive(Default)]
pub(super) struct KtPrint<'a> {
    /// The simple names printed qualified although referenced.
    pub qualified: BTreeSet<String>,
    /// The members with a "no Kotlin form" marker.
    pub no_form: BTreeSet<(MemberKey, Box<str>)>,
    /// Resolved targets for emitted imports, sorted by import string (only when `nav`).
    pub import_targets: Vec<(String, NavTarget)>,
    /// The enclosing jump targets, innermost last ([`stmt`]).
    pub(self) jumps: Vec<stmt::Jump<'a>>,
    /// The labels of the enclosing lambdas, innermost last, for `return@label`.
    pub lambdas: Vec<String>,
    /// The next number for a synthesised label.
    pub next_label: u32,
    /// Whether a property accessor's body is being printed (`field` is reserved there).
    pub in_accessor: bool,
    /// In a Kotlin extension function, the JVM parameter printed as `this`, with the frame
    /// depth of the function's body: a member printed in place inside that body (an anonymous
    /// object's) pushes frames of its own, and its locals never print as `this`. The third
    /// element is the function's name, the label a capture of the receiver inside such a
    /// member prints with (`this@name`).
    pub this_local: Option<(crate::expr::LocalId, usize, Option<Box<str>>)>,
    /// The classes of the unit whose leftover statics print outside the class body
    /// ([`statics`]).
    pub static_owners: BTreeSet<TypeId>,
    /// The `init` block of a companion holding leftover statics, while it prints.
    pub(self) static_init: Option<statics::StaticInitScope>,
    /// The properties the unit declares, by backing field.
    pub field_props: HashMap<FieldId, FieldProp<'a>>,
}

/// The property a field backs, as its declaration prints it: an access to the field names it so.
#[derive(Clone, Copy, Debug)]
pub(in crate::print) struct FieldProp<'a> {
    /// The property's name.
    pub name: &'a str,
    /// Whether reading the property reads the field (it has no custom getter).
    pub read: bool,
    /// Whether writing the property writes the field and does nothing else (it has no custom
    /// accessor).
    pub write: bool,
}

/// The properties `unit` declares, by backing field. A delegated property's field holds the
/// delegate, not the value, so an access to it is not the property's.
fn field_props(unit: &UnitAst) -> HashMap<FieldId, FieldProp<'_>> {
    unit.classes
        .iter()
        .filter_map(|c| c.kotlin.as_deref())
        .flat_map(|k| &k.properties)
        .filter(|p| p.delegate.is_none())
        .filter_map(|p| {
            let prop = FieldProp {
                name: &p.name,
                read: p.get_body.is_none(),
                write: p.get_body.is_none() && p.set_body.is_none(),
            };
            Some((p.field?, prop))
        })
        .collect()
}

impl Printer<'_> {
    /// The unit's Kotlin facts.
    fn kt_unit_facts(&self) -> Option<&KotlinUnit> {
        self.unit.kotlin.as_ref()
    }
}
