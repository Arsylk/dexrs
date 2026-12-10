//! RFC 8089 `file://` URI conversion and cross-platform relative path sanitization
//! (`docs/DAEMON.md` §3.4, §4.1).

use std::collections::HashSet;
use std::fmt::{self, Write as _};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// Maximum UTF-8 byte length of a single sanitized path component.
pub const MAX_COMPONENT_BYTES: usize = 180;

/// Maximum UTF-8 byte length of a sanitized relative path.
pub const MAX_REL_PATH_BYTES: usize = 200;

/// Errors produced when parsing a `file://` URI into a local filesystem path.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum UriError {
    /// The URI does not use the `file:` scheme.
    UnsupportedScheme(String),
    /// The URI specifies a non-local host authority.
    NonLocalAuthority(String),
    /// A `%XX` percent-escape is truncated or contains non-hexadecimal digits.
    InvalidPercentEncoding,
    /// The decoded path contains an embedded NUL byte (`\0`).
    NullByte,
    /// The percent-decoded bytes are not valid UTF-8.
    InvalidUtf8,
    /// The path contains a `..` traversal segment.
    Traversal,
    /// The URI path is empty or malformed.
    InvalidPath(String),
}

impl fmt::Display for UriError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedScheme(scheme) => {
                write!(f, "unsupported URI scheme `{scheme}` (expected `file`)")
            }
            Self::NonLocalAuthority(host) => {
                write!(f, "non-local file URI authority `{host}` is not allowed")
            }
            Self::InvalidPercentEncoding => f.write_str("invalid percent-encoding in URI"),
            Self::NullByte => f.write_str("URI path contains a NUL byte"),
            Self::InvalidUtf8 => f.write_str("percent-decoded URI path is not valid UTF-8"),
            Self::Traversal => f.write_str("URI path contains a `..` traversal segment"),
            Self::InvalidPath(msg) => write!(f, "invalid file URI path: {msg}"),
        }
    }
}

impl std::error::Error for UriError {}

/// Converts an RFC 8089 `file://` URI into a local [`PathBuf`].
///
/// Handles percent-encoding (`%24`, `%20`, UTF-8 bytes), normalizes Windows drive paths
/// (`file:///c%3A/foo` -> `C:\foo`), rejects non-`file` schemes, non-local host authorities,
/// embedded NUL bytes, and `..` path traversal segments.
pub fn uri_to_path(uri: &str) -> Result<PathBuf, UriError> {
    let Some((scheme, rest)) = uri.split_once(':') else {
        return Err(UriError::UnsupportedScheme(uri.to_owned()));
    };
    if !scheme.eq_ignore_ascii_case("file") {
        return Err(UriError::UnsupportedScheme(scheme.to_owned()));
    }
    let Some(after_slashes) = rest.strip_prefix("//") else {
        return Err(UriError::InvalidPath(
            "expected `file://` authority prefix".to_owned(),
        ));
    };
    // Strip optional query / fragment if present unencoded.
    let no_qf = after_slashes
        .split(['?', '#'])
        .next()
        .unwrap_or(after_slashes);

    let Some(slash_pos) = no_qf.find('/') else {
        return Err(UriError::InvalidPath("missing path component".to_owned()));
    };
    let authority = no_qf.get(..slash_pos).unwrap_or("");
    let raw_path = no_qf.get(slash_pos..).unwrap_or("");

    if !authority.is_empty() && !authority.eq_ignore_ascii_case("localhost") {
        return Err(UriError::NonLocalAuthority(authority.to_owned()));
    }

    let decoded_bytes = percent_decode(raw_path)?;
    if decoded_bytes.contains(&0) {
        return Err(UriError::NullByte);
    }
    let decoded = String::from_utf8(decoded_bytes).map_err(|_| UriError::InvalidUtf8)?;

    // Reject Windows device-namespace paths (`//?/`, `//./`, `\\?\`, `\\.\`, `/\?\`, etc.)
    // and UNC / non-local network share paths (`//`, `\\`, `/\`, `\/`).
    if decoded.starts_with("//?/")
        || decoded.starts_with("//./")
        || decoded.starts_with(r"\\?\")
        || decoded.starts_with(r"\\.\")
        || decoded.starts_with(r"/\?\")
        || decoded.starts_with(r"/\.\")
        || decoded.starts_with(r"/\?/")
        || decoded.starts_with(r"/\./")
    {
        return Err(UriError::InvalidPath(
            "Windows device namespace paths are not allowed".to_owned(),
        ));
    }
    if decoded.starts_with("//")
        || decoded.starts_with(r"\\")
        || decoded.starts_with(r"/\")
        || decoded.starts_with(r"\/")
    {
        return Err(UriError::NonLocalAuthority(decoded));
    }

    if has_traversal_segment(&decoded) {
        return Err(UriError::Traversal);
    }

    // Detect Windows drive letter form: `/c:/...`, `/C:/...`, or `/c:`
    if let Some((drive, tail)) = parse_uri_windows_drive(&decoded) {
        let mut out = String::with_capacity(decoded.len() + 2);
        out.push(drive.to_ascii_uppercase());
        out.push(':');
        if tail.is_empty() {
            out.push('\\');
        } else {
            for ch in tail.chars() {
                out.push(if ch == '/' { '\\' } else { ch });
            }
        }
        return Ok(PathBuf::from(out));
    }

    Ok(PathBuf::from(decoded))
}

/// Converts a local filesystem [`Path`] into an RFC 8089 `file://` URI.
///
/// Normalizes Windows drive paths (`c:\foo` -> `file:///C:/foo`) and percent-encodes bytes
/// outside RFC 3986 unreserved characters (`A-Za-z0-9-._~`) and path separators (`/`).
#[must_use]
pub fn path_to_uri(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut out = String::with_capacity(raw.len() + 16);
    out.push_str("file://");

    if let Some((drive, tail)) = parse_os_windows_drive(&raw) {
        out.push('/');
        out.push(drive.to_ascii_uppercase());
        out.push(':');
        let normalized = tail.replace('\\', "/");
        if normalized.is_empty() {
            out.push('/');
        } else {
            if !normalized.starts_with('/') {
                out.push('/');
            }
            percent_encode_path(&normalized, &mut out);
        }
        return out;
    }

    if !raw.starts_with('/') {
        out.push('/');
    }
    percent_encode_path(&raw, &mut out);
    out
}

/// Parses `/c:/...` or `/c:` from a decoded URI path.
fn parse_uri_windows_drive(decoded: &str) -> Option<(char, &str)> {
    let bytes = decoded.as_bytes();
    if bytes.first() != Some(&b'/') {
        return None;
    }
    let drive = *bytes.get(1)?;
    if !drive.is_ascii_alphabetic() {
        return None;
    }
    if bytes.get(2) != Some(&b':') {
        return None;
    }
    match bytes.get(3) {
        None => Some((char::from(drive), "")),
        Some(&b'/' | &b'\\') => Some((char::from(drive), decoded.get(3..).unwrap_or(""))),
        Some(_) => None,
    }
}

/// Parses `c:\...`, `C:/...`, or `c:` from an OS path string.
fn parse_os_windows_drive(raw: &str) -> Option<(char, &str)> {
    let bytes = raw.as_bytes();
    let drive = *bytes.first()?;
    if !drive.is_ascii_alphabetic() {
        return None;
    }
    if bytes.get(1) != Some(&b':') {
        return None;
    }
    match bytes.get(2) {
        None => Some((char::from(drive), "")),
        Some(&b'\\' | &b'/') => Some((char::from(drive), raw.get(2..).unwrap_or(""))),
        Some(_) => None,
    }
}

/// Checks whether any `/` or `\` separated segment is `..`.
fn has_traversal_segment(path: &str) -> bool {
    path.split(['/', '\\']).any(|seg| seg == "..")
}

/// Percent-decodes an ASCII string into raw bytes.
fn percent_decode(input: &str) -> Result<Vec<u8>, UriError> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let Some(&b) = bytes.get(i) else {
            break;
        };
        if b == b'%' {
            let (Some(&h1), Some(&h2)) = (bytes.get(i + 1), bytes.get(i + 2)) else {
                return Err(UriError::InvalidPercentEncoding);
            };
            let (Some(v1), Some(v2)) = (hex_val(h1), hex_val(h2)) else {
                return Err(UriError::InvalidPercentEncoding);
            };
            out.push((v1 << 4) | v2);
            i += 3;
        } else {
            out.push(b);
            i += 1;
        }
    }
    Ok(out)
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent-encodes path bytes, preserving `/` and RFC 3986 unreserved characters.
fn percent_encode_path(path: &str, out: &mut String) {
    for &b in path.as_bytes() {
        if is_unreserved(b) || b == b'/' {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
}

const fn is_unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~')
}

/// Sanitizes a relative file path for safe, deterministic materialization across Linux, macOS,
/// and Windows NTFS filesystems (`docs/DAEMON.md` §3.4).
///
/// - Normalizes `\` separators to `/` and strips leading/empty/`.`/`..` segments.
/// - Replaces NTFS-unsafe characters (`< > : * ? " |`) and control characters with `_`.
/// - Strips trailing dots and spaces from every component.
/// - Prefixes Windows-reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`)
///   with `_`, including when followed by an extension (`CON.java` -> `_CON.java`).
/// - Hash-truncates any component exceeding [`MAX_COMPONENT_BYTES`] (180 B) and any full
///   relative path exceeding [`MAX_REL_PATH_BYTES`] (200 B).
#[must_use]
pub fn sanitize_rel_path(rel: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for raw_seg in rel.split(['/', '\\']) {
        if raw_seg.is_empty() {
            continue;
        }
        let cleaned = sanitize_component(raw_seg);
        parts.push(cleaned);
    }
    if parts.is_empty() {
        return "_".to_owned();
    }
    let joined = parts.join("/");
    if joined.len() <= MAX_REL_PATH_BYTES {
        return joined;
    }
    truncate_rel_path(&joined, rel)
}

/// Sanitizes one path component.
fn sanitize_component(raw: &str) -> String {
    if raw == "." || raw == ".." {
        return "_".to_owned();
    }
    let mut s = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if matches!(ch, '<' | '>' | ':' | '*' | '?' | '"' | '|' | '\\' | '/')
            || ch.is_control()
            || ch == '\0'
        {
            s.push('_');
        } else {
            s.push(ch);
        }
    }
    while s.ends_with('.') || s.ends_with(' ') {
        s.pop();
    }
    if s.is_empty() || s == "." || s == ".." {
        return "_".to_owned();
    }
    if is_windows_reserved(&s) {
        s.insert(0, '_');
    }
    if s.len() > MAX_COMPONENT_BYTES {
        return truncate_component(&s, raw, MAX_COMPONENT_BYTES);
    }
    s
}

/// Whether `component`'s stem before the first `.` is a Windows-reserved device name.
#[must_use]
pub fn is_windows_reserved(component: &str) -> bool {
    let stem = component
        .split('.')
        .next()
        .unwrap_or(component)
        .trim_end_matches(' ');
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Splits `name` into `(stem, ext)` where `ext` includes the leading `.` (e.g. `.java`) if a
/// short extension (`<= 16` bytes) is present and `stem` is non-empty.
fn split_short_ext(name: &str) -> (&str, &str) {
    if let Some(dot) = name.rfind('.') {
        let stem = name.get(..dot).unwrap_or("");
        let ext = name.get(dot..).unwrap_or("");
        if !stem.is_empty() && ext.len() <= 16 {
            return (stem, ext);
        }
    }
    (name, "")
}

/// Returns the first `n` lowercase hex characters of `SHA-256(seed)`.
fn short_hash(seed: &str, hex_chars: usize) -> String {
    let digest = Sha256::digest(seed.as_bytes());
    let mut out = String::with_capacity(hex_chars);
    for b in digest {
        if out.len() >= hex_chars {
            break;
        }
        let _ = write!(out, "{b:02x}");
    }
    out.truncate(hex_chars);
    out
}

/// Truncates `s` to at most `max_bytes` on a UTF-8 char boundary.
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

/// Hash-truncates a single component to at most `max_bytes`, preserving any short extension.
fn truncate_component(sanitized: &str, hash_seed: &str, max_bytes: usize) -> String {
    let (stem, ext) = split_short_ext(sanitized);
    let hash = short_hash(hash_seed, 8);
    let suffix_len = 1 + hash.len() + ext.len(); // `_` + 8hex + ext
    let budget = max_bytes.saturating_sub(suffix_len);
    let mut prefix = truncate_utf8(stem, budget).to_owned();
    while prefix.ends_with('.') || prefix.ends_with(' ') {
        prefix.pop();
    }
    let mut out = format!("{prefix}_{hash}{ext}");
    if is_windows_reserved(&out) {
        out.insert(0, '_');
        if out.len() > max_bytes {
            return truncate_component(&out, hash_seed, max_bytes);
        }
    }
    out
}

/// Hash-truncates a full relative path exceeding [`MAX_REL_PATH_BYTES`] to a deterministic path
/// within the limit, preserving the file name's short extension and keeping every component valid.
fn truncate_rel_path(sanitized_joined: &str, original_rel: &str) -> String {
    let hash = short_hash(original_rel, 12);
    let (dir_part, file_part) = match sanitized_joined.rfind('/') {
        Some(idx) => (
            sanitized_joined.get(..idx).unwrap_or(""),
            sanitized_joined.get(idx + 1..).unwrap_or("_"),
        ),
        None => ("", sanitized_joined),
    };
    let (file_stem, file_ext) = split_short_ext(file_part);

    // Keep as many leading directory segments as fit alongside `_` + hash + short stem + ext.
    let min_file = format!("_{hash}{file_ext}");
    let mut kept_dirs = String::new();
    let reserve_for_file = (min_file.len() + 24).min(MAX_COMPONENT_BYTES);
    let dir_budget = MAX_REL_PATH_BYTES.saturating_sub(reserve_for_file + 1);
    for seg in dir_part.split('/').filter(|s| !s.is_empty()) {
        let added = if kept_dirs.is_empty() {
            seg.len()
        } else {
            1 + seg.len()
        };
        if kept_dirs.len() + added > dir_budget {
            break;
        }
        if !kept_dirs.is_empty() {
            kept_dirs.push('/');
        }
        kept_dirs.push_str(seg);
    }

    let prefix_len = if kept_dirs.is_empty() {
        0
    } else {
        kept_dirs.len() + 1
    };
    let file_budget = MAX_REL_PATH_BYTES
        .saturating_sub(prefix_len)
        .min(MAX_COMPONENT_BYTES);
    let stem_budget = file_budget.saturating_sub(1 + hash.len() + file_ext.len());
    let mut stem_prefix = truncate_utf8(file_stem, stem_budget).to_owned();
    while stem_prefix.ends_with('.') || stem_prefix.ends_with(' ') {
        stem_prefix.pop();
    }
    let mut file_name = format!("{stem_prefix}_{hash}{file_ext}");
    if is_windows_reserved(&file_name) {
        let adjusted_budget = stem_budget.saturating_sub(1);
        let mut adjusted_stem = truncate_utf8(file_stem, adjusted_budget).to_owned();
        while adjusted_stem.ends_with('.') || adjusted_stem.ends_with(' ') {
            adjusted_stem.pop();
        }
        file_name = format!("_{adjusted_stem}_{hash}{file_ext}");
    }

    if kept_dirs.is_empty() {
        file_name
    } else {
        format!("{kept_dirs}/{file_name}")
    }
}

/// Inserts a deterministic disambiguation suffix before the file extension of
/// `sanitized_rel_path`, staying within [`MAX_COMPONENT_BYTES`] and [`MAX_REL_PATH_BYTES`].
///
/// Uses a 4-hex suffix for the first 16 attempts, widens to 8-hex for attempts 16..32, and
/// includes a monotonic hex attempt tag beyond that so disambiguation is guaranteed to
/// terminate even under extreme collision counts.
#[must_use]
pub fn disambiguate_rel_path(sanitized_rel_path: &str, seed: &str, attempt: u32) -> String {
    let hash_input = if attempt == 0 {
        seed.to_owned()
    } else {
        format!("{seed}#{attempt}")
    };
    let tag = if attempt < 16 {
        short_hash(&hash_input, 4)
    } else if attempt < 32 {
        short_hash(&hash_input, 8)
    } else {
        format!("{}_{attempt:x}", short_hash(&hash_input, 6))
    };
    let (dir, file) = match sanitized_rel_path.rfind('/') {
        Some(idx) => (
            sanitized_rel_path.get(..idx).unwrap_or(""),
            sanitized_rel_path.get(idx + 1..).unwrap_or("_"),
        ),
        None => ("", sanitized_rel_path),
    };
    let (stem, ext) = split_short_ext(file);
    let prefix_len = if dir.is_empty() { 0 } else { dir.len() + 1 };
    let max_file = MAX_REL_PATH_BYTES
        .saturating_sub(prefix_len)
        .min(MAX_COMPONENT_BYTES);
    let suffix_len = 1 + tag.len() + ext.len();

    let build_file_name = |budget: usize, prepend_underscore: bool| -> String {
        let eff_budget = if prepend_underscore {
            budget.saturating_sub(1)
        } else {
            budget
        };
        let mut trimmed = truncate_utf8(stem, eff_budget).to_owned();
        while trimmed.ends_with('.') || trimmed.ends_with(' ') {
            trimmed.pop();
        }
        if prepend_underscore {
            format!("_{trimmed}_{tag}{ext}")
        } else {
            format!("{trimmed}_{tag}{ext}")
        }
    };

    let stem_budget = max_file.saturating_sub(suffix_len);
    let mut file_name = build_file_name(stem_budget, false);
    if is_windows_reserved(&file_name) {
        file_name = build_file_name(stem_budget, true);
    }

    let full = if dir.is_empty() {
        file_name
    } else {
        format!("{dir}/{file_name}")
    };
    if full.len() > MAX_REL_PATH_BYTES || full.split('/').any(|seg| seg.len() > MAX_COMPONENT_BYTES)
    {
        return truncate_rel_path(&full, &hash_input);
    }
    full
}

/// Deterministic case-insensitive collision disambiguator for sanitized relative file paths.
///
/// Tracks previously assigned paths in lowercase and appends `_<4hex>` before the file
/// extension whenever a new path collides case-insensitively with an existing one (such as
/// `com/a/Foo.java` and `com/a/foo.java` on macOS/Windows).
#[derive(Clone, Debug, Default)]
pub struct PathDisambiguator {
    used_lower: HashSet<String>,
}

impl PathDisambiguator {
    /// Creates an empty disambiguator.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sanitizes `raw_rel_path` and disambiguates it against all previously registered paths
    /// (case-insensitively), returning the assigned relative path.
    pub fn register(&mut self, raw_rel_path: &str) -> String {
        let base = sanitize_rel_path(raw_rel_path);
        let base_lower = base.to_lowercase();
        if self.used_lower.insert(base_lower) {
            return base;
        }
        for attempt in 0..=u32::MAX {
            let candidate = disambiguate_rel_path(&base, raw_rel_path, attempt);
            let cand_lower = candidate.to_lowercase();
            if self.used_lower.insert(cand_lower) {
                return candidate;
            }
        }
        base
    }

    /// Returns the number of registered paths.
    #[must_use]
    pub fn len(&self) -> usize {
        self.used_lower.len()
    }

    /// Returns whether no paths have been registered yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.used_lower.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posix_uri_round_trip_with_dollar_spaces_and_utf8() {
        let path = Path::new("/tmp/my app/com/example/Outer$Inner é😀.java");
        let uri = path_to_uri(path);
        assert!(uri.starts_with("file:///tmp/my%20app/"), "{uri}");
        assert!(uri.contains("%24"), "{uri}");
        let parsed = uri_to_path(&uri).unwrap();
        assert_eq!(parsed, path);

        // Literal `$` in incoming client URI is also decoded cleanly.
        let literal = "file:///tmp/Outer$Inner.java";
        assert_eq!(
            uri_to_path(literal).unwrap(),
            PathBuf::from("/tmp/Outer$Inner.java")
        );
    }

    #[test]
    fn windows_uri_normalizes_drive_letter_uppercase() {
        let parsed = uri_to_path("file:///c%3A/Users/dev/Outer%241.java").unwrap();
        assert_eq!(parsed, PathBuf::from(r"C:\Users\dev\Outer$1.java"));

        let parsed2 = uri_to_path("file:///d:/work/Foo.kt").unwrap();
        assert_eq!(parsed2, PathBuf::from(r"D:\work\Foo.kt"));

        let parsed3 = uri_to_path("file:///c%3a/").unwrap();
        assert_eq!(parsed3, PathBuf::from(r"C:\"));

        let uri = path_to_uri(Path::new(r"c:\Users\dev\My File$1.java"));
        assert_eq!(uri, "file:///C:/Users/dev/My%20File%241.java");
        assert_eq!(
            uri_to_path(&uri).unwrap(),
            PathBuf::from(r"C:\Users\dev\My File$1.java")
        );
    }

    #[test]
    fn uri_rejects_bad_schemes_nulls_traversal_and_remote_hosts() {
        assert!(matches!(
            uri_to_path("http://example.com/a.java"),
            Err(UriError::UnsupportedScheme(_))
        ));
        assert!(matches!(
            uri_to_path("untitled:Untitled-1"),
            Err(UriError::UnsupportedScheme(_))
        ));
        assert!(matches!(
            uri_to_path("file://evil.example/etc/passwd"),
            Err(UriError::NonLocalAuthority(_))
        ));
        assert!(matches!(
            uri_to_path("file:///tmp/foo%00bar.java"),
            Err(UriError::NullByte)
        ));
        assert!(matches!(
            uri_to_path("file:///tmp/a/../b.java"),
            Err(UriError::Traversal)
        ));
        assert!(matches!(
            uri_to_path("file:///c%3A/foo/../bar.java"),
            Err(UriError::Traversal)
        ));
        assert!(matches!(
            uri_to_path("file:///tmp/bad%2"),
            Err(UriError::InvalidPercentEncoding)
        ));
        assert!(matches!(
            uri_to_path("file:///tmp/bad%ZZ.java"),
            Err(UriError::InvalidPercentEncoding)
        ));
        assert!(matches!(
            uri_to_path("file:///tmp/%FF%FE.java"),
            Err(UriError::InvalidUtf8)
        ));
        // `localhost` authority is permitted by RFC 8089.
        assert_eq!(
            uri_to_path("file://localhost/tmp/Foo.java").unwrap(),
            PathBuf::from("/tmp/Foo.java")
        );
        // Filenames with `..` inside are NOT traversal segments.
        assert_eq!(
            uri_to_path("file:///tmp/Foo..Bar.java").unwrap(),
            PathBuf::from("/tmp/Foo..Bar.java")
        );
    }

    #[test]
    fn sanitize_rel_path_handles_windows_reserved_ntfs_chars_and_trailing_dots() {
        assert_eq!(sanitize_rel_path("com/a/CON.java"), "com/a/_CON.java");
        assert_eq!(sanitize_rel_path("com/a/nul.kt"), "com/a/_nul.kt");
        assert_eq!(sanitize_rel_path("com/a/lpt9"), "com/a/_lpt9");
        assert_eq!(sanitize_rel_path("com/a/com1.java"), "com/a/_com1.java");
        assert_eq!(sanitize_rel_path("com/a/aux.java"), "com/a/_aux.java");
        assert_eq!(sanitize_rel_path("com/a/prn.java"), "com/a/_prn.java");
        assert_eq!(
            sanitize_rel_path(r#"com/a/<bad>:name*?"|.java"#),
            "com/a/_bad__name____.java"
        );
        assert_eq!(sanitize_rel_path("com/a/trailing...   "), "com/a/trailing");
        assert_eq!(sanitize_rel_path("../a/./b.java"), "_/a/_/b.java");
        assert_eq!(sanitize_rel_path(""), "_");
    }

    #[test]
    fn sanitize_rel_path_enforces_component_and_total_length_limits() {
        let long_name = format!("com/pkg/{}.java", "A".repeat(220));
        let sanitized = sanitize_rel_path(&long_name);
        for seg in sanitized.split('/') {
            assert!(
                seg.len() <= MAX_COMPONENT_BYTES,
                "segment len {}: {seg}",
                seg.len()
            );
        }
        assert!(sanitized.len() <= MAX_REL_PATH_BYTES, "{sanitized}");
        assert!(
            Path::new(&sanitized)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("java")),
            "{sanitized}"
        );

        let deep_path = format!("{}/Leaf.java", vec!["pkgsegment"; 30].join("/"));
        let sanitized_deep = sanitize_rel_path(&deep_path);
        assert!(
            sanitized_deep.len() <= MAX_REL_PATH_BYTES,
            "len={}: {sanitized_deep}",
            sanitized_deep.len()
        );
        assert!(
            Path::new(&sanitized_deep)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("java")),
            "{sanitized_deep}"
        );
        // Deterministic across calls.
        assert_eq!(sanitized_deep, sanitize_rel_path(&deep_path));
    }

    #[test]
    fn path_disambiguator_resolves_case_insensitive_collisions_deterministically() {
        let mut d1 = PathDisambiguator::new();
        let a1 = d1.register("com/example/Foo.java");
        let b1 = d1.register("com/example/foo.java");
        let c1 = d1.register("com/example/FOO.java");

        assert_eq!(a1, "com/example/Foo.java");
        assert_ne!(a1.to_lowercase(), b1.to_lowercase());
        assert_ne!(b1.to_lowercase(), c1.to_lowercase());
        assert_ne!(a1.to_lowercase(), c1.to_lowercase());
        assert!(
            Path::new(&b1)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("java")),
            "{b1}"
        );
        assert!(
            Path::new(&c1)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("java")),
            "{c1}"
        );

        // Second instance produces identical results.
        let mut d2 = PathDisambiguator::new();
        assert_eq!(d2.register("com/example/Foo.java"), a1);
        assert_eq!(d2.register("com/example/foo.java"), b1);
        assert_eq!(d2.register("com/example/FOO.java"), c1);
    }

    #[test]
    fn uri_rejects_unc_and_windows_device_namespace_paths() {
        for unc in [
            "file:////server/share/a.apk",
            "file:///%2Fserver/share/a.apk",
            "file:///%5Cserver/share/a.apk",
            "file:///%5C%5Cserver%5Cshare",
        ] {
            assert!(
                matches!(
                    uri_to_path(unc),
                    Err(UriError::NonLocalAuthority(_) | UriError::InvalidPath(_))
                ),
                "expected UNC rejection for {unc}, got {:?}",
                uri_to_path(unc)
            );
        }
        for dev in [
            "file:////%3F/C:/Windows/win.ini",
            "file:////./PhysicalDrive0",
            "file:///%2F%3F/C:/secret",
            "file:///%5C%3F%5CC:/secret",
        ] {
            assert!(
                matches!(
                    uri_to_path(dev),
                    Err(UriError::InvalidPath(_) | UriError::NonLocalAuthority(_))
                ),
                "expected device-namespace rejection for {dev}, got {:?}",
                uri_to_path(dev)
            );
        }
    }

    #[test]
    fn windows_reserved_with_trailing_space_and_disambiguator_length_caps_and_widening() {
        assert!(is_windows_reserved("CON .java"));
        assert!(is_windows_reserved("NUL   .kt"));
        assert!(is_windows_reserved("com1 .txt"));
        assert!(!is_windows_reserved("CON1 .java"));
        assert_eq!(sanitize_rel_path("com/a/CON .java"), "com/a/_CON .java");

        // Long directory right at MAX_REL_PATH_BYTES boundary must stay <= MAX_REL_PATH_BYTES
        // even after disambiguation and widening to attempt >= 32.
        let long_dir = vec!["abcdefghij"; 17].join("/"); // 186 bytes
        let base = sanitize_rel_path(&format!("{long_dir}/CON.foo.java"));
        assert!(base.len() <= MAX_REL_PATH_BYTES);
        for attempt in [0u32, 15, 16, 31, 32, 100_000] {
            let dis = disambiguate_rel_path(&base, "seed", attempt);
            assert!(
                dis.len() <= MAX_REL_PATH_BYTES,
                "attempt {attempt}: len {} > {MAX_REL_PATH_BYTES}: {dis}",
                dis.len()
            );
            for seg in dis.split('/') {
                assert!(
                    seg.len() <= MAX_COMPONENT_BYTES,
                    "attempt {attempt}: seg len {} > {MAX_COMPONENT_BYTES}: {seg}",
                    seg.len()
                );
            }
        }

        // Attempts >= 32 produce distinct monotonic suffixes even for identical seed.
        let a32 = disambiguate_rel_path("com/a/Foo.java", "same", 32);
        let a33 = disambiguate_rel_path("com/a/Foo.java", "same", 33);
        assert_ne!(a32.to_lowercase(), a33.to_lowercase());
    }
}
