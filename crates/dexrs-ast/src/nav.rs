//! Identifier navigation spans for printed Java and Kotlin output.
//!
//! When [`PrintOptions::nav`](crate::PrintOptions::nav) is enabled, the Java and Kotlin
//! printers record the exact half-open UTF-16 code-unit range `[start, end)` of every
//! printed symbol identifier (declarations, calls, field reads and writes, creations,
//! casts, `instanceof`/`is` tests, class literals, catch types, type references, imports,
//! and generic type arguments) along with its resolved [`NavTarget`].
//!
//! When `PrintOptions::nav` is `false` (the default), no [`NavSpan`]s are collected or
//! allocated.

use dexrs_model::{ClassId, CodeUnit, FieldId, MethodId, TypeId};

use crate::expr::LocalId;

/// The syntactic role of a printed identifier in navigation data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NavKind {
    /// A method, function, or constructor invocation (including method/callable references).
    Call,
    /// A field, property, or enum constant read.
    FieldRead,
    /// A field or property write (assignment, compound assignment, increment/decrement).
    FieldWrite,
    /// An object or array creation (`new Foo(...)`, `Foo(...)`, `new Foo[...]`, `Foo::new`).
    New,
    /// A type cast (`(Foo) x`, `x as Foo`, `x as? Foo`).
    Cast,
    /// An `instanceof`, `is`, or `!is` type test.
    InstanceOf,
    /// A class literal (`Foo.class`, `Foo::class`).
    ClassLit,
    /// A caught exception type in a `catch` clause.
    Catch,
    /// A type use in declarations, fields, parameters, returns, locals, supertypes,
    /// annotations, qualifiers, or `Outer.this`/`Outer.super`.
    Type,
    /// An imported identifier in an `import` declaration.
    Import,
    /// A generic type argument (`List<Foo>`, `m.<Bar>()`).
    TypeArg,
    /// A class, interface, enum, annotation, record, or object declaration identifier.
    DeclClass,
    /// A field, enum constant, record component, or property declaration identifier.
    DeclField,
    /// A method, constructor, or function declaration identifier.
    DeclMethod,
}

impl NavKind {
    /// The canonical string tag used in `nav.jsonl` (`"k"` field).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Call => "call",
            Self::FieldRead => "field_read",
            Self::FieldWrite => "field_write",
            Self::New => "new",
            Self::Cast => "cast",
            Self::InstanceOf => "instanceof",
            Self::ClassLit => "class_lit",
            Self::Catch => "catch",
            Self::Type => "type",
            Self::Import => "import",
            Self::TypeArg => "type_arg",
            Self::DeclClass => "decl_class",
            Self::DeclField => "decl_field",
            Self::DeclMethod => "decl_method",
        }
    }
}

/// The resolved program symbol a printed identifier refers to or declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NavTarget {
    /// A type (defined or external/framework class).
    Type(TypeId),
    /// A program-defined class declaration.
    Class(ClassId),
    /// A field.
    Field(FieldId),
    /// A method or constructor.
    Method(MethodId),
}

impl NavTarget {
    /// Short kind tag used in `nav.jsonl` (`"t"` field): `"t"`, `"c"`, `"f"`, or `"m"`.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Type(_) => "t",
            Self::Class(_) => "c",
            Self::Field(_) => "f",
            Self::Method(_) => "m",
        }
    }

    /// The numeric raw identifier used in `nav.jsonl` (`"id"` field).
    #[must_use]
    pub const fn raw_id(self) -> u32 {
        match self {
            Self::Type(id) => id.0,
            Self::Class(id) => id.0,
            Self::Field(id) => id.0,
            Self::Method(id) => id.0,
        }
    }
}

/// One identifier navigation span: half-open UTF-16 code-unit range `[start, end)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NavSpan {
    /// The first UTF-16 code unit of the printed identifier.
    pub start: u32,
    /// One past the last UTF-16 code unit of the printed identifier.
    pub end: u32,
    /// The syntactic role of this identifier occurrence.
    pub kind: NavKind,
    /// The resolved target symbol.
    pub target: NavTarget,
}

impl NavSpan {
    /// Whether UTF-16 code-unit position `pos` lies in `[start, end)`.
    #[must_use]
    pub const fn contains(&self, pos: u32) -> bool {
        self.start <= pos && pos < self.end
    }
}

/// The identifier navigation spans of one printed unit or file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavSpans {
    /// Spans in canonical `nav.jsonl` order: sorted by
    /// `(start, end, kind.as_str(), target.tag(), target.raw_id())`, deduplicated.
    pub spans: Vec<NavSpan>,
}

impl NavSpans {
    /// An empty collection of navigation spans.
    #[must_use]
    pub const fn new() -> Self {
        Self { spans: Vec::new() }
    }

    /// Whether no spans are recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    /// The number of recorded spans.
    #[must_use]
    pub fn len(&self) -> usize {
        self.spans.len()
    }

    /// Sorts spans into canonical `nav.jsonl` order `(s, e, k, t, id)` and removes
    /// duplicates.
    pub fn normalize(&mut self) {
        self.spans.sort_by(|a, b| {
            a.start
                .cmp(&b.start)
                .then(a.end.cmp(&b.end))
                .then(a.kind.as_str().cmp(b.kind.as_str()))
                .then(a.target.tag().cmp(b.target.tag()))
                .then(a.target.raw_id().cmp(&b.target.raw_id()))
        });
        self.spans.dedup();
    }

    /// Adds `offset` (saturating) to `start` and `end` of every span in place.
    pub fn shift(&mut self, offset: u32) {
        for s in &mut self.spans {
            s.start = s.start.saturating_add(offset);
            s.end = s.end.saturating_add(offset);
        }
    }

    /// Returns a copy with every span shifted by `offset`.
    #[must_use]
    pub fn shifted(&self, offset: u32) -> Self {
        let mut copy = self.clone();
        copy.shift(offset);
        copy
    }

    /// Returns all spans containing UTF-16 code-unit position `pos`.
    pub fn at(&self, pos: u32) -> impl Iterator<Item = &NavSpan> {
        self.spans.iter().filter(move |s| s.contains(pos))
    }
}

/// One local variable or parameter occurrence span in printed Java or Kotlin output:
/// half-open UTF-16 code-unit range `[start, end)`.
///
/// Collected only when [`PrintOptions::local_nav`](crate::PrintOptions::local_nav) is
/// `true` (separate from [`PrintOptions::nav`](crate::PrintOptions::nav) so `nav.jsonl`
/// stays byte-identical).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LocalNavSpan {
    /// The first UTF-16 code unit of the printed local or parameter identifier.
    pub start: u32,
    /// One past the last UTF-16 code unit of the printed local or parameter identifier.
    pub end: u32,
    /// The declaring method (for an inlined lambda local, its
    /// [`LocalDecl::origin`](crate::LocalDecl::origin) when set, else the printed method).
    pub method: MethodId,
    /// The local table index in the declaring code frame.
    pub local: LocalId,
    /// Whether this occurrence is a declaration site (parameter, local declaration, loop
    /// variable, catch parameter, try resource, lambda parameter, or `when` binding).
    pub is_decl: bool,
    /// Whether this local is a method parameter (`LocalRole::Param`).
    pub is_param: bool,
    /// Zero-based parameter index in the method's parameter list (`this` excluded) when
    /// `is_param` is `true`; `None` for non-parameter locals.
    pub param_index: Option<u16>,
    /// The bytecode code-unit offset where this local's initial value was defined, if known.
    pub def_at: Option<CodeUnit>,
    /// The erased [`TypeId`] of the local's declared class type, if it is a class type.
    pub ty: Option<TypeId>,
}

impl LocalNavSpan {
    /// Whether UTF-16 code-unit position `pos` lies in `[start, end)`.
    #[must_use]
    pub const fn contains(&self, pos: u32) -> bool {
        self.start <= pos && pos < self.end
    }
}

/// Sorts local navigation spans into canonical order and removes duplicates.
pub fn normalize_local_nav(spans: &mut Vec<LocalNavSpan>) {
    spans.sort_by(|a, b| {
        a.start
            .cmp(&b.start)
            .then(a.end.cmp(&b.end))
            .then(a.method.cmp(&b.method))
            .then(a.local.cmp(&b.local))
            .then(a.is_decl.cmp(&b.is_decl))
    });
    spans.dedup();
}

/// Adds `offset` (saturating) to `start` and `end` of every local navigation span in place.
pub fn shift_local_nav(spans: &mut [LocalNavSpan], offset: u32) {
    for s in spans {
        s.start = s.start.saturating_add(offset);
        s.end = s.end.saturating_add(offset);
    }
}

/// Returns the UTF-16 code-unit range `[start, end)` of the imported identifier segment
/// inside a Kotlin import path (the string after `"import "`, such as `"a.b.Foo"`,
/// ``"a.b.`when`"``, or `"a.b.Foo as Bar"`, yielding the range of `"Foo"` or ``"`when`"``).
#[must_use]
pub fn kotlin_import_ident_range(import_path: &str) -> (u32, u32) {
    let bytes = import_path.as_bytes();
    let mut in_backtick = false;
    let mut last_as = None;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'`' {
            in_backtick = !in_backtick;
        } else if !in_backtick && bytes.get(i..).is_some_and(|rest| rest.starts_with(b" as ")) {
            last_as = Some(i);
        }
    }
    let target_part = last_as
        .and_then(|i| import_path.get(..i))
        .unwrap_or(import_path);
    let mut in_backtick = false;
    let mut last_dot = None;
    for (i, &b) in target_part.as_bytes().iter().enumerate() {
        if b == b'`' {
            in_backtick = !in_backtick;
        } else if !in_backtick && b == b'.' {
            last_dot = Some(i);
        }
    }
    let (prefix_bytes, ident) = match last_dot {
        Some(dot) => (dot + 1, target_part.get(dot + 1..).unwrap_or("")),
        None => (0, target_part),
    };
    let prefix = target_part.get(..prefix_bytes).unwrap_or("");
    let start = utf16_len(prefix);
    let end = start.saturating_add(utf16_len(ident));
    (start, end)
}

/// Length of `s` in UTF-16 code units, saturating at `u32::MAX`.
pub(crate) fn utf16_len(s: &str) -> u32 {
    let units = if s.is_ascii() {
        s.len()
    } else {
        s.chars().map(char::len_utf16).sum()
    };
    u32::try_from(units).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_kind_and_target_tags_match_contract() {
        assert_eq!(NavKind::Call.as_str(), "call");
        assert_eq!(NavKind::FieldRead.as_str(), "field_read");
        assert_eq!(NavKind::FieldWrite.as_str(), "field_write");
        assert_eq!(NavKind::New.as_str(), "new");
        assert_eq!(NavKind::Cast.as_str(), "cast");
        assert_eq!(NavKind::InstanceOf.as_str(), "instanceof");
        assert_eq!(NavKind::ClassLit.as_str(), "class_lit");
        assert_eq!(NavKind::Catch.as_str(), "catch");
        assert_eq!(NavKind::Type.as_str(), "type");
        assert_eq!(NavKind::Import.as_str(), "import");
        assert_eq!(NavKind::TypeArg.as_str(), "type_arg");
        assert_eq!(NavKind::DeclClass.as_str(), "decl_class");
        assert_eq!(NavKind::DeclField.as_str(), "decl_field");
        assert_eq!(NavKind::DeclMethod.as_str(), "decl_method");

        assert_eq!(NavTarget::Type(TypeId(1)).tag(), "t");
        assert_eq!(NavTarget::Type(TypeId(1)).raw_id(), 1);
        assert_eq!(NavTarget::Class(ClassId(2)).tag(), "c");
        assert_eq!(NavTarget::Class(ClassId(2)).raw_id(), 2);
        assert_eq!(NavTarget::Field(FieldId(3)).tag(), "f");
        assert_eq!(NavTarget::Field(FieldId(3)).raw_id(), 3);
        assert_eq!(NavTarget::Method(MethodId(4)).tag(), "m");
        assert_eq!(NavTarget::Method(MethodId(4)).raw_id(), 4);
    }

    #[test]
    fn normalize_sorts_canonically_and_dedups() {
        let mut nav = NavSpans {
            spans: vec![
                NavSpan {
                    start: 10,
                    end: 13,
                    kind: NavKind::Type,
                    target: NavTarget::Type(TypeId(5)),
                },
                NavSpan {
                    start: 4,
                    end: 7,
                    kind: NavKind::Call,
                    target: NavTarget::Method(MethodId(2)),
                },
                NavSpan {
                    start: 10,
                    end: 13,
                    kind: NavKind::Cast,
                    target: NavTarget::Type(TypeId(5)),
                },
                NavSpan {
                    start: 4,
                    end: 7,
                    kind: NavKind::Call,
                    target: NavTarget::Method(MethodId(2)),
                },
            ],
        };
        nav.normalize();
        assert_eq!(nav.len(), 3);
        assert_eq!(nav.spans[0].start, 4);
        assert_eq!(nav.spans[1].kind, NavKind::Cast);
        assert_eq!(nav.spans[2].kind, NavKind::Type);
        assert_eq!(nav.at(5).count(), 1);
        assert_eq!(nav.at(7).count(), 0);
        let shifted = nav.shifted(100);
        assert_eq!(shifted.spans[0].start, 104);
        assert_eq!(shifted.spans[0].end, 107);
    }

    #[test]
    fn kotlin_import_ident_ranges_handle_packages_backticks_aliases_and_unicode() {
        let slice_utf16 = |s: &str, (a, b): (u32, u32)| -> String {
            let units: Vec<u16> = s.encode_utf16().collect();
            String::from_utf16(&units[a as usize..b as usize]).unwrap()
        };
        for (path, want) in [
            ("java.util.List", "List"),
            ("TopLevel", "TopLevel"),
            ("pkg.`when`", "`when`"),
            ("a.b.Foo as Bar", "Foo"),
            ("α.😀.Φ", "Φ"),
            ("pkg.`foo as bar`", "`foo as bar`"),
            ("pkg.`foo as bar` as Alias", "`foo as bar`"),
            ("pkg.`foo as bar` as `x as y`", "`foo as bar`"),
            ("a.`b as c`.Foo", "Foo"),
            ("a.`b as c`.Foo as Alias", "Foo"),
            ("pkg.Foo as `x as y`", "Foo"),
            ("a.`b.c`.Foo", "Foo"),
            ("`top as level`", "`top as level`"),
            ("`top as level` as Alias", "`top as level`"),
        ] {
            let range = kotlin_import_ident_range(path);
            assert_eq!(slice_utf16(path, range), want, "{path}");
        }
    }
}
