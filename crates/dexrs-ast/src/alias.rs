//! The alias table: the printed name of every class, field and method.
//!
//! The plan (`docs/DECOMPILE.md` §2, "Aliases") fills one table for the whole program and
//! the printers take every name from it. A class entry gives the class's printed package,
//! simple name and nesting (a member class prints as `Outer.Inner` from it, framework
//! types included); a field or method entry gives a new name and the original it replaces.
//! Ids without an entry print their own names: a class from its descriptor (package and
//! simple name split at the last `/`, as a top-level class), a member from the symbol
//! table.
//!
//! Fill contract, for the plan:
//!
//! - every class that is not top-level (member, local or anonymous), DEX-defined or
//!   framework, gets an entry with its `outer` class (from `InnerClass`/`EnclosingClass`
//!   or the class set's `InnerClasses`) and its simple name;
//! - every renamed class gets an entry (its package too: `defpackage` for the unnamed
//!   package), and every renamed field and method gets an entry under every id that
//!   refers to it, references included (the printer does not resolve references), with
//!   the original name for the `/* renamed from: .. */` comment.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use dexrs_model::{FieldId, MethodId, Symbols, TypeId};

/// The printed names of classes, fields and methods.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AliasTable {
    classes: BTreeMap<TypeId, ClassAlias>,
    fields: BTreeMap<FieldId, MemberAlias>,
    methods: BTreeMap<MethodId, MemberAlias>,
    user_fields: BTreeSet<FieldId>,
    user_methods: BTreeSet<MethodId>,
    /// How many marker parameters lead the constructor a class prints for a superclass
    /// constructor ([`ctor_markers`](Self::ctor_markers)); no entry for none.
    ctor_markers: BTreeMap<(TypeId, MethodId), u8>,
    external_classes: BTreeSet<TypeId>,
    external_fields: BTreeSet<FieldId>,
    external_methods: BTreeSet<MethodId>,
}

/// The printed identity of a class.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ClassAlias {
    /// The package, dotted (`java.util`), empty for the unnamed package.
    pub package: Box<str>,
    /// The simple name (`Entry` for `java.util.Map$Entry`).
    pub simple: Box<str>,
    /// The class a member class is declared in; for a local or anonymous class, the class
    /// whose method declares it.
    pub outer: Option<TypeId>,
    /// How the class is nested.
    pub nesting: ClassNesting,
    /// The original simple name, when the plan renamed the class.
    pub renamed_from: Option<Box<str>>,
}

impl ClassAlias {
    /// A top-level class in `package`.
    #[must_use]
    pub fn top_level(package: &str, simple: &str) -> Self {
        Self {
            package: package.into(),
            simple: simple.into(),
            outer: None,
            nesting: ClassNesting::TopLevel,
            renamed_from: None,
        }
    }

    /// A member class of `outer` in `package`.
    #[must_use]
    pub fn member(package: &str, outer: TypeId, simple: &str) -> Self {
        Self {
            package: package.into(),
            simple: simple.into(),
            outer: Some(outer),
            nesting: ClassNesting::Member,
            renamed_from: None,
        }
    }

    /// The same alias, recorded as a rename of `original`.
    #[must_use]
    pub fn renamed(mut self, original: &str) -> Self {
        self.renamed_from = Some(original.into());
        self
    }
}

/// How a class is nested.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClassNesting {
    /// A top-level class.
    TopLevel,
    /// A member class, named `Outer.Inner`.
    Member,
    /// A local class, named by its simple name inside its block.
    Local,
    /// An anonymous class; its simple name is used only if a reference to it by name
    /// survives (finish then places it as a local class).
    Anonymous,
}

/// The printed name of a field or method.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MemberAlias {
    /// The printed name.
    pub name: Box<str>,
    /// The original name, when renamed.
    pub renamed_from: Option<Box<str>>,
}

/// A class's printed identity resolved through the table and the symbols.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassName<'a> {
    /// The package, dotted, empty for the unnamed package.
    pub package: Cow<'a, str>,
    /// The simple name.
    pub simple: Cow<'a, str>,
    /// The enclosing class of a nested class.
    pub outer: Option<TypeId>,
    /// How the class is nested.
    pub nesting: ClassNesting,
}

impl AliasTable {
    /// An empty table.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            classes: BTreeMap::new(),
            fields: BTreeMap::new(),
            methods: BTreeMap::new(),
            user_fields: BTreeSet::new(),
            user_methods: BTreeSet::new(),
            ctor_markers: BTreeMap::new(),
            external_classes: BTreeSet::new(),
            external_fields: BTreeSet::new(),
            external_methods: BTreeSet::new(),
        }
    }

    /// The marker parameters of the constructor class `class` prints for the superclass
    /// constructor `ctor` the program runs on it directly (`docs/DECOMPILE.md` §9): that
    /// many leading parameters of type `java.lang.Void`, which tell it from another
    /// constructor of the class with the same parameters. `new class(..)` and `super(..)`
    /// calls of it lead with as many `(java.lang.Void) null`. Zero for every other pair.
    #[must_use]
    pub fn ctor_markers(&self, class: TypeId, ctor: MethodId) -> u8 {
        self.ctor_markers.get(&(class, ctor)).copied().unwrap_or(0)
    }

    /// Sets how many marker parameters ([`ctor_markers`](Self::ctor_markers)) the
    /// constructor class `class` prints for `ctor` leads with.
    pub fn set_ctor_markers(&mut self, class: TypeId, ctor: MethodId, n: u8) {
        if n == 0 {
            self.ctor_markers.remove(&(class, ctor));
        } else {
            self.ctor_markers.insert((class, ctor), n);
        }
    }

    /// Marks class `ty`, which the program does not define, as renamed: no declaration
    /// prints its original name, so its uses do.
    pub fn mark_external_class(&mut self, ty: TypeId) {
        self.external_classes.insert(ty);
    }

    /// [`mark_external_class`](Self::mark_external_class) for field `id`.
    pub fn mark_external_field(&mut self, id: FieldId) {
        self.external_fields.insert(id);
    }

    /// [`mark_external_class`](Self::mark_external_class) for method `id`.
    pub fn mark_external_method(&mut self, id: MethodId) {
        self.external_methods.insert(id);
    }

    /// The original binary name, dotted, of class `ty` when it is renamed and the program
    /// does not define it.
    #[must_use]
    pub fn external_class(&self, ty: TypeId) -> Option<&str> {
        self.external_classes
            .contains(&ty)
            .then(|| self.class_rename(ty).map(|(_, original)| original))?
    }

    /// The original name of field `id` when it is renamed and the program does not define it.
    #[must_use]
    pub fn external_field(&self, id: FieldId) -> Option<&str> {
        self.external_fields
            .contains(&id)
            .then(|| self.field_rename(id).map(|(_, original)| original))?
    }

    /// The original name of method `id` when it is renamed and the program does not define it.
    #[must_use]
    pub fn external_method(&self, id: MethodId) -> Option<&str> {
        self.external_methods
            .contains(&id)
            .then(|| self.method_rename(id).map(|(_, original)| original))?
    }

    /// Sets the printed identity of class `ty`.
    pub fn set_class(&mut self, ty: TypeId, alias: ClassAlias) {
        self.classes.insert(ty, alias);
    }

    /// Renames field `id` to `name`, recording the original.
    pub fn rename_field(&mut self, id: FieldId, name: &str, original: &str) {
        self.fields.insert(
            id,
            MemberAlias {
                name: name.into(),
                renamed_from: Some(original.into()),
            },
        );
    }

    /// Removes any alias for field `id` (restoring its original name without `renamed_from`).
    pub fn clear_field(&mut self, id: FieldId) {
        self.fields.remove(&id);
        self.user_fields.remove(&id);
    }

    /// Marks field `id` as renamed by an analyst `UserRenames` override.
    pub fn mark_user_field(&mut self, id: FieldId) {
        self.user_fields.insert(id);
    }

    /// Whether field `id` was renamed by an analyst `UserRenames` override.
    #[must_use]
    pub fn is_user_renamed_field(&self, id: FieldId) -> bool {
        self.user_fields.contains(&id)
    }

    /// Renames method `id` to `name`, recording the original.
    pub fn rename_method(&mut self, id: MethodId, name: &str, original: &str) {
        self.methods.insert(
            id,
            MemberAlias {
                name: name.into(),
                renamed_from: Some(original.into()),
            },
        );
    }

    /// Removes any alias for method `id` (restoring its original name without `renamed_from`).
    pub fn clear_method(&mut self, id: MethodId) {
        self.methods.remove(&id);
        self.user_methods.remove(&id);
    }

    /// Marks method `id` as renamed (directly or via override-group closure) by an analyst
    /// `UserRenames` override.
    pub fn mark_user_method(&mut self, id: MethodId) {
        self.user_methods.insert(id);
    }

    /// Whether method `id` was renamed (directly or via override-group closure) by an analyst
    /// `UserRenames` override.
    #[must_use]
    pub fn is_user_renamed_method(&self, id: MethodId) -> bool {
        self.user_methods.contains(&id)
    }

    /// The entry of class `ty`.
    #[must_use]
    pub fn class(&self, ty: TypeId) -> Option<&ClassAlias> {
        self.classes.get(&ty)
    }

    /// The entry of field `id`.
    #[must_use]
    pub fn field(&self, id: FieldId) -> Option<&MemberAlias> {
        self.fields.get(&id)
    }

    /// The entry of method `id`.
    #[must_use]
    pub fn method(&self, id: MethodId) -> Option<&MemberAlias> {
        self.methods.get(&id)
    }

    /// Every class entry, by type id.
    pub fn classes(&self) -> impl Iterator<Item = (TypeId, &ClassAlias)> {
        self.classes.iter().map(|(k, v)| (*k, v))
    }

    /// Every field entry, by field id.
    pub fn fields(&self) -> impl Iterator<Item = (FieldId, &MemberAlias)> {
        self.fields.iter().map(|(k, v)| (*k, v))
    }

    /// Every method entry, by method id.
    pub fn methods(&self) -> impl Iterator<Item = (MethodId, &MemberAlias)> {
        self.methods.iter().map(|(k, v)| (*k, v))
    }

    /// Returns `Some((printed_simple, original))` when class `ty` was renamed
    /// (`renamed_from: Some(..)`).
    #[must_use]
    pub fn class_rename(&self, ty: TypeId) -> Option<(&str, &str)> {
        let a = self.classes.get(&ty)?;
        Some((&a.simple, a.renamed_from.as_deref()?))
    }

    /// Returns `Some((printed_name, original))` when field `id` was renamed
    /// (`renamed_from: Some(..)`).
    #[must_use]
    pub fn field_rename(&self, id: FieldId) -> Option<(&str, &str)> {
        let a = self.fields.get(&id)?;
        Some((&a.name, a.renamed_from.as_deref()?))
    }

    /// Returns `Some((printed_name, original))` when method `id` was renamed
    /// (`renamed_from: Some(..)`).
    #[must_use]
    pub fn method_rename(&self, id: MethodId) -> Option<(&str, &str)> {
        let a = self.methods.get(&id)?;
        Some((&a.name, a.renamed_from.as_deref()?))
    }

    /// Whether the table holds no class, field, or method entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.classes.is_empty() && self.fields.is_empty() && self.methods.is_empty()
    }

    /// The printed identity of class `ty`: its entry, or else its descriptor split into a
    /// package and a top-level simple name. A descriptor that is not a class descriptor
    /// (or an id foreign to `symbols`) gives its whole text as the simple name.
    #[must_use]
    pub fn class_name<'a>(&'a self, symbols: &'a Symbols, ty: TypeId) -> ClassName<'a> {
        if let Some(a) = self.classes.get(&ty) {
            return ClassName {
                package: Cow::Borrowed(&a.package),
                simple: Cow::Borrowed(&a.simple),
                outer: a.outer,
                nesting: a.nesting,
            };
        }
        let desc = symbols
            .get_type_string(ty)
            .and_then(|s| symbols.get_string(s));
        let (package, simple) = desc.map_or_else(
            || (Cow::Borrowed(""), Cow::Owned(format!("Type{}", ty.0))),
            split_descriptor,
        );
        ClassName {
            package,
            simple,
            outer: None,
            nesting: ClassNesting::TopLevel,
        }
    }

    /// The printed name of field `id`: its alias, else its name in `symbols`.
    #[must_use]
    pub fn field_name<'a>(&'a self, symbols: &'a Symbols, id: FieldId) -> &'a str {
        if let Some(a) = self.fields.get(&id) {
            return &a.name;
        }
        symbols
            .get_field(id)
            .and_then(|f| symbols.get_string(f.name))
            .unwrap_or("field$unknown")
    }

    /// The printed name of method `id`: its alias, else its name in `symbols`.
    #[must_use]
    pub fn method_name<'a>(&'a self, symbols: &'a Symbols, id: MethodId) -> &'a str {
        if let Some(a) = self.methods.get(&id) {
            return &a.name;
        }
        symbols
            .get_method(id)
            .and_then(|m| symbols.get_string(m.name))
            .unwrap_or("method$unknown")
    }
}

/// Splits `Lcom/x/Y$Z;` into `("com.x", "Y$Z")`. Anything that is not a class descriptor
/// becomes its whole text in the unnamed package.
fn split_descriptor(desc: &str) -> (Cow<'_, str>, Cow<'_, str>) {
    let Some(inner) = desc.strip_prefix('L').and_then(|d| d.strip_suffix(';')) else {
        return (Cow::Borrowed(""), Cow::Borrowed(desc));
    };
    match inner.rfind('/') {
        Some(i) => {
            let (pkg, rest) = inner.split_at(i);
            let simple = rest.get(1..).unwrap_or("");
            (Cow::Owned(pkg.replace('/', ".")), Cow::Borrowed(simple))
        }
        None => (Cow::Borrowed(""), Cow::Borrowed(inner)),
    }
}

/// The words that can never be identifiers in Java 17 source: the keywords, the literals
/// `true`, `false` and `null`, and `_`.
pub const RESERVED_WORDS: [&str; 54] = [
    "_",
    "abstract",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "false",
    "final",
    "finally",
    "float",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "native",
    "new",
    "null",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "true",
    "try",
    "void",
    "volatile",
    "while",
];

/// The restricted identifiers of Java 17 (`var`, `yield`, `record`, `sealed`, `permits`),
/// legal as some names but not others; the printer never chooses them for a local.
pub const RESTRICTED_IDENTIFIERS: [&str; 5] = ["var", "yield", "record", "sealed", "permits"];

/// Whether `s` is a keyword, a literal or `_`.
#[must_use]
pub fn is_reserved_word(s: &str) -> bool {
    RESERVED_WORDS.contains(&s)
}

/// Whether `s` is a Java identifier that is not a reserved word.
///
/// Character classes approximate `Character.isJavaIdentifierStart` and `..Part`: a start
/// is `$`, `_` or an alphabetic character (the Unicode `Alphabetic` property), a part also
/// an ASCII digit. The circled and squared Latin letters (`Ⓐ`, `🄰`), alphabetic but symbols
/// (category `So`) that Java rejects anywhere in an identifier, are excluded. Some names
/// Java accepts (currency symbols, non-ASCII digits) are rejected, and the plan renames
/// them, which is safe. One admitted gap remains: the combining marks that are alphabetic
/// (categories `Mn` and `Mc`, such as U+0345 or the Indic vowel signs) are accepted as
/// the first character, which Java rejects; telling them apart needs Unicode category
/// tables the standard library does not have.
#[must_use]
pub fn is_java_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let start = |c: char| c == '$' || c == '_' || (c.is_alphabetic() && !is_letter_symbol(c));
    start(first) && chars.all(|c| start(c) || c.is_ascii_digit()) && !is_reserved_word(s)
}

/// The alphabetic characters of category `So`: the circled and squared Latin letters.
/// These are all the code points that are `Alphabetic` but not Java identifier parts
/// (checked against `Character.isJavaIdentifierPart` of Java 25, Unicode 16).
const fn is_letter_symbol(c: char) -> bool {
    matches!(
        c,
        '\u{24B6}'..='\u{24E9}'
            | '\u{1F130}'..='\u{1F149}'
            | '\u{1F150}'..='\u{1F169}'
            | '\u{1F170}'..='\u{1F189}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers() {
        assert!(is_java_identifier("foo"));
        assert!(is_java_identifier("$x1"));
        assert!(is_java_identifier("élan"));
        assert!(!is_java_identifier("1x"));
        assert!(!is_java_identifier("a-b"));
        assert!(!is_java_identifier(""));
        assert!(!is_java_identifier("class"));
        assert!(!is_java_identifier("_"));
        assert!(!is_java_identifier("null"));
        assert!(is_java_identifier("__"));
        // Circled and squared letters are alphabetic symbols javac rejects.
        for c in [
            '\u{24B6}',
            '\u{24D0}',
            '\u{24E9}',
            '\u{1F130}',
            '\u{1F150}',
            '\u{1F170}',
            '\u{1F189}',
        ] {
            assert!(c.is_alphabetic());
            assert!(!is_java_identifier(&format!("a{c}")), "{c:?}");
            assert!(!is_java_identifier(&c.to_string()), "{c:?}");
        }
        assert!(is_java_identifier("日本語"));
    }

    #[test]
    fn descriptors_split_into_package_and_simple_name() {
        assert_eq!(
            split_descriptor("Lcom/x/Y$Z;"),
            (Cow::Borrowed("com.x"), Cow::Borrowed("Y$Z"))
        );
        assert_eq!(
            split_descriptor("LTop;"),
            (Cow::Borrowed(""), Cow::Borrowed("Top"))
        );
        assert_eq!(
            split_descriptor("[I"),
            (Cow::Borrowed(""), Cow::Borrowed("[I"))
        );
    }

    #[test]
    fn names_come_from_the_table_then_the_symbols() {
        let mut sym = Symbols::new();
        let ty = sym.intern_type("Ljava/util/Map$Entry;").unwrap();
        let map = sym.intern_type("Ljava/util/Map;").unwrap();
        let int = sym.intern_type("I").unwrap();
        let name = sym.intern_string("size").unwrap();
        let f = sym.intern_field(map, name, int).unwrap();
        let mut t = AliasTable::new();
        let n = t.class_name(&sym, ty);
        assert_eq!(
            (n.package.as_ref(), n.simple.as_ref()),
            ("java.util", "Map$Entry")
        );
        t.set_class(ty, ClassAlias::member("java.util", map, "Entry"));
        let n = t.class_name(&sym, ty);
        assert_eq!(n.simple, "Entry");
        assert_eq!(n.outer, Some(map));
        assert_eq!(t.field_name(&sym, f), "size");
        t.rename_field(f, "f1", "size");
        assert_eq!(t.field_name(&sym, f), "f1");
        assert_eq!(
            t.field(f).and_then(|a| a.renamed_from.as_deref()),
            Some("size")
        );
    }
}
