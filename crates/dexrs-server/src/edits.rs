//! Persistent user edits (`.dexrs-project.json`) with MSRV-1.85-safe lockfile merging
//! and cross-process change detection (`docs/DAEMON.md` §3.6).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use dexrs_ast::{RESTRICTED_IDENTIFIERS, is_java_identifier, is_kotlin_hard_keyword};
use dexrs_json::JsonValue;

use crate::filter::FilterConfig;

/// Current `.dexrs-project.json` schema version.
pub const EDITS_SCHEMA_VERSION: u32 = 1;

/// Maximum permitted size of a `.dexrs-project.json` sidecar file (16 MiB).
pub const MAX_EDITS_FILE_BYTES: usize = 16 * 1024 * 1024;

/// Maximum permitted raw byte length of a single user comment (4 KiB).
pub const MAX_COMMENT_BYTES: usize = 4 * 1024;

/// Maximum permitted byte length of a renamed identifier.
pub const MAX_IDENTIFIER_BYTES: usize = 256;

/// Default maximum time to wait while acquiring a sidecar lockfile.
pub const DEFAULT_LOCK_TIMEOUT: Duration = Duration::from_secs(2);

/// Default age after which an abandoned `.lock` file is reclaimed as stale.
pub const DEFAULT_STALE_LOCK_AGE: Duration = Duration::from_secs(30);

/// Process-wide sequence counter for unique temporary file names.
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Errors returned while loading, validating, or persisting user edits.
#[derive(Debug)]
#[non_exhaustive]
pub enum EditsError {
    /// Filesystem I/O failure.
    Io {
        /// Path being accessed.
        path: PathBuf,
        /// Underlying OS error.
        source: io::Error,
    },
    /// The sidecar file exceeds [`MAX_EDITS_FILE_BYTES`].
    FileTooLarge {
        /// File size in bytes.
        len: u64,
        /// Maximum permitted bytes.
        max: usize,
    },
    /// Malformed JSON or invalid sidecar schema.
    InvalidJson(String),
    /// Unsupported `schema_version` field.
    UnsupportedSchemaVersion(u32),
    /// Rejected user identifier name.
    InvalidIdentifier {
        /// The rejected name.
        name: String,
        /// Why it was rejected.
        reason: &'static str,
    },
    /// Rejected user comment (for example, exceeding [`MAX_COMMENT_BYTES`]).
    InvalidComment(String),
    /// Invalid package filter configuration.
    InvalidFilter(String),
    /// Empty or invalid target key.
    InvalidTarget(String),
    /// Timed out waiting to acquire the sidecar lockfile.
    LockTimeout {
        /// Path of the contended lockfile.
        lock_path: PathBuf,
    },
}

impl fmt::Display for EditsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::FileTooLarge { len, max } => {
                write!(f, "edits file is {len} bytes (limit is {max} bytes)")
            }
            Self::InvalidJson(msg) => write!(f, "invalid edits JSON: {msg}"),
            Self::UnsupportedSchemaVersion(v) => {
                write!(f, "unsupported edits schema_version {v}")
            }
            Self::InvalidIdentifier { name, reason } => {
                write!(f, "invalid identifier `{name}`: {reason}")
            }
            Self::InvalidComment(msg) => write!(f, "invalid comment: {msg}"),
            Self::InvalidFilter(msg) => write!(f, "invalid filter: {msg}"),
            Self::InvalidTarget(msg) => write!(f, "invalid edit target: {msg}"),
            Self::LockTimeout { lock_path } => {
                write!(f, "timed out waiting for lockfile {}", lock_path.display())
            }
        }
    }
}

impl std::error::Error for EditsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Persistent user symbol renames grouped by kind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RenameEdits {
    /// Class renames keyed by DEX descriptor (`La/b;` -> `AuthClient`).
    pub classes: BTreeMap<String, String>,
    /// Field renames keyed by field descriptor (`La/b;->c:Ljava/lang/String;` -> `apiToken`).
    pub fields: BTreeMap<String, String>,
    /// Method renames keyed by method descriptor (`La/b;->d(I)Z` -> `verifyToken`).
    pub methods: BTreeMap<String, String>,
    /// Local/parameter renames keyed by `<method_desc>#param:<k>` or `<method_desc>#def:@0x<cu>`.
    pub locals: BTreeMap<String, String>,
}

impl RenameEdits {
    /// Whether no renames are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.classes.is_empty()
            && self.fields.is_empty()
            && self.methods.is_empty()
            && self.locals.is_empty()
    }
}

/// Persistent user comments grouped by kind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommentEdits {
    /// Class comments keyed by DEX descriptor (`La/b;`).
    pub classes: BTreeMap<String, String>,
    /// Field comments keyed by field descriptor (`La/b;->c:Ljava/lang/String;`).
    pub fields: BTreeMap<String, String>,
    /// Method comments keyed by method descriptor (`La/b;->d(I)Z`).
    pub methods: BTreeMap<String, String>,
    /// Instruction-offset comments keyed by `<method_desc>@0x<hex_cu>`.
    pub offsets: BTreeMap<String, String>,
}

impl CommentEdits {
    /// Whether no comments are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.classes.is_empty()
            && self.fields.is_empty()
            && self.methods.is_empty()
            && self.offsets.is_empty()
    }
}

/// Full `.dexrs-project.json` sidecar document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectEdits {
    /// Document format version (currently [`EDITS_SCHEMA_VERSION`]).
    pub schema_version: u32,
    /// Monotonically incremented revision counter bumped on every persisted mutation.
    pub revision: u64,
    /// Hex-encoded SHA-256 of the project's input artifact.
    pub input_sha256: String,
    /// User symbol renames.
    pub renames: RenameEdits,
    /// User comments.
    pub comments: CommentEdits,
    /// Persistent per-package filter configuration (presets, regex rules, MRU history).
    pub filters: FilterConfig,
}

impl Default for ProjectEdits {
    fn default() -> Self {
        Self::new("")
    }
}

impl ProjectEdits {
    /// Creates an empty [`ProjectEdits`] document for `input_sha256`.
    #[must_use]
    pub fn new(input_sha256: impl Into<String>) -> Self {
        Self {
            schema_version: EDITS_SCHEMA_VERSION,
            revision: 0,
            input_sha256: input_sha256.into(),
            renames: RenameEdits::default(),
            comments: CommentEdits::default(),
            filters: FilterConfig::default(),
        }
    }

    /// Serializes this document to a [`JsonValue`] in canonical field order.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let mut fields = vec![
            (
                "schema_version".to_owned(),
                JsonValue::int(i64::from(self.schema_version)),
            ),
            (
                "revision".to_owned(),
                JsonValue::Number(self.revision.to_string()),
            ),
            (
                "input_sha256".to_owned(),
                JsonValue::str(&self.input_sha256),
            ),
            (
                "renames".to_owned(),
                JsonValue::object([
                    ("classes", map_to_json(&self.renames.classes)),
                    ("fields", map_to_json(&self.renames.fields)),
                    ("methods", map_to_json(&self.renames.methods)),
                    ("locals", map_to_json(&self.renames.locals)),
                ]),
            ),
            (
                "comments".to_owned(),
                JsonValue::object([
                    ("classes", map_to_json(&self.comments.classes)),
                    ("fields", map_to_json(&self.comments.fields)),
                    ("methods", map_to_json(&self.comments.methods)),
                    ("offsets", map_to_json(&self.comments.offsets)),
                ]),
            ),
        ];
        if !self.filters.is_empty()
            || !self.filters.saved_presets.is_empty()
            || !self.filters.history.is_empty()
        {
            fields.push(("filters".to_owned(), self.filters.to_json()));
        }
        JsonValue::Object(fields)
    }

    /// Serializes this document as pretty-printed JSON with a trailing newline.
    #[must_use]
    pub fn to_pretty_json(&self) -> String {
        self.to_json().to_pretty()
    }

    /// Parses a [`ProjectEdits`] document from UTF-8 JSON bytes, enforcing [`MAX_EDITS_FILE_BYTES`].
    pub fn from_json_bytes(bytes: &[u8]) -> Result<Self, EditsError> {
        if bytes.len() > MAX_EDITS_FILE_BYTES {
            return Err(EditsError::FileTooLarge {
                len: bytes.len() as u64,
                max: MAX_EDITS_FILE_BYTES,
            });
        }
        let text = std::str::from_utf8(bytes)
            .map_err(|e| EditsError::InvalidJson(format!("invalid UTF-8: {e}")))?;
        let value = JsonValue::parse(text).map_err(|e| EditsError::InvalidJson(e.to_string()))?;
        Self::from_json(&value)
    }

    /// Decodes a [`ProjectEdits`] document from a parsed [`JsonValue`].
    pub fn from_json(value: &JsonValue) -> Result<Self, EditsError> {
        if !matches!(value, JsonValue::Object(_)) {
            return Err(EditsError::InvalidJson(
                "root value must be a JSON object".to_owned(),
            ));
        }
        let schema_u64 = value
            .get("schema_version")
            .and_then(JsonValue::as_u64)
            .ok_or_else(|| {
                EditsError::InvalidJson("missing or non-integer `schema_version`".to_owned())
            })?;
        let schema_version = u32::try_from(schema_u64)
            .map_err(|_| EditsError::InvalidJson("`schema_version` out of range".to_owned()))?;
        if schema_version != EDITS_SCHEMA_VERSION {
            return Err(EditsError::UnsupportedSchemaVersion(schema_version));
        }
        let revision = value
            .get("revision")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0);
        let input_sha256 = value
            .get("input_sha256")
            .and_then(JsonValue::as_string)
            .unwrap_or_default();

        let mut renames = RenameEdits::default();
        if let Some(ren_obj) = value.get("renames") {
            if !matches!(ren_obj, JsonValue::Object(_)) {
                return Err(EditsError::InvalidJson(
                    "`renames` must be a JSON object".to_owned(),
                ));
            }
            renames.classes = read_string_map(ren_obj, "classes")?;
            renames.fields = read_string_map(ren_obj, "fields")?;
            renames.methods = read_string_map(ren_obj, "methods")?;
            renames.locals = read_string_map(ren_obj, "locals")?;
        }

        let mut comments = CommentEdits::default();
        if let Some(com_obj) = value.get("comments") {
            if !matches!(com_obj, JsonValue::Object(_)) {
                return Err(EditsError::InvalidJson(
                    "`comments` must be a JSON object".to_owned(),
                ));
            }
            comments.classes = read_comment_map(com_obj, "classes")?;
            comments.fields = read_comment_map(com_obj, "fields")?;
            comments.methods = read_comment_map(com_obj, "methods")?;
            comments.offsets = read_comment_map(com_obj, "offsets")?;
        }

        let filters = match value.get("filters") {
            None | Some(JsonValue::Null) => FilterConfig::default(),
            Some(f_obj) => {
                let parsed = FilterConfig::from_json(f_obj)
                    .map_err(|e| EditsError::InvalidFilter(e.to_string()))?;
                parsed
                    .validate()
                    .map_err(|e| EditsError::InvalidFilter(e.to_string()))?;
                parsed
            }
        };

        Ok(Self {
            schema_version,
            revision,
            input_sha256,
            renames,
            comments,
            filters,
        })
    }

    /// Validates and applies a single [`EditDelta`] to this document in memory.
    ///
    /// Returns `Ok(true)` if the document actually changed, or `Ok(false)` if the edit was a
    /// no-op (for example, reverting a rename that was not present).
    pub fn apply_delta(&mut self, delta: &EditDelta) -> Result<bool, EditsError> {
        match delta {
            EditDelta::Rename {
                kind,
                target,
                new_name,
            } => {
                if target.is_empty() {
                    return Err(EditsError::InvalidTarget(
                        "rename target cannot be empty".to_owned(),
                    ));
                }
                let map = match kind {
                    RenameKind::Class => &mut self.renames.classes,
                    RenameKind::Field => &mut self.renames.fields,
                    RenameKind::Method => &mut self.renames.methods,
                    RenameKind::Local => &mut self.renames.locals,
                };
                if new_name.is_empty() {
                    Ok(map.remove(target).is_some())
                } else {
                    validate_identifier(new_name)?;
                    let changed = map.get(target).is_none_or(|prev| prev != new_name);
                    if changed {
                        map.insert(target.clone(), new_name.clone());
                    }
                    Ok(changed)
                }
            }
            EditDelta::SetComment { kind, target, text } => {
                if target.is_empty() {
                    return Err(EditsError::InvalidTarget(
                        "comment target cannot be empty".to_owned(),
                    ));
                }
                let map = match kind {
                    CommentKind::Class => &mut self.comments.classes,
                    CommentKind::Field => &mut self.comments.fields,
                    CommentKind::Method => &mut self.comments.methods,
                    CommentKind::Offset => &mut self.comments.offsets,
                };
                if text.is_empty() {
                    Ok(map.remove(target).is_some())
                } else {
                    let sanitized = sanitize_comment(text)?;
                    if sanitized.is_empty() {
                        Ok(map.remove(target).is_some())
                    } else {
                        let changed = map.get(target).is_none_or(|prev| prev != &sanitized);
                        if changed {
                            map.insert(target.clone(), sanitized);
                        }
                        Ok(changed)
                    }
                }
            }
            EditDelta::SetFilters(config) => {
                let mut next = config.clone();
                next.normalize();
                if next.history.is_empty() && !self.filters.history.is_empty() {
                    next.history.clone_from(&self.filters.history);
                }
                next.validate()
                    .map_err(|e| EditsError::InvalidFilter(e.to_string()))?;
                next.push_history();
                let changed = self.filters != next;
                if changed {
                    self.filters = next;
                }
                Ok(changed)
            }
            EditDelta::ToggleFilterPreset(preset_id) => {
                let mut next = self.filters.clone();
                next.normalize();
                let _ = next
                    .toggle_preset(preset_id)
                    .map_err(|e| EditsError::InvalidFilter(e.to_string()))?;
                next.validate()
                    .map_err(|e| EditsError::InvalidFilter(e.to_string()))?;
                next.push_history();
                let changed = self.filters != next;
                if changed {
                    self.filters = next;
                }
                Ok(changed)
            }
            EditDelta::AddExcludePackage {
                package,
                exact_only,
            } => {
                let mut next = self.filters.clone();
                next.normalize();
                next.add_exclude_package(package, *exact_only);
                next.validate()
                    .map_err(|e| EditsError::InvalidFilter(e.to_string()))?;
                next.push_history();
                let changed = self.filters != next;
                if changed {
                    self.filters = next;
                }
                Ok(changed)
            }
            EditDelta::ImportRenames {
                classes,
                fields,
                methods,
                overwrite,
            } => {
                let mut changed = false;
                for (k, v) in classes {
                    if k.is_empty() {
                        continue;
                    }
                    validate_identifier(v)?;
                    if (*overwrite || !self.renames.classes.contains_key(k))
                        && self.renames.classes.get(k) != Some(v)
                    {
                        self.renames.classes.insert(k.clone(), v.clone());
                        changed = true;
                    }
                }
                for (k, v) in fields {
                    if k.is_empty() {
                        continue;
                    }
                    validate_identifier(v)?;
                    if (*overwrite || !self.renames.fields.contains_key(k))
                        && self.renames.fields.get(k) != Some(v)
                    {
                        self.renames.fields.insert(k.clone(), v.clone());
                        changed = true;
                    }
                }
                for (k, v) in methods {
                    if k.is_empty() {
                        continue;
                    }
                    validate_identifier(v)?;
                    if (*overwrite || !self.renames.methods.contains_key(k))
                        && self.renames.methods.get(k) != Some(v)
                    {
                        self.renames.methods.insert(k.clone(), v.clone());
                        changed = true;
                    }
                }
                Ok(changed)
            }
        }
    }

    /// Computes the set of keys that differ between `self` (older) and `newer`.
    #[must_use]
    pub fn diff(&self, newer: &Self) -> EditsDiff {
        EditsDiff {
            old_revision: self.revision,
            new_revision: newer.revision,
            renamed_classes: map_diff_keys(&self.renames.classes, &newer.renames.classes),
            renamed_fields: map_diff_keys(&self.renames.fields, &newer.renames.fields),
            renamed_methods: map_diff_keys(&self.renames.methods, &newer.renames.methods),
            renamed_locals: map_diff_keys(&self.renames.locals, &newer.renames.locals),
            commented_classes: map_diff_keys(&self.comments.classes, &newer.comments.classes),
            commented_fields: map_diff_keys(&self.comments.fields, &newer.comments.fields),
            commented_methods: map_diff_keys(&self.comments.methods, &newer.comments.methods),
            commented_offsets: map_diff_keys(&self.comments.offsets, &newer.comments.offsets),
            filters_changed: self.filters != newer.filters,
        }
    }
}

/// Which symbol category a [`EditDelta::Rename`] targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RenameKind {
    /// A class (`La/b;`).
    Class,
    /// A field (`La/b;->c:Ljava/lang/String;`).
    Field,
    /// A method (`La/b;->d(I)Z`).
    Method,
    /// A parameter or local (`<method>#param:<k>` or `<method>#def:@0x<cu>`).
    Local,
}

/// Which symbol or offset category an [`EditDelta::SetComment`] targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommentKind {
    /// A class declaration (`La/b;`).
    Class,
    /// A field declaration (`La/b;->c:Ljava/lang/String;`).
    Field,
    /// A method declaration (`La/b;->d(I)Z`).
    Method,
    /// A bytecode instruction offset (`La/b;->d(I)Z@0x001a`).
    Offset,
}

/// A single incremental mutation applied under the sidecar lockfile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditDelta {
    /// Renames `target` to `new_name`, or reverts the rename when `new_name` is `""`.
    Rename {
        /// Symbol kind.
        kind: RenameKind,
        /// Descriptor or local key.
        target: String,
        /// Replacement identifier, or `""` to revert.
        new_name: String,
    },
    /// Sets a comment on `target`, or deletes it when `text` is `""`.
    SetComment {
        /// Comment anchor kind.
        kind: CommentKind,
        /// Descriptor or offset key.
        target: String,
        /// Raw comment text, or `""` to delete.
        text: String,
    },
    /// Replaces the persisted package filter configuration (merging existing MRU history when
    /// omitted).
    SetFilters(FilterConfig),
    /// Atomically toggles a built-in or saved package filter preset on the latest on-disk state.
    ToggleFilterPreset(String),
    /// Atomically adds a package exclusion pattern on the latest on-disk state.
    AddExcludePackage {
        /// Dotted package name to exclude.
        package: String,
        /// When `true`, matches only the exact package (`^pkg$`) rather than subpackages.
        exact_only: bool,
    },
    /// Bulk-merges symbol renames imported from a mapping file (`ProGuard`, Tiny v2, JOBF).
    ImportRenames {
        /// Class renames (`La/b;` -> simple name).
        classes: BTreeMap<String, String>,
        /// Field renames (`La/b;->f:I` -> simple name).
        fields: BTreeMap<String, String>,
        /// Method renames (`La/b;->m()V` -> simple name).
        methods: BTreeMap<String, String>,
        /// Whether imported renames overwrite existing user renames on conflict.
        overwrite: bool,
    },
}

/// Summary of keys added, changed, or removed between two [`ProjectEdits`] revisions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditsDiff {
    /// Revision before reload.
    pub old_revision: u64,
    /// Revision after reload.
    pub new_revision: u64,
    /// Class descriptors whose rename changed.
    pub renamed_classes: BTreeSet<String>,
    /// Field descriptors whose rename changed.
    pub renamed_fields: BTreeSet<String>,
    /// Method descriptors whose rename changed.
    pub renamed_methods: BTreeSet<String>,
    /// Local keys whose rename changed.
    pub renamed_locals: BTreeSet<String>,
    /// Class descriptors whose comment changed.
    pub commented_classes: BTreeSet<String>,
    /// Field descriptors whose comment changed.
    pub commented_fields: BTreeSet<String>,
    /// Method descriptors whose comment changed.
    pub commented_methods: BTreeSet<String>,
    /// Method-offset keys whose comment changed.
    pub commented_offsets: BTreeSet<String>,
    /// Whether the persisted [`FilterConfig`] changed.
    pub filters_changed: bool,
}

impl EditsDiff {
    /// Whether any rename changed.
    #[must_use]
    pub fn has_rename_changes(&self) -> bool {
        !self.renamed_classes.is_empty()
            || !self.renamed_fields.is_empty()
            || !self.renamed_methods.is_empty()
            || !self.renamed_locals.is_empty()
    }

    /// Whether any comment changed.
    #[must_use]
    pub fn has_comment_changes(&self) -> bool {
        !self.commented_classes.is_empty()
            || !self.commented_fields.is_empty()
            || !self.commented_methods.is_empty()
            || !self.commented_offsets.is_empty()
    }

    /// Whether any rename, comment, or filter changed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.has_rename_changes() && !self.has_comment_changes() && !self.filters_changed
    }
}

/// Validates a user-supplied identifier name for Java and Kotlin compatibility.
///
/// Rejects empty strings, `<init>`, `<clinit>`, Java keywords/literals, Java restricted
/// identifiers, Kotlin hard keywords, underscore-only names, invalid identifier characters,
/// and identifiers exceeding [`MAX_IDENTIFIER_BYTES`].
pub fn validate_identifier(name: &str) -> Result<(), EditsError> {
    let bad = |reason: &'static str| EditsError::InvalidIdentifier {
        name: name.to_owned(),
        reason,
    };
    if name.is_empty() {
        return Err(bad("identifier cannot be empty"));
    }
    if name.len() > MAX_IDENTIFIER_BYTES {
        return Err(bad("identifier exceeds maximum length of 256 bytes"));
    }
    if name == "<init>" || name == "<clinit>" {
        return Err(bad("constructors and class initializers cannot be renamed"));
    }
    if name.chars().all(|c| c == '_') {
        return Err(bad("underscore-only identifiers are reserved"));
    }
    if !is_java_identifier(name) {
        return Err(bad("not a valid Java identifier or is a reserved keyword"));
    }
    if RESTRICTED_IDENTIFIERS.contains(&name) {
        return Err(bad("restricted Java identifier is not allowed"));
    }
    if is_kotlin_hard_keyword(name) {
        return Err(bad("Kotlin hard keyword is not allowed"));
    }
    Ok(())
}

/// Sanitizes a user comment string (`docs/DAEMON.md` §3.6).
///
/// - Enforces raw byte length `<= 4 KiB` ([`MAX_COMMENT_BYTES`]).
/// - Splits on all Unicode line breaks (`\r\n`, `\n`, `\r`, `\u{2028}`, `\u{2029}`).
/// - Strips control characters and Unicode bidirectional override/embedding characters so
///   comments cannot spoof code or inject terminal escapes.
/// - Rejoins normalized lines with `\n`.
pub fn sanitize_comment(raw: &str) -> Result<String, EditsError> {
    if raw.len() > MAX_COMMENT_BYTES {
        return Err(EditsError::InvalidComment(format!(
            "comment is {} bytes (limit is {MAX_COMMENT_BYTES} bytes)",
            raw.len()
        )));
    }
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    let _ = chars.next();
                }
                lines.push(std::mem::take(&mut current));
            }
            '\n' | '\u{2028}' | '\u{2029}' => {
                lines.push(std::mem::take(&mut current));
            }
            c if c.is_control() || is_bidi_control(c) => {}
            c => current.push(c),
        }
    }
    lines.push(current);
    Ok(lines.join("\n"))
}

/// Formats a comment into `// `-prefixed lines safe for direct Java/Kotlin emission.
///
/// Defensively splits on all Unicode line breaks (`\r\n`, `\r`, `\n`, `\u{2028}`, `\u{2029}`)
/// so raw line breaks can never escape a single-line comment.
#[must_use]
pub fn format_comment_lines(sanitized: &str) -> Vec<String> {
    if sanitized.is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut chars = sanitized.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    let _ = chars.next();
                }
                lines.push(format_single_comment_line(&current));
                current.clear();
            }
            '\n' | '\u{2028}' | '\u{2029}' => {
                lines.push(format_single_comment_line(&current));
                current.clear();
            }
            c => current.push(c),
        }
    }
    lines.push(format_single_comment_line(&current));
    lines
}

fn format_single_comment_line(line: &str) -> String {
    if line.is_empty() {
        "//".to_owned()
    } else {
        format!("// {line}")
    }
}

/// Whether `c` is a Unicode bidirectional formatting character (Trojan Source / display spoof).
const fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// Cached `stat()` metadata used for cheap external-modification detection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileStamp {
    modified: Option<SystemTime>,
    len: u64,
}

impl FileStamp {
    fn of(path: &Path) -> io::Result<Option<Self>> {
        match fs::metadata(path) {
            Ok(meta) => Ok(Some(Self {
                modified: meta.modified().ok(),
                len: meta.len(),
            })),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// Persistent sidecar store managing `.dexrs-project.json` with lockfile-merged atomic writes,
/// read-only directory fallback, and cheap `stat()` reload detection.
#[derive(Debug)]
pub struct SidecarStore {
    primary_path: PathBuf,
    fallback_path: Option<PathBuf>,
    active_path: PathBuf,
    input_sha256: String,
    last_stat: Option<FileStamp>,
    edits: ProjectEdits,
    lock_timeout: Duration,
    stale_lock_age: Duration,
}

impl SidecarStore {
    /// Opens (or initializes) a [`SidecarStore`] at `primary_path`, with optional
    /// `fallback_path` used when `primary_path`'s directory is read-only.
    pub fn open(
        primary_path: PathBuf,
        fallback_path: Option<PathBuf>,
        input_sha256: impl Into<String>,
    ) -> Result<Self, EditsError> {
        let input_sha256 = input_sha256.into();
        let primary_stamp = FileStamp::of(&primary_path).map_err(|source| EditsError::Io {
            path: primary_path.clone(),
            source,
        })?;
        let fallback_stamp = match &fallback_path {
            Some(fb) => FileStamp::of(fb).map_err(|source| EditsError::Io {
                path: fb.clone(),
                source,
            })?,
            None => None,
        };

        let (active_path, edits, last_stat) = match (primary_stamp, fallback_stamp, &fallback_path)
        {
            (Some(p_stamp), Some(fb_stamp), Some(fb)) => {
                let p_edits = read_edits_file(&primary_path)?;
                let fb_edits = read_edits_file(fb)?;
                if is_dir_readonly(primary_path.parent()) || fb_edits.revision > p_edits.revision {
                    (fb.clone(), fb_edits, Some(fb_stamp))
                } else {
                    (primary_path.clone(), p_edits, Some(p_stamp))
                }
            }
            (Some(p_stamp), _, _) => {
                let edits = read_edits_file(&primary_path)?;
                (primary_path.clone(), edits, Some(p_stamp))
            }
            (None, Some(fb_stamp), Some(fb)) => {
                let edits = read_edits_file(fb)?;
                (fb.clone(), edits, Some(fb_stamp))
            }
            (None, _, _) => (primary_path.clone(), ProjectEdits::new(&input_sha256), None),
        };

        Ok(Self {
            primary_path,
            fallback_path,
            active_path,
            input_sha256,
            last_stat,
            edits,
            lock_timeout: DEFAULT_LOCK_TIMEOUT,
            stale_lock_age: DEFAULT_STALE_LOCK_AGE,
        })
    }

    /// Configures lock retry timeout and stale-lock reclamation age (useful for tests).
    #[must_use]
    pub const fn with_lock_policy(
        mut self,
        lock_timeout: Duration,
        stale_lock_age: Duration,
    ) -> Self {
        self.lock_timeout = lock_timeout;
        self.stale_lock_age = stale_lock_age;
        self
    }

    /// Returns the currently active sidecar path (either primary or cache fallback).
    #[must_use]
    pub fn active_path(&self) -> &Path {
        &self.active_path
    }

    /// Returns the primary sidecar path.
    #[must_use]
    pub fn primary_path(&self) -> &Path {
        &self.primary_path
    }

    /// Returns the latest in-memory [`ProjectEdits`] snapshot.
    #[must_use]
    pub fn edits(&self) -> &ProjectEdits {
        &self.edits
    }

    /// Applies one [`EditDelta`] via lockfile-protected read-merge-write.
    pub fn mutate(&mut self, delta: &EditDelta) -> Result<&ProjectEdits, EditsError> {
        self.mutate_batch(std::slice::from_ref(delta))
    }

    /// Applies a slice of [`EditDelta`]s atomically under `<active_path>.lock`.
    ///
    /// Re-reads the latest on-disk JSON inside the lock so concurrent processes never lose
    /// updates, increments `revision`, writes to `<path>.tmp.<pid>.<seq>`, calls `sync_all()`,
    /// atomically renames into place, and releases the `.lock` file. Falls back to
    /// `fallback_path` if the primary directory is read-only.
    pub fn mutate_batch(&mut self, deltas: &[EditDelta]) -> Result<&ProjectEdits, EditsError> {
        // Validate deltas before touching disk so invalid inputs never create files or locks.
        let mut probe = self.edits.clone();
        for d in deltas {
            let _ = probe.apply_delta(d)?;
        }

        let mut fell_back = false;
        let lock = match self.acquire_lock(&self.active_path) {
            Ok(guard) => guard,
            Err(EditsError::Io { source, .. })
                if is_readonly_or_denied(&source)
                    && self.fallback_path.is_some()
                    && self.active_path == self.primary_path =>
            {
                let Some(fb) = self.fallback_path.clone() else {
                    return Err(EditsError::Io {
                        path: self.active_path.clone(),
                        source,
                    });
                };
                if let Some(parent) = fb.parent() {
                    fs::create_dir_all(parent).map_err(|err| EditsError::Io {
                        path: parent.to_path_buf(),
                        source: err,
                    })?;
                }
                self.active_path = fb;
                fell_back = true;
                self.acquire_lock(&self.active_path)?
            }
            Err(e) => return Err(e),
        };

        let mut latest = match read_edits_file(&self.active_path) {
            Ok(edits) => edits,
            Err(EditsError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
                if fell_back {
                    self.edits.clone()
                } else {
                    ProjectEdits::new(&self.input_sha256)
                }
            }
            Err(e) => return Err(e),
        };
        if latest.input_sha256.is_empty() && !self.input_sha256.is_empty() {
            latest.input_sha256.clone_from(&self.input_sha256);
        }

        let mut any_changed = false;
        for delta in deltas {
            if latest.apply_delta(delta)? {
                any_changed = true;
            }
        }

        if any_changed {
            latest.schema_version = EDITS_SCHEMA_VERSION;
            latest.revision = latest.revision.saturating_add(1);
            let json = latest.to_pretty_json();
            write_atomic_synced(&self.active_path, json.as_bytes())?;
            self.last_stat = FileStamp::of(&self.active_path).map_err(|source| EditsError::Io {
                path: self.active_path.clone(),
                source,
            })?;
        }
        self.edits = latest;
        drop(lock);
        Ok(&self.edits)
    }

    /// Performs a cheap `stat()` `(mtime, len)` check on the active sidecar file.
    ///
    /// If the file changed externally, reloads it, updates internal state, and returns
    /// `Ok(Some(diff))`; otherwise returns `Ok(None)` without reading the file.
    pub fn reload_if_changed(&mut self) -> Result<Option<EditsDiff>, EditsError> {
        let current_stamp = FileStamp::of(&self.active_path).map_err(|source| EditsError::Io {
            path: self.active_path.clone(),
            source,
        })?;
        if current_stamp == self.last_stat {
            return Ok(None);
        }
        let fresh = if current_stamp.is_some() {
            read_edits_file(&self.active_path)?
        } else {
            ProjectEdits::new(&self.input_sha256)
        };
        let diff = self.edits.diff(&fresh);
        self.edits = fresh;
        self.last_stat = current_stamp;
        Ok(Some(diff))
    }

    fn acquire_lock(&self, target: &Path) -> Result<LockGuard, EditsError> {
        if let Some(parent) = target.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|source| EditsError::Io {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
        }
        let lock_path = lock_path_for(target);
        let deadline = Instant::now() + self.lock_timeout;
        let mut backoff = Duration::from_millis(2);

        loop {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
            {
                Ok(mut file) => {
                    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
                    let token = format!(
                        "pid={}\nseq={seq}\nunix_ms={}\n",
                        std::process::id(),
                        now_unix_ms()
                    );
                    if let Err(source) =
                        file.write_all(token.as_bytes()).and_then(|()| file.flush())
                    {
                        drop(file);
                        let _ = fs::remove_file(&lock_path);
                        return Err(EditsError::Io {
                            path: lock_path,
                            source,
                        });
                    }
                    return Ok(LockGuard {
                        path: lock_path,
                        token,
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    if is_lock_stale(&lock_path, self.stale_lock_age) {
                        try_reclaim_stale_lock(&lock_path, self.stale_lock_age)?;
                    }
                    if Instant::now() >= deadline {
                        return Err(EditsError::LockTimeout { lock_path });
                    }
                    thread::sleep(backoff);
                    backoff = (backoff * 2).min(Duration::from_millis(25));
                }
                Err(source) => {
                    return Err(EditsError::Io {
                        path: lock_path,
                        source,
                    });
                }
            }
        }
    }
}

/// RAII lockfile guard deleting `<path>.lock` on drop only if it still owns the lock token.
struct LockGuard {
    path: PathBuf,
    token: String,
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        if read_small_lock_file(&self.path).is_some_and(|bytes| bytes == self.token.as_bytes()) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Short-lived guard for `<lock>.reclaim` ensuring cleanup on all exits.
struct ReclaimGuard {
    path: PathBuf,
}

impl Drop for ReclaimGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Computes `<path>.lock` without replacing any existing file extension.
#[must_use]
pub fn lock_path_for(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".lock");
    PathBuf::from(os)
}

fn reclaim_path_for(lock_path: &Path) -> PathBuf {
    let mut os = lock_path.as_os_str().to_os_string();
    os.push(".reclaim");
    PathBuf::from(os)
}

fn read_small_lock_file(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take(512).read_to_end(&mut buf).ok()?;
    Some(buf)
}

fn try_reclaim_stale_lock(lock_path: &Path, stale_age: Duration) -> Result<(), EditsError> {
    let reclaim_path = reclaim_path_for(lock_path);
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&reclaim_path)
    {
        Ok(mut f) => {
            let _guard = ReclaimGuard { path: reclaim_path };
            let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let _ = write!(
                f,
                "pid={}\nseq={seq}\nunix_ms={}\n",
                std::process::id(),
                now_unix_ms()
            );
            let _ = f.flush();
            // Re-check staleness inside the reclaim lock to eliminate the TOCTOU window.
            if is_lock_stale(lock_path, stale_age) {
                match fs::remove_file(lock_path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(source) => {
                        return Err(EditsError::Io {
                            path: lock_path.to_path_buf(),
                            source,
                        });
                    }
                }
            }
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            // Reclaim abandoned `.reclaim` files if they themselves are stale.
            if is_lock_stale(&reclaim_path, stale_age) {
                match fs::remove_file(&reclaim_path) {
                    Ok(()) => {}
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                    Err(source) => {
                        return Err(EditsError::Io {
                            path: reclaim_path,
                            source,
                        });
                    }
                }
            }
            Ok(())
        }
        Err(source) => Err(EditsError::Io {
            path: reclaim_path,
            source,
        }),
    }
}

fn is_lock_stale(lock_path: &Path, stale_age: Duration) -> bool {
    let Ok(meta) = fs::symlink_metadata(lock_path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    SystemTime::now()
        .duration_since(modified)
        .is_ok_and(|age| age > stale_age)
}

fn is_dir_readonly(dir: Option<&Path>) -> bool {
    let Some(dir) = dir else {
        return false;
    };
    if dir.as_os_str().is_empty() {
        return false;
    }
    fs::metadata(dir).is_ok_and(|meta| meta.permissions().readonly())
}

fn is_readonly_or_denied(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::PermissionDenied || err.kind() == io::ErrorKind::ReadOnlyFilesystem
}

fn now_unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

fn read_edits_file(path: &Path) -> Result<ProjectEdits, EditsError> {
    let file = File::open(path).map_err(|source| EditsError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let meta = file.metadata().map_err(|source| EditsError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    if !meta.is_file() {
        return Err(EditsError::Io {
            path: path.to_path_buf(),
            source: io::Error::new(
                io::ErrorKind::InvalidInput,
                "edits sidecar is not a regular file",
            ),
        });
    }
    if meta.len() > MAX_EDITS_FILE_BYTES as u64 {
        return Err(EditsError::FileTooLarge {
            len: meta.len(),
            max: MAX_EDITS_FILE_BYTES,
        });
    }
    let mut bytes = Vec::new();
    let limit = (MAX_EDITS_FILE_BYTES as u64).saturating_add(1);
    file.take(limit)
        .read_to_end(&mut bytes)
        .map_err(|source| EditsError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    if bytes.len() > MAX_EDITS_FILE_BYTES {
        return Err(EditsError::FileTooLarge {
            len: bytes.len() as u64,
            max: MAX_EDITS_FILE_BYTES,
        });
    }
    ProjectEdits::from_json_bytes(&bytes)
}

fn write_atomic_synced(dest: &Path, content: &[u8]) -> Result<(), EditsError> {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut tmp_os = dest.as_os_str().to_os_string();
    tmp_os.push(format!(".tmp.{}.{seq}", std::process::id()));
    let tmp_path = PathBuf::from(tmp_os);

    let write_res = (|| -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        file.write_all(content)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp_path, dest)?;
        Ok(())
    })();

    if let Err(source) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(EditsError::Io {
            path: dest.to_path_buf(),
            source,
        });
    }
    Ok(())
}

fn map_to_json(map: &BTreeMap<String, String>) -> JsonValue {
    JsonValue::object(map.iter().map(|(k, v)| (k.as_str(), JsonValue::str(v))))
}

fn read_string_map(
    parent: &JsonValue,
    field: &str,
) -> Result<BTreeMap<String, String>, EditsError> {
    let Some(obj) = parent.get(field) else {
        return Ok(BTreeMap::new());
    };
    if !matches!(obj, JsonValue::Object(_)) {
        return Err(EditsError::InvalidJson(format!(
            "`{field}` must be a JSON object"
        )));
    }
    let mut out = BTreeMap::new();
    for (k, v) in obj.members() {
        let val = v.as_string().ok_or_else(|| {
            EditsError::InvalidJson(format!("`{field}.{k}` must be a JSON string"))
        })?;
        out.insert(k.clone(), val);
    }
    Ok(out)
}

fn read_comment_map(
    parent: &JsonValue,
    field: &str,
) -> Result<BTreeMap<String, String>, EditsError> {
    let raw = read_string_map(parent, field)?;
    let mut out = BTreeMap::new();
    for (k, v) in raw {
        let sanitized = sanitize_comment(&v)?;
        if !sanitized.is_empty() {
            out.insert(k, sanitized);
        }
    }
    Ok(out)
}

fn map_diff_keys(
    old: &BTreeMap<String, String>,
    new: &BTreeMap<String, String>,
) -> BTreeSet<String> {
    let mut changed = BTreeSet::new();
    for (k, v) in old {
        if new.get(k) != Some(v) {
            changed.insert(k.clone());
        }
    }
    for (k, v) in new {
        if old.get(k) != Some(v) {
            changed.insert(k.clone());
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::sync::Arc;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "dexrs-server-edits-{}-{tag}-{seq}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn json_round_trip_and_size_cap() {
        let mut edits = ProjectEdits::new("a".repeat(64));
        edits.revision = 7;
        edits
            .renames
            .classes
            .insert("La/b;".to_owned(), "AuthClient".to_owned());
        edits.renames.fields.insert(
            "La/b;->c:Ljava/lang/String;".to_owned(),
            "apiToken".to_owned(),
        );
        edits
            .renames
            .methods
            .insert("La/b;->d(I)Z".to_owned(), "verifyToken".to_owned());
        edits
            .renames
            .locals
            .insert("La/b;->d(I)Z#param:0".to_owned(), "flags".to_owned());
        edits
            .comments
            .classes
            .insert("La/b;".to_owned(), "Handles auth".to_owned());
        edits
            .comments
            .offsets
            .insert("La/b;->d(I)Z@0x001a".to_owned(), "HMAC check".to_owned());

        let text = edits.to_pretty_json();
        let parsed = ProjectEdits::from_json_bytes(text.as_bytes()).unwrap();
        assert_eq!(parsed, edits);

        let oversized = vec![b' '; MAX_EDITS_FILE_BYTES + 1];
        assert!(matches!(
            ProjectEdits::from_json_bytes(&oversized),
            Err(EditsError::FileTooLarge { .. })
        ));
    }

    #[test]
    fn identifier_validation_rejects_keywords_and_ctors() {
        for good in ["AuthClient", "apiToken", "verify_token2", "élan", "$helper"] {
            assert!(validate_identifier(good).is_ok(), "{good}");
        }
        for bad in [
            "", "<init>", "<clinit>", "class", "public", "null", "true", "false", "_", "___",
            "var", "yield", "record", "fun", "val", "when", "object", "1abc", "a-b", "a b",
        ] {
            assert!(validate_identifier(bad).is_err(), "{bad} should fail");
        }
    }

    #[test]
    fn comment_sanitization_strips_controls_bidi_and_normalizes_line_breaks() {
        let raw =
            "line1\r\nline2\rline3\u{2028}line4\u{2029}safe\u{202E}evil\u{001B}[31m\u{0007}ok";
        let sanitized = sanitize_comment(raw).unwrap();
        assert_eq!(sanitized, "line1\nline2\nline3\nline4\nsafeevil[31mok");
        assert_eq!(
            format_comment_lines(&sanitized),
            vec![
                "// line1",
                "// line2",
                "// line3",
                "// line4",
                "// safeevil[31mok",
            ]
        );

        let too_big = "x".repeat(MAX_COMMENT_BYTES + 1);
        assert!(matches!(
            sanitize_comment(&too_big),
            Err(EditsError::InvalidComment(_))
        ));
    }

    #[test]
    fn concurrent_lockfile_merge_preserves_every_update() {
        let dir = TempDir::new("concurrent");
        let path = Arc::new(dir.0.join("app.dexrs-project.json"));
        let sha = "0".repeat(64);

        let threads = 6usize;
        let per_thread = 10usize;
        let mut handles = Vec::new();
        for t in 0..threads {
            let path = Arc::clone(&path);
            let sha = sha.clone();
            handles.push(thread::spawn(move || {
                let mut store = SidecarStore::open((*path).clone(), None, sha).unwrap();
                for i in 0..per_thread {
                    store
                        .mutate(&EditDelta::Rename {
                            kind: RenameKind::Class,
                            target: format!("Lp{t}/C{i};"),
                            new_name: format!("Renamed_{t}_{i}"),
                        })
                        .unwrap();
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }

        let final_store = SidecarStore::open((*path).clone(), None, sha).unwrap();
        assert_eq!(
            final_store.edits().renames.classes.len(),
            threads * per_thread
        );
        assert_eq!(final_store.edits().revision, (threads * per_thread) as u64);
        assert!(!lock_path_for(&path).exists());
    }

    #[test]
    fn stale_lock_is_reclaimed_and_reload_if_changed_detects_external_edits() {
        let dir = TempDir::new("stale-lock");
        let path = dir.0.join("app.dexrs-project.json");
        let lock_path = lock_path_for(&path);

        // Create a stale lockfile backdated by 60 seconds.
        let lock_file = File::create(&lock_path).unwrap();
        let past = SystemTime::now() - Duration::from_secs(60);
        lock_file.set_modified(past).unwrap();
        drop(lock_file);

        let mut store_a = SidecarStore::open(path.clone(), None, "deadbeef")
            .unwrap()
            .with_lock_policy(Duration::from_secs(2), Duration::from_secs(30));
        let mut store_b = SidecarStore::open(path.clone(), None, "deadbeef").unwrap();

        // Store A reclaims the stale lock and writes a rename.
        store_a
            .mutate(&EditDelta::Rename {
                kind: RenameKind::Method,
                target: "La/b;->m()V".to_owned(),
                new_name: "runTask".to_owned(),
            })
            .unwrap();
        assert_eq!(store_a.edits().revision, 1);

        // Store B detects the external change via stat() and returns the exact diff.
        let diff = store_b.reload_if_changed().unwrap().unwrap();
        assert!(diff.renamed_methods.contains("La/b;->m()V"));
        assert_eq!(diff.new_revision, 1);

        // Second reload without external modification is a cheap no-op.
        assert!(store_b.reload_if_changed().unwrap().is_none());

        // Revert rename with empty string.
        store_b
            .mutate(&EditDelta::Rename {
                kind: RenameKind::Method,
                target: "La/b;->m()V".to_owned(),
                new_name: String::new(),
            })
            .unwrap();
        assert!(store_b.edits().renames.methods.is_empty());
        assert_eq!(store_b.edits().revision, 2);
    }

    #[cfg(unix)]
    #[test]
    fn readonly_primary_dir_falls_back_to_cache_path() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = TempDir::new("readonly");
        let ro_dir = dir.0.join("ro");
        let cache_dir = dir.0.join("cache");
        fs::create_dir_all(&ro_dir).unwrap();
        fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o555)).unwrap();

        let primary = ro_dir.join("app.dexrs-project.json");
        let fallback = cache_dir.join("edits.json");

        let mut store = SidecarStore::open(primary, Some(fallback.clone()), "abc").unwrap();
        let res = store.mutate(&EditDelta::SetComment {
            kind: CommentKind::Class,
            target: "La/B;".to_owned(),
            text: "Note".to_owned(),
        });

        // Restore write bit before assertions so TempDir cleanup always succeeds.
        let _ = fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o755));

        // Note: if running as root, 0o555 may still be writable; handle both cleanly.
        assert!(res.is_ok(), "{res:?}");
        assert_eq!(
            store
                .edits()
                .comments
                .classes
                .get("La/B;")
                .map(String::as_str),
            Some("Note")
        );
        if store.active_path() == fallback {
            assert!(fallback.exists());
        }
    }

    #[test]
    fn noop_mutate_does_not_write_disk_and_disk_comments_are_sanitized() {
        let dir = TempDir::new("noop-and-sanitize");
        let path = dir.0.join("edits.json");

        // No-op mutate (empty batch and reverting missing rename) must not create a file or bump revision.
        let mut store = SidecarStore::open(path.clone(), None, "sha").unwrap();
        store.mutate_batch(&[]).unwrap();
        assert!(!path.exists());
        assert_eq!(store.edits().revision, 0);

        store
            .mutate(&EditDelta::Rename {
                kind: RenameKind::Class,
                target: "La/Missing;".to_owned(),
                new_name: String::new(),
            })
            .unwrap();
        assert!(!path.exists());
        assert_eq!(store.edits().revision, 0);

        // Non-object `renames` or `comments` rejected.
        let bad_renames = r#"{"schema_version":1,"renames":[]}"#;
        assert!(matches!(
            ProjectEdits::from_json_bytes(bad_renames.as_bytes()),
            Err(EditsError::InvalidJson(_))
        ));
        let bad_comments = r#"{"schema_version":1,"comments":"oops"}"#;
        assert!(matches!(
            ProjectEdits::from_json_bytes(bad_comments.as_bytes()),
            Err(EditsError::InvalidJson(_))
        ));

        // Oversized comment on disk rejected.
        let big_comment = format!(
            r#"{{"schema_version":1,"comments":{{"classes":{{"La/B;":"{}"}}}}}}"#,
            "x".repeat(MAX_COMMENT_BYTES + 1)
        );
        assert!(matches!(
            ProjectEdits::from_json_bytes(big_comment.as_bytes()),
            Err(EditsError::InvalidComment(_))
        ));

        // Raw disk comments with bidi controls & CR/LF/LS/PS are sanitized on load.
        let raw_disk = "{\"schema_version\":1,\"comments\":{\"classes\":{\"La/B;\":\"a\\r\\nb\\u202Ec\\u2028d\"}}}";
        let loaded = ProjectEdits::from_json_bytes(raw_disk.as_bytes()).unwrap();
        assert_eq!(
            loaded.comments.classes.get("La/B;").map(String::as_str),
            Some("a\nbc\nd")
        );

        // format_comment_lines defensively splits all Unicode line breaks even on raw input.
        assert_eq!(
            format_comment_lines("l1\r\nl2\rl3\u{2028}l4\u{2029}l5"),
            vec!["// l1", "// l2", "// l3", "// l4", "// l5"]
        );
    }

    #[test]
    fn unremovable_stale_lock_surfaces_error_and_guard_checks_owner_token() {
        let dir = TempDir::new("lock-safety");
        let path = dir.0.join("app.dexrs-project.json");
        let lock = lock_path_for(&path);

        // Place a directory at the lock path so fs::remove_file fails with non-NotFound error.
        fs::create_dir(&lock).unwrap();
        let mut store = SidecarStore::open(path.clone(), None, "sha")
            .unwrap()
            .with_lock_policy(Duration::from_millis(80), Duration::ZERO);
        let res = store.mutate(&EditDelta::Rename {
            kind: RenameKind::Class,
            target: "La/B;".to_owned(),
            new_name: "C".to_owned(),
        });
        assert!(
            matches!(
                res,
                Err(EditsError::Io { .. } | EditsError::LockTimeout { .. })
            ),
            "expected clean error without busy-loop, got {res:?}"
        );
        fs::remove_dir(&lock).unwrap();

        // Verify LockGuard::drop does NOT delete a lockfile whose owner token changed.
        let guard = LockGuard {
            path: lock.clone(),
            token: "pid=1\nseq=1\nunix_ms=1\n".to_owned(),
        };
        fs::write(&lock, "pid=2\nseq=99\nunix_ms=2\n").unwrap();
        drop(guard);
        assert!(
            lock.exists(),
            "LockGuard::drop must not unlink a lockfile owned by a different token"
        );
        let _ = fs::remove_file(&lock);
    }

    #[cfg(unix)]
    #[test]
    fn readonly_fallback_preserves_primary_edits_and_is_preferred_on_reopen() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = TempDir::new("ro-preserve");
        let ro_dir = dir.0.join("ro");
        let cache_dir = dir.0.join("cache");
        fs::create_dir_all(&ro_dir).unwrap();

        let primary = ro_dir.join("app.dexrs-project.json");
        let fallback = cache_dir.join("edits.json");

        // Seed primary with an initial edit while writable.
        {
            let mut init =
                SidecarStore::open(primary.clone(), Some(fallback.clone()), "sha").unwrap();
            init.mutate(&EditDelta::Rename {
                kind: RenameKind::Class,
                target: "La/Orig;".to_owned(),
                new_name: "OriginalClass".to_owned(),
            })
            .unwrap();
            assert_eq!(init.edits().revision, 1);
        }

        // Make primary directory read-only.
        fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o555)).unwrap();

        let mut store = SidecarStore::open(primary.clone(), Some(fallback.clone()), "sha").unwrap();
        let res = store.mutate(&EditDelta::SetComment {
            kind: CommentKind::Class,
            target: "La/Orig;".to_owned(),
            text: "Added while read-only".to_owned(),
        });

        let reopened = SidecarStore::open(primary.clone(), Some(fallback.clone()), "sha");

        // Restore write bit before assertions so TempDir cleanup always succeeds.
        let _ = fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o755));

        assert!(res.is_ok(), "{res:?}");
        assert_eq!(
            store
                .edits()
                .renames
                .classes
                .get("La/Orig;")
                .map(String::as_str),
            Some("OriginalClass"),
            "primary edits must be preserved when falling back"
        );
        assert_eq!(
            store
                .edits()
                .comments
                .classes
                .get("La/Orig;")
                .map(String::as_str),
            Some("Added while read-only")
        );

        let reopened = reopened.unwrap();
        assert_eq!(
            reopened
                .edits()
                .renames
                .classes
                .get("La/Orig;")
                .map(String::as_str),
            Some("OriginalClass")
        );
        assert_eq!(
            reopened
                .edits()
                .comments
                .classes
                .get("La/Orig;")
                .map(String::as_str),
            Some("Added while read-only")
        );
        if store.active_path() == fallback {
            assert_eq!(reopened.active_path(), fallback);
            // Even after primary directory becomes writable again, newer revision in fallback wins.
            let reopened_rw = SidecarStore::open(primary, Some(fallback.clone()), "sha").unwrap();
            assert_eq!(reopened_rw.active_path(), fallback);
            assert_eq!(reopened_rw.edits().revision, 2);
        }
    }
}
