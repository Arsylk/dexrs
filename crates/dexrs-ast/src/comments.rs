//! Analyst-authored comments rendered as sanitized `// <line>` lines during printing.
//!
//! [`UserComments`] is passed via [`PrintOptions::user_comments`](crate::PrintOptions::user_comments)
//! rather than stored on [`UnitAst`](crate::UnitAst), so semantic verification (`dexrs-verify`)
//! never observes comments and printing with `None` (the default) allocates nothing.

use std::collections::BTreeMap;

use dexrs_model::{ClassId, CodeUnit, FieldId, MethodId};

/// Maximum UTF-8 byte length kept for a single user comment before sanitization (4 KiB).
pub const MAX_USER_COMMENT_BYTES: usize = 4096;

/// Analyst-authored comments keyed by program symbol or bytecode offset.
///
/// Both the Java and Kotlin printers emit sanitized `// <line>` lines above matching
/// declarations and statements. Any offset comment whose target expression was folded or
/// elided during decompilation is emitted at the top of its method body so analyst notes
/// never disappear.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserComments {
    /// Comments attached to class declarations.
    pub classes: BTreeMap<ClassId, Box<str>>,
    /// Comments attached to field declarations (and Kotlin properties backed by them).
    pub fields: BTreeMap<FieldId, Box<str>>,
    /// Comments attached to method declarations (and Kotlin properties using them as
    /// getter or setter).
    pub methods: BTreeMap<MethodId, Box<str>>,
    /// Comments attached to bytecode code-unit offsets within methods.
    pub offsets: BTreeMap<(MethodId, CodeUnit), Box<str>>,
}

impl UserComments {
    /// Creates an empty comment map.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            classes: BTreeMap::new(),
            fields: BTreeMap::new(),
            methods: BTreeMap::new(),
            offsets: BTreeMap::new(),
        }
    }

    /// Whether no comments are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.classes.is_empty()
            && self.fields.is_empty()
            && self.methods.is_empty()
            && self.offsets.is_empty()
    }

    /// Sets or removes (when `text` sanitizes to empty) the comment on `class`.
    pub fn set_class(&mut self, class: ClassId, text: &str) {
        let sanitized = sanitize_user_comment(text);
        if sanitized.is_empty() {
            self.classes.remove(&class);
        } else {
            self.classes.insert(class, sanitized.into_boxed_str());
        }
    }

    /// Sets or removes (when `text` sanitizes to empty) the comment on `field`.
    pub fn set_field(&mut self, field: FieldId, text: &str) {
        let sanitized = sanitize_user_comment(text);
        if sanitized.is_empty() {
            self.fields.remove(&field);
        } else {
            self.fields.insert(field, sanitized.into_boxed_str());
        }
    }

    /// Sets or removes (when `text` sanitizes to empty) the comment on `method`.
    pub fn set_method(&mut self, method: MethodId, text: &str) {
        let sanitized = sanitize_user_comment(text);
        if sanitized.is_empty() {
            self.methods.remove(&method);
        } else {
            self.methods.insert(method, sanitized.into_boxed_str());
        }
    }

    /// Sets or removes (when `text` sanitizes to empty) the comment on `(method, at)`.
    pub fn set_offset(&mut self, method: MethodId, at: CodeUnit, text: &str) {
        let sanitized = sanitize_user_comment(text);
        if sanitized.is_empty() {
            self.offsets.remove(&(method, at));
        } else {
            self.offsets
                .insert((method, at), sanitized.into_boxed_str());
        }
    }

    /// The comment attached to `class`, if any.
    #[must_use]
    pub fn class(&self, class: ClassId) -> Option<&str> {
        self.classes.get(&class).map(|s| &**s)
    }

    /// The comment attached to `field`, if any.
    #[must_use]
    pub fn field(&self, field: FieldId) -> Option<&str> {
        self.fields.get(&field).map(|s| &**s)
    }

    /// The comment attached to `method`, if any.
    #[must_use]
    pub fn method(&self, method: MethodId) -> Option<&str> {
        self.methods.get(&method).map(|s| &**s)
    }

    /// The comment attached to `(method, at)`, if any.
    #[must_use]
    pub fn offset(&self, method: MethodId, at: CodeUnit) -> Option<&str> {
        self.offsets.get(&(method, at)).map(|s| &**s)
    }

    /// Whether any offset comment is attached to `method`.
    #[must_use]
    pub fn has_method_offsets(&self, method: MethodId) -> bool {
        self.offsets_for_method(method).next().is_some()
    }

    /// Every `(CodeUnit, &str)` offset comment attached to `method`, in ascending offset order.
    pub fn offsets_for_method(&self, method: MethodId) -> impl Iterator<Item = (CodeUnit, &str)> {
        self.offsets
            .range((method, CodeUnit(0))..=(method, CodeUnit(u32::MAX)))
            .map(|(&(_, cu), text)| (cu, &**text))
    }
}

/// Whether `c` is a Unicode bidirectional control character or BOM that must be stripped
/// from analyst comments to prevent Trojan Source spoofing.
const fn is_bidi_or_format(c: char) -> bool {
    matches!(
        c as u32,
        0x061C | 0x200E | 0x200F | 0x202A..=0x202E | 0x2066..=0x2069 | 0xFEFF
    )
}

/// Truncates `s` to at most `max_bytes` bytes on a valid UTF-8 character boundary.
fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s.get(..end).unwrap_or("")
}

/// Neutralizes Java `\u` Unicode escape triggers (JLS §3.3) inside a single comment line:
/// whenever an odd run of backslashes is immediately followed by `u`, inserts one extra
/// backslash so `javac` cannot decode `\u000a` into a newline that breaks out of `//`.
fn neutralize_java_unicode_escapes(line: &str) -> String {
    if !line.contains("\\u") {
        return line.to_owned();
    }
    let mut out = String::with_capacity(line.len() + 4);
    let mut backslashes: usize = 0;
    for ch in line.chars() {
        if ch == '\\' {
            backslashes = backslashes.saturating_add(1);
            out.push('\\');
        } else {
            if ch == 'u' && backslashes % 2 == 1 {
                out.push('\\');
            }
            backslashes = 0;
            out.push(ch);
        }
    }
    out
}

/// Sanitizes `text` into safe single-line comment payloads (without the `// ` prefix).
///
/// Caps input at [`MAX_USER_COMMENT_BYTES`] (4 KiB) on a UTF-8 boundary, splits on all
/// Unicode line terminators (`\r\n`, `\n`, `\r`, `\u{2028}`, `\u{2029}`, `\u{0085}`),
/// replaces tabs with spaces, strips control and Unicode bidirectional characters, and
/// neutralizes Java `\u` escape sequences so comments can never inject code.
///
/// Returns an empty vector when `text` contains no visible characters.
#[must_use]
pub fn sanitize_user_comment_lines(text: &str) -> Vec<String> {
    let capped = truncate_utf8(text, MAX_USER_COMMENT_BYTES);
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut chars = capped.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                lines.push(neutralize_java_unicode_escapes(&cur));
                cur.clear();
            }
            '\n' | '\u{2028}' | '\u{2029}' | '\u{0085}' => {
                lines.push(neutralize_java_unicode_escapes(&cur));
                cur.clear();
            }
            '\t' => cur.push(' '),
            ch if ch.is_control() || is_bidi_or_format(ch) => {}
            ch => cur.push(ch),
        }
    }
    lines.push(neutralize_java_unicode_escapes(&cur));
    // Drop trailing empty lines if the whole comment is empty/control-only.
    if lines.iter().all(|l| l.trim().is_empty()) {
        return Vec::new();
    }
    lines
}

/// Sanitizes `text` into a single `\n`-separated comment string safe for storage and
/// `// `-prefixed emission. Returns an empty string when `text` has no non-whitespace
/// sanitized content.
#[must_use]
pub fn sanitize_user_comment(text: &str) -> String {
    sanitize_user_comment_lines(text).join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_splits_all_line_breaks_and_strips_controls_and_bidi() {
        let raw =
            "line1\r\nline2\nline3\rline4\u{2028}line5\u{2029}line6\u{0000}\u{202E}evil\u{2066}!";
        let lines = sanitize_user_comment_lines(raw);
        assert_eq!(
            lines,
            vec!["line1", "line2", "line3", "line4", "line5", "line6evil!"]
        );
    }

    #[test]
    fn sanitize_neutralizes_java_unicode_escapes() {
        let lines = sanitize_user_comment_lines(r"check \u000a System.exit(0); and \\u0041");
        assert_eq!(lines, vec![r"check \\u000a System.exit(0); and \\u0041"]);
        // Plain backslash not followed by `u` is preserved untouched.
        assert_eq!(
            sanitize_user_comment_lines(r"C:\tmp\foo"),
            vec![r"C:\tmp\foo"]
        );
    }

    #[test]
    fn sanitize_caps_at_4_kib_on_utf8_boundary() {
        // Multi-byte UTF-8 chars (3 bytes each) past 4 KiB.
        let big = "€".repeat(2000);
        let s = sanitize_user_comment(&big);
        assert!(s.len() <= MAX_USER_COMMENT_BYTES);
        assert_eq!(s.len(), (MAX_USER_COMMENT_BYTES / 3) * 3);
    }

    #[test]
    fn user_comments_set_and_remove_empty() {
        let mut uc = UserComments::new();
        assert!(uc.is_empty());
        uc.set_class(ClassId(1), "Auth client");
        uc.set_field(FieldId(2), "JWT token");
        uc.set_method(MethodId(3), "Checks HMAC");
        uc.set_offset(MethodId(3), CodeUnit(0x10), "Tag check");
        uc.set_offset(MethodId(3), CodeUnit(0x04), "IV setup");
        assert!(!uc.is_empty());
        assert_eq!(uc.class(ClassId(1)), Some("Auth client"));
        assert_eq!(uc.field(FieldId(2)), Some("JWT token"));
        assert_eq!(uc.method(MethodId(3)), Some("Checks HMAC"));
        let offs: Vec<(CodeUnit, &str)> = uc.offsets_for_method(MethodId(3)).collect();
        assert_eq!(
            offs,
            vec![(CodeUnit(0x04), "IV setup"), (CodeUnit(0x10), "Tag check")]
        );
        // Empty / control-only text removes entry.
        uc.set_class(ClassId(1), "\u{202E}\x00   ");
        assert_eq!(uc.class(ClassId(1)), None);
    }
}
