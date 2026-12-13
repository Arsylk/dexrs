//! Sanitized Android `R.*` resource annotations rendered as inline `/* ... */` comments
//! next to matching 32-bit integer literals during Java and Kotlin printing.
//!
//! [`ResourceAnnotations`] is passed via [`PrintOptions::resources`](crate::PrintOptions::resources)
//! rather than stored on [`UnitAst`](crate::UnitAst), so semantic verification (`dexrs-verify`)
//! never observes annotations and printing with `None` (the default) is byte-identical.

use std::borrow::Cow;

use crate::literal::escape_comment;

/// Minimum valid 32-bit Android resource identifier (`0x0100_0000`: framework package `0x01`).
///
/// Integers below this threshold belong to package `0x00` (ordinary small numbers, flags,
/// array lengths) and are never annotated.
pub const MIN_RESOURCE_ID: u32 = 0x0100_0000;

/// Maximum valid 32-bit Android resource identifier (`0x7FFF_FFFF`: package `0x7f`).
///
/// Standard Android resource packages lie in `0x01..=0x7f`; identifiers with bit 31 set
/// (`0x8000_0000..=0xFFFF_FFFF`) correspond to negative `i32` literals (such as `-1` or
/// sign-extended `byte`/`short` values) and are never annotated.
pub const MAX_RESOURCE_ID: u32 = 0x7FFF_FFFF;

/// Maximum cumulative byte length of all stored formatted annotation labels (32 MiB).
///
/// Bounds memory usage against hostile `resources.arsc` tables with millions of entries;
/// once exceeded, further insertions stop cleanly.
pub const MAX_ANNOTATION_BYTES: usize = 32 * 1024 * 1024;

/// Maximum number of Unicode scalar values kept in an `R.string.*` value preview before
/// appending `"..."`.
pub const MAX_PREVIEW_CHARS: usize = 48;

/// Maximum number of Unicode scalar values kept for a resource type or entry name.
const MAX_NAME_CHARS: usize = 128;

/// Upper bound on pre-allocated vector capacity in [`ResourceAnnotations::with_capacity`]
/// so untrusted entry counts cannot trigger large upfront allocations.
const MAX_INITIAL_CAPACITY: usize = 65_536;

/// Sanitized Android `R.<type>.<name>` (and optional `= "<preview>"` for strings) annotations
/// keyed by 32-bit Android resource ID in ascending sorted order.
#[derive(Clone, Debug, Default)]
pub struct ResourceAnnotations {
    entries: Vec<(u32, Box<str>)>,
    total_bytes: usize,
    capped: bool,
}

impl PartialEq for ResourceAnnotations {
    fn eq(&self, other: &Self) -> bool {
        self.entries == other.entries
    }
}

impl Eq for ResourceAnnotations {}

impl ResourceAnnotations {
    /// Creates an empty resource annotation table.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
            total_bytes: 0,
            capped: false,
        }
    }

    /// Creates an empty resource annotation table with bounded pre-allocated entry capacity.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            entries: Vec::with_capacity(capacity.min(MAX_INITIAL_CAPACITY)),
            total_bytes: 0,
            capped: false,
        }
    }

    /// Whether no resource annotations are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Number of stored resource annotations.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Cumulative UTF-8 byte length of all stored formatted annotation labels.
    #[must_use]
    pub const fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Whether insertion has stopped because [`MAX_ANNOTATION_BYTES`] was reached.
    #[must_use]
    pub const fn is_capped(&self) -> bool {
        self.capped
    }

    /// Releases excess capacity in the backing storage after construction finishes.
    pub fn shrink_to_fit(&mut self) {
        self.entries.shrink_to_fit();
    }

    /// Looks up the pre-sanitized inline comment label for Android resource `id`, if any.
    #[must_use]
    pub fn get(&self, id: u32) -> Option<&str> {
        if !(MIN_RESOURCE_ID..=MAX_RESOURCE_ID).contains(&id) {
            return None;
        }
        self.entries
            .binary_search_by_key(&id, |&(k, _)| k)
            .ok()
            .and_then(|idx| self.entries.get(idx))
            .map(|(_, s)| &**s)
    }

    /// Inserts a sanitized annotation for Android resource `id`.
    ///
    /// Ignores IDs outside [`MIN_RESOURCE_ID`]`..=`[`MAX_RESOURCE_ID`]
    /// (`0x0100_0000..=0x7FFF_FFFF`) and entries whose sanitized `type_name` or `entry_name`
    /// is empty. Once cumulative stored label bytes would exceed [`MAX_ANNOTATION_BYTES`],
    /// further insertions stop boundedly.
    ///
    /// Formats as `R.<type_name>.<entry_name>`, or when `type_name == "string"` and
    /// `value_preview` is `Some` non-empty text, `R.string.<entry_name> = "<truncated_preview>"`
    /// (truncated safely on UTF-8 character boundaries to at most [`MAX_PREVIEW_CHARS`] chars
    /// with `"..."` suffix if longer).
    ///
    /// Strips Unicode bidirectional / BOM Trojan Source controls, passes the formatted label
    /// through [`escape_comment`] (neutralizing `*/`, `\uXXXX`, newlines, and control
    /// characters), and neutralizes `/*` sequences so neither Java nor Kotlin (which supports
    /// nested block comments) can ever have comment syntax broken by hostile `resources.arsc`
    /// strings.
    pub fn insert(
        &mut self,
        id: u32,
        type_name: &str,
        entry_name: &str,
        value_preview: Option<&str>,
    ) {
        if self.capped || !(MIN_RESOURCE_ID..=MAX_RESOURCE_ID).contains(&id) {
            return;
        }
        let clean_type_bidi = strip_bidi_and_bom(type_name);
        let clean_type = truncate_chars(&clean_type_bidi, MAX_NAME_CHARS);
        let clean_entry_bidi = strip_bidi_and_bom(entry_name);
        let clean_entry = truncate_chars(&clean_entry_bidi, MAX_NAME_CHARS);
        if clean_type.is_empty() || clean_entry.is_empty() {
            return;
        }

        let is_append = self.entries.last().is_none_or(|&(last_id, _)| id > last_id);
        let preview_bidi = if clean_type == "string" {
            value_preview
                .map(strip_bidi_and_bom)
                .filter(|s| !s.is_empty())
        } else {
            None
        };
        let preview_truncated = preview_bidi
            .as_deref()
            .map(|p| truncate_chars(p, MAX_PREVIEW_CHARS));

        let raw_len = 2
            + clean_type.len()
            + 1
            + clean_entry.len()
            + preview_truncated.as_deref().map_or(0, |p| 4 + p.len() + 1);

        // Sanitization never shrinks a label, so an append exceeding MAX_ANNOTATION_BYTES
        // before allocation can stop immediately without allocating `raw`.
        if is_append && self.total_bytes.saturating_add(raw_len) > MAX_ANNOTATION_BYTES {
            self.capped = true;
            return;
        }

        let mut raw = String::with_capacity(raw_len);
        raw.push_str("R.");
        raw.push_str(&clean_type);
        raw.push('.');
        raw.push_str(&clean_entry);
        if let Some(p) = preview_truncated.as_deref() {
            raw.push_str(" = \"");
            raw.push_str(p);
            raw.push('"');
        }

        let safe = sanitize_block_comment_label(raw);
        if safe.is_empty() {
            return;
        }

        if is_append {
            if self.total_bytes.saturating_add(safe.len()) > MAX_ANNOTATION_BYTES {
                self.capped = true;
                return;
            }
            self.total_bytes += safe.len();
            self.entries.push((id, safe.into_boxed_str()));
            return;
        }

        match self.entries.binary_search_by_key(&id, |&(k, _)| k) {
            Ok(idx) => {
                if let Some(slot) = self.entries.get_mut(idx) {
                    let old_len = slot.1.len();
                    let next_total = self
                        .total_bytes
                        .saturating_sub(old_len)
                        .saturating_add(safe.len());
                    if next_total > MAX_ANNOTATION_BYTES {
                        self.capped = true;
                        return;
                    }
                    self.total_bytes = next_total;
                    slot.1 = safe.into_boxed_str();
                }
            }
            Err(idx) => {
                if self.total_bytes.saturating_add(safe.len()) > MAX_ANNOTATION_BYTES {
                    self.capped = true;
                    return;
                }
                self.total_bytes += safe.len();
                self.entries.insert(idx, (id, safe.into_boxed_str()));
            }
        }
    }
}

/// Whether `c` is a Unicode bidirectional control character or BOM that must be stripped
/// to prevent Trojan Source spoofing.
const fn is_bidi_or_format(c: char) -> bool {
    matches!(
        c as u32,
        0x061C | 0x200E | 0x200F | 0x202A..=0x202E | 0x2066..=0x2069 | 0xFEFF
    )
}

/// Strips Unicode bidirectional control characters and BOM from `s`, borrowing `s` without
/// allocation on the common clean ASCII/non-bidi fast path.
fn strip_bidi_and_bom(s: &str) -> Cow<'_, str> {
    if s.is_ascii() || !s.chars().any(is_bidi_or_format) {
        return Cow::Borrowed(s);
    }
    Cow::Owned(s.chars().filter(|&c| !is_bidi_or_format(c)).collect())
}

/// Truncates `s` to at most `max_chars` Unicode scalar values, appending `"..."` if truncated,
/// borrowing `s` without allocation when no truncation is needed.
fn truncate_chars(s: &str, max_chars: usize) -> Cow<'_, str> {
    if s.len() <= max_chars {
        return Cow::Borrowed(s);
    }
    match s.char_indices().nth(max_chars) {
        Some((cut, _)) => {
            let mut out = String::with_capacity(cut + 3);
            out.push_str(&s[..cut]);
            out.push_str("...");
            Cow::Owned(out)
        }
        None => Cow::Borrowed(s),
    }
}

/// Fast check for printable ASCII strings containing no `\`, `/*`, or `*/`, which need no
/// comment escaping and can pass through without allocating.
fn is_clean_ascii_comment(s: &str) -> bool {
    let mut prev = 0u8;
    for &b in s.as_bytes() {
        if !(0x20..=0x7E).contains(&b) || b == b'\\' {
            return false;
        }
        if (prev == b'*' && b == b'/') || (prev == b'/' && b == b'*') {
            return false;
        }
        prev = b;
    }
    true
}

/// Sanitizes `raw` for safe placement inside a single-line `/* ... */` comment in both Java
/// and Kotlin: doubles backslashes, escapes `*/` as `* /`, escapes non-printable/control/line
/// terminator characters as inert `\\uXXXX`, and breaks any `/*` into `/ *` so Kotlin's nested
/// block comments cannot be opened by hostile input.
fn sanitize_block_comment_label(raw: String) -> String {
    if is_clean_ascii_comment(&raw) {
        return raw;
    }
    let escaped = escape_comment(&raw);
    if !escaped.contains("/*") {
        return escaped;
    }
    let mut out = String::with_capacity(escaped.len() + 2);
    let mut prev_slash = false;
    for c in escaped.chars() {
        if c == '*' && prev_slash {
            out.push(' ');
        }
        out.push(c);
        prev_slash = c == '/';
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use dexrs_model::{AccessFlags, ClassId, Prim, Symbols};

    use super::*;
    use crate::{
        AliasTable, Case, CaseLabel, ClassAst, Expr, JParam, JType, Literal, LocalDecl, MemberAst,
        MethodAst, MethodKind, NameEnv, PrintContext, PrintOptions, Stmt, UnitAst, print_java,
        print_kotlin,
    };

    #[test]
    fn formats_id_and_string_with_utf8_safe_truncation() {
        let mut res = ResourceAnnotations::new();
        assert!(res.is_empty());
        assert_eq!(res.len(), 0);

        // Low package IDs (< 0x0100_0000) are rejected.
        res.insert(0x0000_0000, "id", "zero", None);
        res.insert(0x0000_0042, "id", "small", None);
        res.insert(0x00FF_FFFF, "id", "boundary", None);
        assert!(res.is_empty());
        assert_eq!(res.get(0x0000_0042), None);

        // Standard non-string resource ID ignores value_preview.
        res.insert(0x7f0b_0042, "id", "btn_login", Some("ignored"));
        assert_eq!(res.get(0x7f0b_0042), Some("R.id.btn_login"));

        // String resource with short preview.
        res.insert(0x7f12_0001, "string", "app_name", Some("MyApp"));
        assert_eq!(res.get(0x7f12_0001), Some("R.string.app_name = \"MyApp\""));

        // String resource with empty or None preview omits `= "..."`.
        res.insert(0x7f12_0002, "string", "empty_str", Some(""));
        assert_eq!(res.get(0x7f12_0002), Some("R.string.empty_str"));
        res.insert(0x7f12_0003, "string", "none_str", None);
        assert_eq!(res.get(0x7f12_0003), Some("R.string.none_str"));

        // Exact 48 multi-byte UTF-8 chars: no ellipsis.
        let exact48 = "€".repeat(48);
        res.insert(0x7f12_0004, "string", "exact48", Some(&exact48));
        assert_eq!(
            res.get(0x7f12_0004),
            Some(format!("R.string.exact48 = \"{exact48}\"").as_str())
        );

        // 49 multi-byte UTF-8 chars: truncated to 48 + "...".
        let over48 = format!("{}😀", "€".repeat(48));
        res.insert(0x7f12_0005, "string", "over48", Some(&over48));
        assert_eq!(
            res.get(0x7f12_0005),
            Some(format!("R.string.over48 = \"{exact48}...\"").as_str())
        );

        assert_eq!(res.len(), 6);
    }

    #[test]
    fn neutralizes_trojan_source_bidi_comment_closers_and_unicode_escapes() {
        let mut res = ResourceAnnotations::new();
        res.insert(
            0x7f12_0010,
            "string",
            "hostile",
            Some("a */ System.exit(0); /* b \\u000a\nc\r\n\u{202E}bidi\u{2066}\u{FEFF}"),
        );
        let label = res.get(0x7f12_0010).expect("inserted");
        assert!(!label.contains("*/"), "must not contain */: {label}");
        assert!(!label.contains("/*"), "must not contain /*: {label}");
        assert!(!label.contains('\n'), "must not contain newline: {label}");
        assert!(!label.contains('\r'), "must not contain CR: {label}");
        assert!(!label.contains('\u{202E}'), "must strip RLO: {label}");
        assert!(!label.contains('\u{2066}'), "must strip LRI: {label}");
        assert!(!label.contains('\u{FEFF}'), "must strip BOM: {label}");
        // Literal `\u000a` has its backslash doubled so javac cannot decode it (JLS §3.3).
        assert!(
            label.contains("\\\\u000a"),
            "expected neutralized unicode escape: {label}"
        );

        // Nested /*/ sequence cannot contain either /* or */.
        res.insert(0x7f12_0011, "string", "slash_star", Some("/*/**//*"));
        let nested = res.get(0x7f12_0011).expect("inserted");
        assert!(!nested.contains("*/"), "must not contain */: {nested}");
        assert!(!nested.contains("/*"), "must not contain /*: {nested}");

        // BiDi-only preview degrades cleanly to `R.string.<name>`.
        res.insert(
            0x7f12_0012,
            "string",
            "bidi_only",
            Some("\u{202E}\u{2066}\u{FEFF}"),
        );
        assert_eq!(res.get(0x7f12_0012), Some("R.string.bidi_only"));
    }

    fn build_single_int_unit(val: i32) -> (Symbols, UnitAst) {
        let mut sym = Symbols::new();
        let cls_ty = sym.intern_type("Lcom/example/ResDemo;").unwrap();
        let int_ty = sym.intern_type("I").unwrap();
        let proto = sym.intern_proto(int_ty, &[]).unwrap();
        let name = sym.intern_string("getRes").unwrap();
        let mid = sym.intern_method(cls_ty, name, proto).unwrap();

        let mut method = MethodAst::new(
            mid,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::INT,
        );
        method.body.stmts.push(Stmt::Return(Some(Expr::lit(
            Literal::Int(val),
            JType::Prim(Prim::Int),
        ))));

        let mut cls = ClassAst::new(ClassId(0), cls_ty, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(method));

        let unit = UnitAst::new(ClassId(0), vec![cls]);
        (sym, unit)
    }

    #[test]
    fn java_and_kotlin_printing_parity_and_none_invariance() {
        let mut res = ResourceAnnotations::new();
        res.insert(0x7f0b_0042, "id", "btn_login", None);
        res.insert(0x7f12_0001, "string", "app_name", Some("MyApp"));
        let res = Arc::new(res);

        // Java: with None vs Some(resources)
        let (sym, unit_id) = build_single_int_unit(0x7f0b_0042);
        let aliases = AliasTable::new();
        let env = NameEnv::new();

        let opts_none = PrintOptions::default();
        let ctx_none = PrintContext {
            symbols: &sym,
            aliases: &aliases,
            env: &env,
            options: &opts_none,
        };
        let java_none = print_java(&unit_id, &ctx_none).text;
        assert!(java_none.contains("return 2131427394;"), "{java_none}");
        assert!(!java_none.contains("R.id.btn_login"), "{java_none}");

        let opts_res = PrintOptions {
            resources: Some(Arc::clone(&res)),
            ..PrintOptions::default()
        };
        let ctx_res = PrintContext {
            symbols: &sym,
            aliases: &aliases,
            env: &env,
            options: &opts_res,
        };
        let java_res = print_java(&unit_id, &ctx_res).text;
        assert!(
            java_res.contains("return 0x7f0b0042 /* R.id.btn_login */;"),
            "{java_res}"
        );

        // Kotlin: same resource ID prints identically
        let (sym_kt, unit_kt) = build_single_int_unit(0x7f12_0001);
        let ctx_kt_none = PrintContext {
            symbols: &sym_kt,
            aliases: &aliases,
            env: &env,
            options: &opts_none,
        };
        let kt_none = print_kotlin(&unit_kt, &ctx_kt_none).file_text();
        assert!(kt_none.contains("return 2131886081"), "{kt_none}");
        assert!(!kt_none.contains("R.string.app_name"), "{kt_none}");

        let ctx_kt_res = PrintContext {
            symbols: &sym_kt,
            aliases: &aliases,
            env: &env,
            options: &opts_res,
        };
        let kt_res = print_kotlin(&unit_kt, &ctx_kt_res).file_text();
        assert!(
            kt_res.contains("return 0x7f120001 /* R.string.app_name = \"MyApp\" */"),
            "{kt_res}"
        );
    }

    #[test]
    fn none_invariance_for_unmatched_int_literals() {
        let mut res = ResourceAnnotations::new();
        res.insert(0x7f0b_0042, "id", "btn_login", None);
        let (sym, unit) = build_single_int_unit(42);
        let aliases = AliasTable::new();
        let env = NameEnv::new();

        let opts_none = PrintOptions::default();
        let opts_res = PrintOptions {
            resources: Some(Arc::new(res)),
            ..PrintOptions::default()
        };
        let out_none = print_java(
            &unit,
            &PrintContext {
                symbols: &sym,
                aliases: &aliases,
                env: &env,
                options: &opts_none,
            },
        )
        .text;
        let out_res = print_java(
            &unit,
            &PrintContext {
                symbols: &sym,
                aliases: &aliases,
                env: &env,
                options: &opts_res,
            },
        )
        .text;
        assert_eq!(out_none, out_res);
    }

    #[test]
    fn rejects_high_bit_resource_ids_and_accepts_max_resource_id() {
        let mut res = ResourceAnnotations::new();

        // High-bit IDs (> 0x7FFF_FFFF, including i32::MIN and -1) must be rejected.
        res.insert(0x8000_0000, "id", "min_i32", None);
        res.insert(0x8001_0001, "string", "high_pkg", Some("neg"));
        res.insert(0xFFFF_FFFF, "id", "minus_one", None);
        assert!(res.is_empty());
        assert_eq!(res.len(), 0);
        assert_eq!(res.total_bytes(), 0);
        assert_eq!(res.get(0x8000_0000), None);
        assert_eq!(res.get(0xFFFF_FFFF), None);

        // Boundary IDs MIN_RESOURCE_ID and MAX_RESOURCE_ID are accepted.
        res.insert(MAX_RESOURCE_ID, "id", "max_valid", None);
        res.insert(MIN_RESOURCE_ID, "id", "min_valid", None);
        // Out-of-order insert + overwrite keeps sorted order and exact total_bytes.
        res.insert(0x7f0b_0010, "id", "mid", None);
        res.insert(0x7f0b_0010, "id", "mid_updated", None);

        assert_eq!(res.len(), 3);
        assert_eq!(res.get(MIN_RESOURCE_ID), Some("R.id.min_valid"));
        assert_eq!(res.get(0x7f0b_0010), Some("R.id.mid_updated"));
        assert_eq!(res.get(MAX_RESOURCE_ID), Some("R.id.max_valid"));
        assert_eq!(
            res.total_bytes(),
            "R.id.min_valid".len() + "R.id.mid_updated".len() + "R.id.max_valid".len()
        );
    }

    #[test]
    fn max_annotation_bytes_cap_stops_growth_boundedly() {
        let mut res = ResourceAnnotations::with_capacity(2_000_000);
        let long_name = "a".repeat(MAX_NAME_CHARS);
        let long_preview = "b".repeat(MAX_PREVIEW_CHARS);

        // Each formatted entry is `R.string.<128> = "<48>"` = 190 bytes; ~176k entries hit 32 MiB.
        let mut id = MIN_RESOURCE_ID;
        for _ in 0..250_000 {
            res.insert(id, "string", &long_name, Some(&long_preview));
            id += 1;
            if res.is_capped() {
                break;
            }
        }

        assert!(
            res.is_capped(),
            "expected MAX_ANNOTATION_BYTES cap to engage"
        );
        assert!(res.total_bytes() <= MAX_ANNOTATION_BYTES);
        assert!(res.total_bytes() > MAX_ANNOTATION_BYTES - 256);

        let capped_len = res.len();
        let capped_bytes = res.total_bytes();
        // Subsequent inserts (even tiny ones) must not grow the table once capped.
        res.insert(id + 1, "id", "x", None);
        res.insert(id + 2, "id", "y", None);
        assert_eq!(res.len(), capped_len);
        assert_eq!(res.total_bytes(), capped_bytes);
        assert_eq!(res.get(id + 1), None);
    }

    #[test]
    fn kotlin_when_widened_narrow_labels_skip_resource_lookup() {
        let mut res = ResourceAnnotations::new();
        res.insert(0x7f0b_0042, "id", "btn_login", None);
        res.insert(0xFFFF_FFFF, "id", "impossible", None);

        let mut sym = Symbols::new();
        let cls_ty = sym.intern_type("Lcom/example/WhenDemo;").unwrap();
        let byte_ty = sym.intern_type("B").unwrap();
        let int_ty = sym.intern_type("I").unwrap();
        let proto = sym.intern_proto(int_ty, &[byte_ty]).unwrap();
        let name = sym.intern_string("pick").unwrap();
        let mid = sym.intern_method(cls_ty, name, proto).unwrap();

        let mut method = MethodAst::new(
            mid,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::INT,
        );
        let param = method
            .body
            .add_local(LocalDecl::param(JType::Prim(Prim::Byte)))
            .unwrap();
        method.params.push(JParam {
            local: param,
            annotations: Vec::new(),
        });
        method.body.stmts.push(Stmt::Switch {
            subject: Expr::local(param, JType::Prim(Prim::Byte)),
            cases: vec![
                Case {
                    labels: vec![
                        CaseLabel::Lit(Literal::Byte(-1)),
                        CaseLabel::Lit(Literal::Short(-2)),
                        CaseLabel::Lit(Literal::Char(65)),
                    ],
                    is_default: false,
                    body: vec![Stmt::Return(Some(Expr::lit(Literal::Int(1), JType::INT)))],
                },
                Case {
                    labels: vec![CaseLabel::Lit(Literal::Int(0x7f0b_0042))],
                    is_default: false,
                    body: vec![Stmt::Return(Some(Expr::lit(Literal::Int(2), JType::INT)))],
                },
                Case {
                    labels: vec![],
                    is_default: true,
                    body: vec![Stmt::Return(Some(Expr::lit(Literal::Int(0), JType::INT)))],
                },
            ],
        });

        let mut cls = ClassAst::new(ClassId(0), cls_ty, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(method));
        let unit = UnitAst::new(ClassId(0), vec![cls]);

        let aliases = AliasTable::new();
        let env = NameEnv::new();
        let opts = PrintOptions {
            resources: Some(Arc::new(res)),
            ..PrintOptions::default()
        };
        let kt = print_kotlin(
            &unit,
            &PrintContext {
                symbols: &sym,
                aliases: &aliases,
                env: &env,
                options: &opts,
            },
        )
        .file_text();

        assert!(kt.contains("-1, -2, 65 ->"), "{kt}");
        assert!(kt.contains("0x7f0b0042 /* R.id.btn_login */ ->"), "{kt}");
        assert!(!kt.contains("impossible"), "{kt}");
    }
}
