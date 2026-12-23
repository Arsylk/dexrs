//! Kotlin names, keywords and escaping (`docs/KOTLIN.md` §5.1), comment text (§5.4) and
//! the descriptor helpers the printer's tables key on.

use dexrs_model::{ProtoId, Symbols, TypeId};

use crate::nav::{NavKind, NavTarget};
use crate::print::Printer;
use crate::unit::MemberKey;

/// Kotlin's hard keywords (`docs/KOTLIN.md` §5.1): a name equal to one prints in backticks.
pub const KOTLIN_HARD_KEYWORDS: &[&str] = &[
    "as",
    "break",
    "class",
    "continue",
    "do",
    "else",
    "false",
    "for",
    "fun",
    "if",
    "in",
    "interface",
    "is",
    "null",
    "object",
    "package",
    "return",
    "super",
    "this",
    "throw",
    "true",
    "try",
    "typealias",
    "typeof",
    "val",
    "var",
    "when",
    "while",
];

/// Whether `s` is one of [`KOTLIN_HARD_KEYWORDS`].
#[must_use]
pub fn is_kotlin_hard_keyword(s: &str) -> bool {
    KOTLIN_HARD_KEYWORDS.contains(&s)
}

/// Whether `c` is a Kotlin letter safe to print bare (ASCII letters, `_`, or Unicode
/// `Lu`/`Ll` excluding combining marks and symbol ranges that carry `Lowercase`/`Uppercase`
/// properties; other Unicode letters print safely in backticks).
fn is_letter(c: char) -> bool {
    c == '_'
        || c.is_ascii_alphabetic()
        || ((c.is_lowercase() || c.is_uppercase())
            && !matches!(
                c,
                '\u{0345}'
                    | '\u{24B6}'..='\u{24E9}'
                    | '\u{1F130}'..='\u{1F149}'
                    | '\u{1F150}'..='\u{1F169}'
                    | '\u{1F170}'..='\u{1F189}'
            ))
}

/// Whether `c` may follow the first character of a bare Kotlin identifier (non-ASCII
/// digits and numeric symbols like `²` or `½` print safely in backticks).
fn is_part(c: char) -> bool {
    is_letter(c) || c.is_ascii_digit()
}

/// Whether `s` is a Kotlin identifier that prints bare: a letter or `_`, then letters,
/// digits or `_`, not made only of underscores (those are reserved), and not a hard
/// keyword (`docs/KOTLIN.md` §5.1). Soft and modifier keywords (`data`, `open`, `value`,
/// `field`, `it`) are identifiers.
#[must_use]
pub fn is_kotlin_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    is_letter(first)
        && chars.all(is_part)
        && !s.chars().all(|c| c == '_')
        && !is_kotlin_hard_keyword(s)
}

/// Whether `s` can be written at all, bare or in backticks: kotlinc rejects a JVM name
/// holding `.`, `;`, `[`, `]`, `/`, `<`, `>`, `:` or `\` even in backticks, and a name
/// holding a backtick, a line break or a character the printer never writes, or made only
/// of underscores, cannot be written (`docs/KOTLIN.md` §5.1).
fn is_writable(s: &str) -> bool {
    !s.is_empty()
        && !s.chars().all(|c| c == '_')
        && s.chars().all(|c| {
            !matches!(
                c,
                '.' | ';' | '[' | ']' | '/' | '<' | '>' | ':' | '\\' | '`' | '\r' | '\n'
            ) && crate::literal::is_printable(c)
        })
}

/// The printed form of name `s` (`docs/KOTLIN.md` §5.1): `s` itself when it is a Kotlin
/// identifier, `` `s` `` when it is not but can be written in backticks, `None` when it
/// cannot be written (the alias table renames such names under the Kotlin target).
#[must_use]
pub fn kotlin_name(s: &str) -> Option<String> {
    if is_kotlin_identifier(s) {
        Some(s.to_owned())
    } else if is_writable(s) {
        Some(format!("`{s}`"))
    } else {
        None
    }
}

/// A dotted path with every segment escaped as a name (an unwritable segment replaced by
/// a marker name kotlinc cannot resolve).
pub(crate) fn escape_path(path: &str) -> String {
    path.split('.')
        .map(|seg| kotlin_name(seg).unwrap_or_else(|| "`dexrs$unprintable`".to_owned()))
        .collect::<Vec<_>>()
        .join(".")
}

/// The name Kotlin gives the synthetic property of a Java getter `name` (`docs/KOTLIN.md`
/// §5.6): `getX..` gives the decapitalised rest (`getURL` gives `url`, `getURLString`
/// `urlString`), `isX..` (`boolean`, `is_boolean`) gives the name itself (`isActive`).
/// `None` when `name` is no getter name (the rest empty or starting with a lowercase
/// letter).
#[must_use]
pub fn java_property_name(name: &str, is_boolean: bool) -> Option<String> {
    if is_boolean {
        if let Some(rest) = name.strip_prefix("is") {
            if rest
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_uppercase() || c == '_')
            {
                return Some(name.to_owned());
            }
        }
    }
    let rest = name.strip_prefix("get")?;
    let first = rest.chars().next()?;
    if !(first.is_ascii_uppercase() || first == '_') {
        return None;
    }
    Some(decapitalize_smart(rest))
}

/// Kotlin's `decapitalizeSmart(asciiOnly = true)`: a leading run of uppercase ASCII letters
/// lowercased, except the last one of the run when a lowercase letter follows it.
fn decapitalize_smart(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let upper = |i: usize| chars.get(i).is_some_and(char::is_ascii_uppercase);
    if !upper(0) {
        return s.to_owned();
    }
    if !upper(1) {
        let mut out = String::with_capacity(s.len());
        out.extend(chars.first().map(char::to_ascii_lowercase));
        out.extend(chars.iter().skip(1));
        return out;
    }
    let Some(first_lower) = (0..chars.len()).find(|&i| !upper(i)) else {
        return s.to_ascii_lowercase();
    };
    let split = first_lower.saturating_sub(1);
    let mut out: String = chars
        .iter()
        .take(split)
        .map(char::to_ascii_lowercase)
        .collect();
    out.extend(chars.iter().skip(split));
    out
}

/// Comment text for Kotlin, whose block comments nest: every `*/` written `* /` and every
/// `/*` written `/ *`, a character that is not printable written as `\uXXXX`
/// (`docs/KOTLIN.md` §5.4). A backslash stays single, unlike in a Java comment: Kotlin
/// reads no Unicode escape outside a literal.
#[must_use]
pub(crate) fn escape_kotlin_comment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev = '\0';
    for c in text.chars() {
        if matches!((prev, c), ('*', '/') | ('/', '*')) {
            out.push(' ');
        }
        if crate::literal::is_printable(c) {
            out.push(c);
        } else {
            let mut buf = [0u16; 2];
            for u in c.encode_utf16(&mut buf) {
                use std::fmt::Write as _;
                // Writing to a String cannot fail.
                let _ = write!(out, "\\u{u:04x}");
            }
        }
        prev = c;
    }
    out
}

/// The descriptor of type `ty`.
pub(crate) fn type_descriptor(symbols: &Symbols, ty: TypeId) -> Option<&str> {
    symbols
        .get_type_string(ty)
        .and_then(|s| symbols.get_string(s))
}

/// Whether prototype `proto`'s method descriptor equals `expected` (`"(..)R"`), without
/// allocating.
pub(crate) fn proto_matches(symbols: &Symbols, proto: ProtoId, expected: &str) -> bool {
    let Some(p) = symbols.get_proto(proto) else {
        return false;
    };
    let Some(mut rest) = expected.strip_prefix('(') else {
        return false;
    };
    for &t in &p.params {
        let Some(d) = type_descriptor(symbols, t) else {
            return false;
        };
        let Some(after) = rest.strip_prefix(d) else {
            return false;
        };
        rest = after;
    }
    let Some(ret_expected) = rest.strip_prefix(')') else {
        return false;
    };
    type_descriptor(symbols, p.ret) == Some(ret_expected)
}

impl Printer<'_> {
    /// Writes name `name` as Kotlin prints it ([`kotlin_name`]); a name that cannot be
    /// written prints as a marker kotlinc rejects and records the innermost member as
    /// having no Kotlin form.
    pub(in crate::print) fn kt_ident(&mut self, name: &str) {
        if let Some(n) = kotlin_name(name) {
            self.out.w(&n);
        } else {
            self.kt_no_form(None, "unprintable name");
            self.out.w("`dexrs$unprintable`");
        }
    }

    /// Like [`kt_ident`](Self::kt_ident), recording a navigation span when `PrintOptions::nav`
    /// is enabled and the name is printable.
    pub(in crate::print) fn kt_ident_nav(&mut self, name: &str, kind: NavKind, target: NavTarget) {
        if self.out.nav_enabled() {
            if let Some(n) = kotlin_name(name) {
                let start = self.out.start();
                self.out.w(&n);
                self.out.nav_span(start, kind, target);
            } else {
                self.kt_no_form(None, "unprintable name");
                self.out.w("`dexrs$unprintable`");
            }
        } else {
            self.kt_ident(name);
        }
    }

    /// Records that the text of `key` (by default the innermost member) holds a
    /// "no Kotlin form" marker for `what`.
    pub(in crate::print) fn kt_no_form(&mut self, key: Option<MemberKey>, what: &str) {
        if !self.emit() {
            return;
        }
        if let Some(k) = key.or(self.member) {
            self.ktp
                .no_form
                .insert((k, format!("no Kotlin form: {what}").into()));
        }
    }

    /// Writes the marker of a construct with no Kotlin form (`what`): a comment and a name
    /// kotlinc cannot resolve, and records it for the innermost member.
    ///
    /// Use only in expression or statement position (where a call token is syntactically valid);
    /// in member-declaration or header position use [`Self::kt_decl_no_form`] so an invalid token
    /// does not break parsing of the rest of the file after Tier-4 demotion.
    pub(in crate::print) fn kt_marker(&mut self, what: &str) {
        self.kt_no_form(None, what);
        self.kt_comment_inline(&format!("no Kotlin form: {what}"));
        self.out.w("`dexrs$noKotlinForm`()");
    }

    /// Records a "no Kotlin form" marker in declaration/header position and writes an inline
    /// comment without an unparseable call token, so `finish` still demotes the member to Tier 4
    /// while keeping the surrounding file syntactically valid.
    pub(in crate::print) fn kt_decl_no_form(&mut self, what: &str) {
        self.kt_no_form(None, what);
        self.kt_comment_inline(&format!("no Kotlin form: {what}"));
    }

    /// Writes an inline comment `/* text */ ` with Kotlin's escaping.
    pub(in crate::print) fn kt_comment_inline(&mut self, text: &str) {
        self.out.w("/* ");
        self.out.w(&escape_kotlin_comment(&text.replace('\n', " ")));
        self.out.w(" */ ");
    }

    /// Writes a comment on its own line(s), one block comment, with Kotlin's escaping.
    pub(in crate::print) fn kt_comment_lines(&mut self, text: &str) {
        let lines: Vec<&str> = text.split('\n').collect();
        if lines.len() <= 1 {
            self.out.w("/* ");
            self.out.w(&escape_kotlin_comment(text));
            self.out.w(" */");
            self.out.nl();
            return;
        }
        self.out.w("/*");
        self.out.nl();
        for l in lines {
            let l = l.strip_suffix('\r').unwrap_or(l);
            self.out.w(" * ");
            self.out.w(&escape_kotlin_comment(l));
            self.out.nl();
        }
        self.out.w(" */");
        self.out.nl();
    }

    /// Writes a method's notes as [`Printer::notes`] does, with Kotlin's escaping.
    pub(in crate::print) fn kt_notes(&mut self, notes: &[Box<str>]) {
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
                self.out.w(&escape_kotlin_comment(part));
            }
            self.out.nl();
        }
        self.out.w(" */");
        self.out.nl();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_print_bare_backticked_or_not_at_all() {
        assert_eq!(kotlin_name("abc").as_deref(), Some("abc"));
        assert_eq!(kotlin_name("_x1").as_deref(), Some("_x1"));
        assert_eq!(kotlin_name("data").as_deref(), Some("data"));
        assert_eq!(kotlin_name("field").as_deref(), Some("field"));
        assert_eq!(kotlin_name("ñame").as_deref(), Some("ñame"));
        assert_eq!(kotlin_name("in").as_deref(), Some("`in`"));
        assert_eq!(kotlin_name("a-b").as_deref(), Some("`a-b`"));
        assert_eq!(kotlin_name("$x").as_deref(), Some("`$x`"));
        assert_eq!(kotlin_name("1abc").as_deref(), Some("`1abc`"));
        assert!(!is_kotlin_identifier("a²"));
        assert!(!is_kotlin_identifier("a½"));
        assert!(!is_kotlin_identifier("a①"));
        assert!(!is_kotlin_identifier("Ⓐ"));
        assert!(!is_kotlin_identifier("\u{0345}a"));
        assert_eq!(kotlin_name("a²").as_deref(), Some("`a²`"));
        for bad in [
            "a.b", "a;b", "a[b", "a]b", "a/b", "a<b", "a>b", "a:b", "a\\b", "a`b", "_", "__", "",
        ] {
            assert_eq!(kotlin_name(bad), None, "{bad}");
        }
        assert_eq!(escape_path("com.in.x"), "com.`in`.x");
    }

    #[test]
    fn java_property_names_follow_kotlin() {
        assert_eq!(java_property_name("getURL", false).as_deref(), Some("url"));
        assert_eq!(
            java_property_name("getURLString", false).as_deref(),
            Some("urlString")
        );
        assert_eq!(
            java_property_name("getName", false).as_deref(),
            Some("name")
        );
        assert_eq!(java_property_name("getX", false).as_deref(), Some("x"));
        assert_eq!(
            java_property_name("isActive", true).as_deref(),
            Some("isActive")
        );
        assert_eq!(java_property_name("isActive", false), None);
        assert_eq!(java_property_name("getter", false), None);
        assert_eq!(java_property_name("get", false), None);
        assert_eq!(java_property_name("get1", false), None);
        assert_eq!(java_property_name("is1", true), None);
        assert_eq!(
            java_property_name("get_foo", false).as_deref(),
            Some("_foo")
        );
        assert_eq!(java_property_name("is_ok", true).as_deref(), Some("is_ok"));
    }

    #[test]
    fn nested_comment_openers_are_broken() {
        assert_eq!(escape_kotlin_comment("a /* b */ c"), "a / * b * / c");
        assert_eq!(escape_kotlin_comment("//*"), "// *");
        assert_eq!(escape_kotlin_comment("/*/ \"\\n\""), "/ * / \"\\n\"");
    }
}
