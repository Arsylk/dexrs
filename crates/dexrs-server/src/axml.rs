//! Zero-dependency binary `AndroidManifest.xml` (AXML) decoder.
//!
//! Decodes Android's compiled `ResChunk_header` binary XML tree into a structured
//! [`AndroidManifest`] without external crates or `unsafe` code. Supports both
//! UTF-16LE and UTF-8/MUTF-8 string pools, Android resource-ID attribute recovery
//! (`RES_XML_RESOURCE_MAP_TYPE`) when obfuscators strip attribute names, and
//! bounded parsing against hostile or malformed inputs.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::{self, Write as _};
use std::sync::Arc;

use dexrs_container::{Artifact, ZipEntry, ZipLimits};
use dexrs_json::JsonValue;
use dexrs_plugin::{EvalManifestComponent, EvalMetaValue};

/// Maximum input size accepted by [`parse_axml`] (128 MiB). Droppers pad the manifest with
/// 55 to 65 MB chunks of an unknown type, which the platform (and this parser) skips.
pub const MAX_INPUT_BYTES: usize = 128 * 1024 * 1024;

/// Maximum cumulative decoded bytes allowed across a string pool (32 MiB).
const MAX_DECODED_POOL_BYTES: usize = 32 * 1024 * 1024;

/// Maximum cumulative output string bytes retained in a parsed [`AndroidManifest`] (32 MiB).
const MAX_OUTPUT_STR_BYTES: usize = 32 * 1024 * 1024;

/// Maximum number of strings accepted in a single `RES_STRING_POOL_TYPE` chunk.
pub const MAX_STRINGS: usize = 1_000_000;

/// Maximum XML element nesting depth accepted by [`parse_axml`].
pub const MAX_DEPTH: usize = 128;

/// Maximum number of attributes accepted on a single XML element.
pub const MAX_ATTRS_PER_ELEM: usize = 4096;

/// Maximum number of XML start elements accepted in a single manifest.
pub const MAX_ELEMENTS: usize = 100_000;

/// Cap on recorded non-fatal anomalies so hostile inputs cannot cause unbounded growth.
const MAX_ANOMALIES: usize = 64;

/// Sentinel index for an absent string pool reference (`-1i32 as u32`).
const NO_INDEX: u32 = 0xFFFF_FFFF;

// `ResChunk_header` chunk types (`androidfw/ResourceTypes.h`).
const RES_STRING_POOL_TYPE: u16 = 0x0001;
const RES_XML_TYPE: u16 = 0x0003;
const RES_XML_START_NAMESPACE_TYPE: u16 = 0x0100;
const RES_XML_END_NAMESPACE_TYPE: u16 = 0x0101;
const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
const RES_XML_CDATA_TYPE: u16 = 0x0104;
const RES_XML_RESOURCE_MAP_TYPE: u16 = 0x0180;

// `ResStringPool_header` flags.
const STRING_POOL_UTF8_FLAG: u32 = 0x0100;

// `Res_value` data types.
const TYPE_REFERENCE: u8 = 0x01;
const TYPE_ATTRIBUTE: u8 = 0x02;
const TYPE_STRING: u8 = 0x03;
const TYPE_FLOAT: u8 = 0x04;
const TYPE_INT_DEC: u8 = 0x10;
const TYPE_INT_HEX: u8 = 0x11;
const TYPE_INT_BOOLEAN: u8 = 0x12;
/// The last of the integer types, which end with the colours.
const TYPE_LAST_INT: u8 = 0x1f;

// Well-known `android.R.attr` resource IDs.
const ATTR_LABEL: u32 = 0x0101_0001;
const ATTR_ICON: u32 = 0x0101_0002;
const ATTR_NAME: u32 = 0x0101_0003;
const ATTR_PERMISSION: u32 = 0x0101_0006;
const ATTR_ENABLED: u32 = 0x0101_000e;
const ATTR_DEBUGGABLE: u32 = 0x0101_000f;
const ATTR_EXPORTED: u32 = 0x0101_0010;
const ATTR_PROCESS: u32 = 0x0101_0011;
const ATTR_AUTHORITIES: u32 = 0x0101_001e;
const ATTR_VALUE: u32 = 0x0101_0024;
const ATTR_RESOURCE: u32 = 0x0101_0025;
const ATTR_MIME_TYPE: u32 = 0x0101_0026;
const ATTR_SCHEME: u32 = 0x0101_0027;
const ATTR_HOST: u32 = 0x0101_0028;
const ATTR_PORT: u32 = 0x0101_0029;
const ATTR_PATH: u32 = 0x0101_002a;
const ATTR_PATH_PREFIX: u32 = 0x0101_002b;
const ATTR_PATH_PATTERN: u32 = 0x0101_002c;
const ATTR_MIN_SDK_VERSION: u32 = 0x0101_020c;
const ATTR_VERSION_CODE: u32 = 0x0101_021b;
const ATTR_VERSION_NAME: u32 = 0x0101_021c;
const ATTR_TARGET_SDK_VERSION: u32 = 0x0101_0270;
const ATTR_MAX_SDK_VERSION: u32 = 0x0101_0271;
const ATTR_ALLOW_BACKUP: u32 = 0x0101_0280;
const ATTR_USES_CLEARTEXT_TRAFFIC: u32 = 0x0101_04ec;
const ATTR_NETWORK_SECURITY_CONFIG: u32 = 0x0101_0527;
const ATTR_EXTRACT_NATIVE_LIBS: u32 = 0x0101_04ea;
const ATTR_VERSION_CODE_MAJOR: u32 = 0x0101_0576;

const ANDROID_NAMESPACE_URI: &str = "http://schemas.android.com/apk/res/android";
const ACTION_MAIN: &str = "android.intent.action.MAIN";
const CATEGORY_LAUNCHER: &str = "android.intent.category.LAUNCHER";

/// Errors produced while decoding a binary `AndroidManifest.xml` (AXML) stream
/// or extracting it from an archive.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AxmlError {
    /// Input exceeds [`MAX_INPUT_BYTES`].
    InputTooLarge {
        /// Actual byte length of the input.
        len: usize,
        /// Configured byte limit.
        limit: usize,
    },
    /// Root chunk does not have the `RES_XML_TYPE` (`0x0003`) magic.
    InvalidMagic {
        /// Chunk type found at offset 0.
        found: u16,
    },
    /// Input ended before a declared chunk or structure could be read.
    Truncated {
        /// Byte offset where the read began.
        offset: usize,
        /// Number of bytes required.
        needed: usize,
        /// Number of bytes remaining in the enclosing buffer.
        available: usize,
    },
    /// A `ResChunk_header` had invalid `header_size` or `size` fields.
    InvalidChunkHeader {
        /// Byte offset of the chunk.
        offset: usize,
        /// Raw chunk type.
        chunk_type: u16,
        /// Declared header size.
        header_size: u16,
        /// Declared total chunk size.
        chunk_size: u32,
    },
    /// The `RES_STRING_POOL_TYPE` chunk is structurally malformed.
    InvalidStringPool {
        /// Short description of the structural fault.
        reason: &'static str,
    },
    /// An XML node chunk (`START_ELEMENT`, `END_ELEMENT`, etc.) is structurally malformed.
    InvalidElement {
        /// Byte offset of the offending chunk.
        offset: usize,
        /// Short description of the structural fault.
        reason: &'static str,
    },
    /// XML element nesting exceeded [`MAX_DEPTH`].
    MaxDepthExceeded {
        /// Configured nesting depth limit.
        limit: usize,
    },
    /// A safety cap ([`MAX_STRINGS`], [`MAX_ATTRS_PER_ELEM`], [`MAX_ELEMENTS`]) was exceeded.
    LimitExceeded {
        /// Which bounded resource exceeded its limit.
        kind: &'static str,
        /// Declared or observed count.
        count: usize,
        /// Configured maximum count.
        limit: usize,
    },
    /// The binary XML stream contained no `<manifest>` root element.
    MissingManifestRoot,
    /// Extracting `AndroidManifest.xml` from a container archive failed.
    Container(Box<str>),
}

impl fmt::Display for AxmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputTooLarge { len, limit } => {
                write!(f, "AXML input size {len} exceeds limit of {limit} bytes")
            }
            Self::InvalidMagic { found } => {
                write!(
                    f,
                    "invalid AXML root chunk type 0x{found:04x} (expected 0x{RES_XML_TYPE:04x})"
                )
            }
            Self::Truncated {
                offset,
                needed,
                available,
            } => write!(
                f,
                "truncated AXML at offset 0x{offset:x}: needed {needed} bytes, only {available} available"
            ),
            Self::InvalidChunkHeader {
                offset,
                chunk_type,
                header_size,
                chunk_size,
            } => write!(
                f,
                "invalid AXML chunk header at offset 0x{offset:x} (type=0x{chunk_type:04x}, header_size={header_size}, size={chunk_size})"
            ),
            Self::InvalidStringPool { reason } => {
                write!(f, "invalid AXML string pool: {reason}")
            }
            Self::InvalidElement { offset, reason } => {
                write!(f, "invalid AXML element at offset 0x{offset:x}: {reason}")
            }
            Self::MaxDepthExceeded { limit } => {
                write!(f, "AXML element nesting exceeded maximum depth of {limit}")
            }
            Self::LimitExceeded { kind, count, limit } => {
                write!(f, "AXML {kind} count {count} exceeds limit of {limit}")
            }
            Self::MissingManifestRoot => {
                f.write_str("AXML document does not contain a <manifest> root element")
            }
            Self::Container(msg) => write!(f, "failed to read AndroidManifest.xml: {msg}"),
        }
    }
}

impl std::error::Error for AxmlError {}

/// Kind of Android application component declared inside `<application>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ManifestComponentKind {
    /// `<activity>` component.
    Activity,
    /// `<activity-alias>` component.
    ActivityAlias,
    /// `<service>` component.
    Service,
    /// `<receiver>` (`BroadcastReceiver`) component.
    Receiver,
    /// `<provider>` (`ContentProvider`) component.
    Provider,
}

impl ManifestComponentKind {
    /// Canonical lowercase XML tag name for this component kind.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Activity => "activity",
            Self::ActivityAlias => "activity-alias",
            Self::Service => "service",
            Self::Receiver => "receiver",
            Self::Provider => "provider",
        }
    }
}

/// URI and MIME-type matching specification from a `<data>` element inside an `<intent-filter>`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IntentData {
    /// URI scheme (`android:scheme`), e.g. `"https"` or `"myapp"`.
    pub scheme: Option<Box<str>>,
    /// URI host (`android:host`), e.g. `"example.com"`.
    pub host: Option<Box<str>>,
    /// URI port (`android:port`), e.g. `"443"`.
    pub port: Option<Box<str>>,
    /// Exact URI path (`android:path`).
    pub path: Option<Box<str>>,
    /// URI path prefix (`android:pathPrefix`).
    pub path_prefix: Option<Box<str>>,
    /// URI path glob pattern (`android:pathPattern`).
    pub path_pattern: Option<Box<str>>,
    /// MIME media type (`android:mimeType`).
    pub mime_type: Option<Box<str>>,
}

impl IntentData {
    /// Serializes this `<data>` entry to a [`JsonValue`].
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("scheme", opt_str_json(self.scheme.as_deref())),
            ("host", opt_str_json(self.host.as_deref())),
            ("port", opt_str_json(self.port.as_deref())),
            ("path", opt_str_json(self.path.as_deref())),
            ("path_prefix", opt_str_json(self.path_prefix.as_deref())),
            ("path_pattern", opt_str_json(self.path_pattern.as_deref())),
            ("mime_type", opt_str_json(self.mime_type.as_deref())),
        ])
    }
}

/// An `<intent-filter>` declared on a manifest component.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IntentFilter {
    /// Action names from child `<action android:name="..."/>` elements.
    pub actions: Vec<Box<str>>,
    /// Category names from child `<category android:name="..."/>` elements.
    pub categories: Vec<Box<str>>,
    /// Data match specifications from child `<data .../>` elements.
    pub data: Vec<IntentData>,
}

impl IntentFilter {
    /// Serializes this `<intent-filter>` to a [`JsonValue`].
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object([
            (
                "actions",
                JsonValue::strs(self.actions.iter().map(Box::as_ref)),
            ),
            (
                "categories",
                JsonValue::strs(self.categories.iter().map(Box::as_ref)),
            ),
            (
                "data",
                JsonValue::Array(self.data.iter().map(IntentData::to_json).collect()),
            ),
        ])
    }
}

/// An application component (`<activity>`, `<activity-alias>`, `<service>`,
/// `<receiver>`, or `<provider>`) parsed from `AndroidManifest.xml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestComponent {
    /// Component tag kind.
    pub kind: ManifestComponentKind,
    /// Fully-qualified Java/Kotlin class name resolved against the manifest package.
    pub name: Box<str>,
    /// Raw `android:name` attribute value as written in the manifest.
    pub raw_name: Box<str>,
    /// DEX type descriptor corresponding to [`Self::name`] (e.g. `Lcom/pkg/MainActivity;`).
    pub descriptor: Box<str>,
    /// Explicit `android:exported` attribute value, if present.
    pub exported: Option<bool>,
    /// Effective exported state following Android's default-exported semantics.
    pub effective_exported: bool,
    /// `android:enabled`: a boolean, or the resource that holds it.
    pub enabled: EvalMetaValue,
    /// Required caller permission (`android:permission`), if declared.
    pub permission: Option<Box<str>>,
    /// Dedicated process name (`android:process`), if declared.
    pub process: Option<Box<str>>,
    /// Content provider authorities (`android:authorities`), if declared.
    pub authorities: Option<Box<str>>,
    /// Child `<intent-filter>` declarations.
    pub intent_filters: Vec<IntentFilter>,
    /// Child `<meta-data>` declarations, by name.
    pub meta_data: Vec<(String, EvalMetaValue)>,
}

impl ManifestComponent {
    /// Serializes this component to a [`JsonValue`].
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("kind", JsonValue::str(self.kind.as_str())),
            ("name", JsonValue::str(&self.name)),
            ("raw_name", JsonValue::str(&self.raw_name)),
            ("descriptor", JsonValue::str(&self.descriptor)),
            ("exported", opt_bool_json(self.exported)),
            (
                "effective_exported",
                JsonValue::Bool(self.effective_exported),
            ),
            ("permission", opt_str_json(self.permission.as_deref())),
            ("process", opt_str_json(self.process.as_deref())),
            ("authorities", opt_str_json(self.authorities.as_deref())),
            (
                "intent_filters",
                JsonValue::Array(
                    self.intent_filters
                        .iter()
                        .map(IntentFilter::to_json)
                        .collect(),
                ),
            ),
        ])
    }
}

/// Structured representation of a decoded binary `AndroidManifest.xml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AndroidManifest {
    /// Application package name (`<manifest package="...">`).
    pub package: Box<str>,
    /// Combined 64-bit version code (`versionCodeMajor << 32 | versionCode as u32`, or `versionCode`).
    pub version_code: Option<i64>,
    /// Human-readable version string (`android:versionName`).
    pub version_name: Option<Box<str>>,
    /// Minimum Android API level (`<uses-sdk android:minSdkVersion>`).
    pub min_sdk: Option<u32>,
    /// Target Android API level (`<uses-sdk android:targetSdkVersion>`).
    pub target_sdk: Option<u32>,
    /// Maximum Android API level (`<uses-sdk android:maxSdkVersion>`).
    pub max_sdk: Option<u32>,
    /// Resolved custom `Application` subclass name (`<application android:name>`), if declared.
    pub application_name: Option<Box<str>>,
    /// Raw resource ID of `<application android:icon>`, if present.
    pub icon: Option<u32>,
    /// Whether `<application android:debuggable="true">` is set.
    pub debuggable: bool,
    /// Explicit `<application android:allowBackup>` value, if present.
    pub allow_backup: Option<bool>,
    /// Explicit `<application android:usesCleartextTraffic>` value, if present.
    pub uses_cleartext_traffic: Option<bool>,
    /// Raw resource ID of `<application android:networkSecurityConfig>`, if present.
    pub network_security_config: Option<u32>,
    /// Explicit `<application android:extractNativeLibs>` value, if present.
    pub extract_native_libs: Option<bool>,
    /// Requested permissions from `<uses-permission>` and `<uses-permission-sdk-23>`.
    pub permissions: Vec<Box<str>>,
    /// Custom permissions declared by `<permission android:name="...">`.
    pub declared_permissions: Vec<Box<str>>,
    /// Application components declared inside `<application>`.
    pub components: Vec<ManifestComponent>,
    /// The `<meta-data>` of `<application>`, by name.
    pub meta_data: Vec<(String, EvalMetaValue)>,
    /// Non-fatal anomalies observed while parsing (e.g. stripped attribute names recovered via resource IDs).
    pub anomalies: Vec<Box<str>>,
}

impl AndroidManifest {
    /// The requested permissions as the evaluator takes them.
    pub fn eval_permissions(&self) -> Vec<String> {
        self.permissions.iter().map(ToString::to_string).collect()
    }

    /// The components as the evaluator takes them.
    pub fn eval_components(&self) -> Vec<EvalManifestComponent> {
        self.components
            .iter()
            .map(|c| EvalManifestComponent {
                kind: c.kind.as_str(),
                name: c.name.to_string(),
                exported: c.effective_exported,
                enabled: c.enabled.clone(),
                permission: c.permission.as_deref().map(str::to_owned),
                process: c.process.as_deref().map(str::to_owned),
                authorities: c.authorities.as_deref().map(str::to_owned),
                meta_data: c.meta_data.clone(),
            })
            .collect()
    }

    /// Returns activities (including `<activity-alias>`) with an `<intent-filter>`
    /// containing both `android.intent.action.MAIN` and `android.intent.category.LAUNCHER`.
    pub fn launcher_activities(&self) -> Vec<&ManifestComponent> {
        self.components
            .iter()
            .filter(|c| {
                matches!(
                    c.kind,
                    ManifestComponentKind::Activity | ManifestComponentKind::ActivityAlias
                ) && c.intent_filters.iter().any(|f| {
                    f.actions.iter().any(|a| a.as_ref() == ACTION_MAIN)
                        && f.categories
                            .iter()
                            .any(|cat| cat.as_ref() == CATEGORY_LAUNCHER)
                })
            })
            .collect()
    }

    /// Returns all components whose [`ManifestComponent::effective_exported`] is `true`.
    pub fn exported_components(&self) -> Vec<&ManifestComponent> {
        self.components
            .iter()
            .filter(|c| c.effective_exported)
            .collect()
    }

    /// Returns all `(component, intent_data)` pairs declaring a URI deep link
    /// (where either `scheme` or `host` is present).
    pub fn deep_links(&self) -> Vec<(&ManifestComponent, &IntentData)> {
        let mut out = Vec::new();
        for comp in &self.components {
            for filter in &comp.intent_filters {
                for data in &filter.data {
                    if data.scheme.is_some() || data.host.is_some() {
                        out.push((comp, data));
                    }
                }
            }
        }
        out
    }

    /// Serializes the manifest to a [`JsonValue`].
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("package", JsonValue::str(&self.package)),
            ("version_code", opt_i64_json(self.version_code)),
            ("version_name", opt_str_json(self.version_name.as_deref())),
            ("min_sdk", opt_u32_json(self.min_sdk)),
            ("target_sdk", opt_u32_json(self.target_sdk)),
            ("max_sdk", opt_u32_json(self.max_sdk)),
            (
                "application_name",
                opt_str_json(self.application_name.as_deref()),
            ),
            ("debuggable", JsonValue::Bool(self.debuggable)),
            ("allow_backup", opt_bool_json(self.allow_backup)),
            (
                "uses_cleartext_traffic",
                opt_bool_json(self.uses_cleartext_traffic),
            ),
            (
                "network_security_config",
                self.network_security_config.map_or(JsonValue::Null, |id| {
                    JsonValue::str(&format!("@0x{id:08x}"))
                }),
            ),
            (
                "extract_native_libs",
                opt_bool_json(self.extract_native_libs),
            ),
            (
                "permissions",
                JsonValue::strs(self.permissions.iter().map(Box::as_ref)),
            ),
            (
                "declared_permissions",
                JsonValue::strs(self.declared_permissions.iter().map(Box::as_ref)),
            ),
            (
                "components",
                JsonValue::Array(
                    self.components
                        .iter()
                        .map(ManifestComponent::to_json)
                        .collect(),
                ),
            ),
            (
                "launcher_activities",
                JsonValue::strs(
                    self.launcher_activities()
                        .into_iter()
                        .map(|c| c.name.as_ref()),
                ),
            ),
            (
                "deep_links",
                JsonValue::Array(
                    self.deep_links()
                        .into_iter()
                        .map(|(comp, data)| {
                            JsonValue::object([
                                ("component", JsonValue::str(&comp.name)),
                                ("descriptor", JsonValue::str(&comp.descriptor)),
                                ("data", data.to_json()),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "anomalies",
                JsonValue::strs(self.anomalies.iter().map(Box::as_ref)),
            ),
        ])
    }
}

/// Extracts and parses `AndroidManifest.xml` from a [`dexrs_container::Artifact`].
///
/// Returns `None` if `artifact` is not a ZIP archive or does not contain a
/// top-level `AndroidManifest.xml` entry.
pub fn parse_manifest_from_artifact(
    artifact: &Artifact,
) -> Option<Result<AndroidManifest, AxmlError>> {
    Some(read_manifest(artifact)?.and_then(|data| parse_axml(&data)))
}

/// Reads the bytes of the top-level `AndroidManifest.xml` entry, at most [`MAX_INPUT_BYTES`]
/// of them, the way Android does on the archives packers tamper with: whatever the entry
/// expands by, and stored when it declares a bogus compression method or size.
///
/// Returns `None` if `artifact` is not a ZIP archive or has no such entry.
pub fn read_manifest(artifact: &Artifact) -> Option<Result<Cow<'_, [u8]>, AxmlError>> {
    let fail = |err: dexrs_container::Error| {
        Some(Err(AxmlError::Container(err.to_string().into_boxed_str())))
    };
    let zip = artifact.zip()?;
    let entry = match zip.find(b"AndroidManifest.xml") {
        Ok(entry) => entry?,
        Err(err) => return fail(err),
    };
    // The size cap bounds the read, so a padded manifest may expand by any ratio.
    let limits = ZipLimits::DEFAULT
        .with_max_entry_size(MAX_INPUT_BYTES as u64)
        .with_max_ratio(u64::MAX, u64::MAX);
    match entry.with_limits(limits).read() {
        Ok(data) => Some(Ok(data)),
        Err(err) => {
            match fallback_stored_axml(artifact.bytes(), zip.central_directory().start, &entry) {
                Some(data) => Some(Ok(Cow::Borrowed(data))),
                None => fail(err),
            }
        }
    }
}

/// Bounded fallback for tampered APKs (such as NP-Manager samples) whose `AndroidManifest.xml`
/// entry declares a bogus compression method or compressed size while storing raw uncompressed
/// binary AXML (`RES_XML_TYPE` = `0x03 0x00 0x08 0x00`) immediately after its Local File Header.
fn fallback_stored_axml<'a>(
    bytes: &'a [u8],
    cd_offset: u64,
    entry: &ZipEntry<'a>,
) -> Option<&'a [u8]> {
    const LOCAL_HEADER_SIG: [u8; 4] = [0x50, 0x4B, 0x03, 0x04];
    const LOCAL_HEADER_LEN: usize = 30;
    const AXML_HEADER_PREFIX: [u8; 4] = [0x03, 0x00, 0x08, 0x00];

    let uncompressed = entry.uncompressed_size();
    if !(8..=MAX_INPUT_BYTES as u64).contains(&uncompressed) {
        return None;
    }
    let uncompressed_len = usize::try_from(uncompressed).ok()?;
    let lfh_off = usize::try_from(entry.local_header_offset()).ok()?;
    let lfh_end = lfh_off.checked_add(LOCAL_HEADER_LEN)?;
    let lfh = bytes.get(lfh_off..lfh_end)?;
    if !lfh.starts_with(&LOCAL_HEADER_SIG) {
        return None;
    }
    let name_len = usize::from(u16::from_le_bytes([*lfh.get(26)?, *lfh.get(27)?]));
    let extra_len = usize::from(u16::from_le_bytes([*lfh.get(28)?, *lfh.get(29)?]));
    let data_off = lfh_end.checked_add(name_len)?.checked_add(extra_len)?;
    let data_end = data_off.checked_add(uncompressed_len)?;
    if u64::try_from(data_end).ok()? > cd_offset {
        return None;
    }
    let raw = bytes.get(data_off..data_end)?;
    if raw.len() >= 8 && raw.starts_with(&AXML_HEADER_PREFIX) {
        Some(raw)
    } else {
        None
    }
}

/// Parses a binary Android XML (`AndroidManifest.xml`) byte slice into an [`AndroidManifest`].
pub fn parse_axml(bytes: &[u8]) -> Result<AndroidManifest, AxmlError> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(AxmlError::InputTooLarge {
            len: bytes.len(),
            limit: MAX_INPUT_BYTES,
        });
    }

    let root = read_chunk_header(bytes, 0)?;
    if root.chunk_type != RES_XML_TYPE {
        return Err(AxmlError::InvalidMagic {
            found: root.chunk_type,
        });
    }
    let root_header_size = usize::from(root.header_size);
    let root_size = root.chunk_size as usize;
    if root_header_size < 8 || root_size < root_header_size {
        return Err(AxmlError::InvalidChunkHeader {
            offset: 0,
            chunk_type: root.chunk_type,
            header_size: root.header_size,
            chunk_size: root.chunk_size,
        });
    }
    if root_size > bytes.len() {
        return Err(AxmlError::Truncated {
            offset: 0,
            needed: root_size,
            available: bytes.len(),
        });
    }

    let mut state = ParserState::new();
    if root_size < bytes.len() {
        let trailing = bytes.len() - root_size;
        if bytes
            .get(root_size..)
            .is_some_and(|tail| tail.iter().any(|&b| b != 0))
        {
            state.push_anomaly(format!(
                "ignored {trailing} trailing non-zero bytes after root XML chunk"
            ));
        }
    }

    let mut pos = root_header_size;
    while pos < root_size {
        let remaining = root_size - pos;
        if remaining < 8 {
            state.push_anomaly(format!(
                "truncated tail of {remaining} bytes at offset 0x{pos:x}"
            ));
            break;
        }

        let hdr = read_chunk_header(bytes, pos)?;
        let header_size = usize::from(hdr.header_size);
        let chunk_size = hdr.chunk_size as usize;
        // The platform reads up to the end of the root element: what follows it need not be
        // well-formed.
        let malformed = header_size < 8 || chunk_size < header_size || chunk_size > remaining;
        if malformed && state.stack.is_empty() && state.element_count > 0 {
            state.push_anomaly(format!(
                "ignored {remaining} malformed bytes after the root element at offset 0x{pos:x}"
            ));
            break;
        }
        if header_size < 8 || chunk_size < header_size {
            return Err(AxmlError::InvalidChunkHeader {
                offset: pos,
                chunk_type: hdr.chunk_type,
                header_size: hdr.header_size,
                chunk_size: hdr.chunk_size,
            });
        }
        let Some(chunk_end) = pos.checked_add(chunk_size) else {
            return Err(AxmlError::Truncated {
                offset: pos,
                needed: chunk_size,
                available: remaining,
            });
        };
        if chunk_end > root_size {
            return Err(AxmlError::Truncated {
                offset: pos,
                needed: chunk_size,
                available: remaining,
            });
        }
        let Some(chunk_bytes) = bytes.get(pos..chunk_end) else {
            return Err(AxmlError::Truncated {
                offset: pos,
                needed: chunk_size,
                available: remaining,
            });
        };

        match hdr.chunk_type {
            RES_STRING_POOL_TYPE => {
                if state.seen_string_pool {
                    state.push_anomaly(format!(
                        "ignored duplicate string pool chunk at offset 0x{pos:x}"
                    ));
                } else {
                    state.seen_string_pool = true;
                    state.strings = parse_string_pool(chunk_bytes, header_size, &mut state)?;
                }
            }
            RES_XML_RESOURCE_MAP_TYPE => {
                parse_resource_map(chunk_bytes, header_size, &mut state)?;
            }
            RES_XML_START_NAMESPACE_TYPE | RES_XML_END_NAMESPACE_TYPE => {
                validate_node_payload(pos, header_size, chunk_size, 8)?;
            }
            RES_XML_START_ELEMENT_TYPE => {
                parse_start_element(chunk_bytes, pos, header_size, &mut state)?;
            }
            RES_XML_END_ELEMENT_TYPE => {
                validate_node_payload(pos, header_size, chunk_size, 8)?;
                state.handle_end_element(pos);
            }
            RES_XML_CDATA_TYPE => {
                validate_node_payload(pos, header_size, chunk_size, 12)?;
            }
            other => {
                state.push_anomaly(format!(
                    "skipped unknown chunk type 0x{other:04x} at offset 0x{pos:x}"
                ));
            }
        }

        pos = chunk_end;
    }

    state.finish()
}

/// Returns `true` if `bytes` begins with an Android binary XML (`RES_XML_TYPE`) header.
#[must_use]
pub fn is_axml_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 8
        && read_u16_le(bytes, 0) == Some(RES_XML_TYPE)
        && read_u16_le(bytes, 2).is_some_and(|h| h >= 8)
}

/// Decodes any Android binary XML file (`AndroidManifest.xml`, `res/xml/network_security_config.xml`,
/// `res/xml/file_paths.xml`, layouts, etc.) into readable, indented UTF-8 XML text.
///
/// Enforces the same memory, element, attribute, depth, and cumulative output-size caps as
/// [`parse_axml`].
pub fn decode_axml_to_xml(bytes: &[u8]) -> Result<String, AxmlError> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(AxmlError::InputTooLarge {
            len: bytes.len(),
            limit: MAX_INPUT_BYTES,
        });
    }

    let root = read_chunk_header(bytes, 0)?;
    if root.chunk_type != RES_XML_TYPE {
        return Err(AxmlError::InvalidMagic {
            found: root.chunk_type,
        });
    }
    let root_header_size = usize::from(root.header_size);
    let root_size = root.chunk_size as usize;
    if root_header_size < 8 || root_size < root_header_size {
        return Err(AxmlError::InvalidChunkHeader {
            offset: 0,
            chunk_type: root.chunk_type,
            header_size: root.header_size,
            chunk_size: root.chunk_size,
        });
    }
    if root_size > bytes.len() {
        return Err(AxmlError::Truncated {
            offset: 0,
            needed: root_size,
            available: bytes.len(),
        });
    }

    let mut state = ParserState::new();
    let mut ns_stack: Vec<(String, String)> = Vec::new();
    let mut pending_ns: Vec<(String, String)> = Vec::new();
    let mut open_tags: Vec<String> = Vec::new();
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");

    let mut pos = root_header_size;
    while pos < root_size {
        let remaining = root_size - pos;
        if remaining < 8 {
            break;
        }
        let hdr = read_chunk_header(bytes, pos)?;
        let header_size = usize::from(hdr.header_size);
        let chunk_size = hdr.chunk_size as usize;
        if header_size < 8 || chunk_size < header_size {
            return Err(AxmlError::InvalidChunkHeader {
                offset: pos,
                chunk_type: hdr.chunk_type,
                header_size: hdr.header_size,
                chunk_size: hdr.chunk_size,
            });
        }
        let Some(chunk_end) = pos.checked_add(chunk_size) else {
            return Err(AxmlError::Truncated {
                offset: pos,
                needed: chunk_size,
                available: remaining,
            });
        };
        if chunk_end > root_size {
            return Err(AxmlError::Truncated {
                offset: pos,
                needed: chunk_size,
                available: remaining,
            });
        }
        let Some(chunk_bytes) = bytes.get(pos..chunk_end) else {
            return Err(AxmlError::Truncated {
                offset: pos,
                needed: chunk_size,
                available: remaining,
            });
        };

        match hdr.chunk_type {
            RES_STRING_POOL_TYPE => {
                if !state.seen_string_pool {
                    state.seen_string_pool = true;
                    state.strings = parse_string_pool(chunk_bytes, header_size, &mut state)?;
                }
            }
            RES_XML_RESOURCE_MAP_TYPE => {
                parse_resource_map(chunk_bytes, header_size, &mut state)?;
            }
            RES_XML_START_NAMESPACE_TYPE => {
                validate_node_payload(pos, header_size, chunk_size, 8)?;
                if let (Some(prefix_idx), Some(uri_idx)) = (
                    read_u32_le(chunk_bytes, header_size),
                    read_u32_le(chunk_bytes, header_size + 4),
                ) {
                    let prefix = state.string_at(prefix_idx).unwrap_or("").to_owned();
                    let uri = state.string_at(uri_idx).unwrap_or("").to_owned();
                    if !uri.is_empty() && ns_stack.len() < MAX_DEPTH {
                        ns_stack.push((prefix.clone(), uri.clone()));
                        pending_ns.push((prefix, uri));
                    }
                }
            }
            RES_XML_END_NAMESPACE_TYPE => {
                validate_node_payload(pos, header_size, chunk_size, 8)?;
                let _ = ns_stack.pop();
            }
            RES_XML_START_ELEMENT_TYPE => {
                if state.element_count >= MAX_ELEMENTS {
                    return Err(AxmlError::LimitExceeded {
                        kind: "XML elements",
                        count: state.element_count + 1,
                        limit: MAX_ELEMENTS,
                    });
                }
                if open_tags.len() >= MAX_DEPTH {
                    return Err(AxmlError::LimitExceeded {
                        kind: "XML nesting depth",
                        count: open_tags.len() + 1,
                        limit: MAX_DEPTH,
                    });
                }
                state.element_count += 1;
                validate_node_payload(pos, header_size, chunk_size, 20)?;
                let ns_idx = read_u32_le(chunk_bytes, header_size).unwrap_or(NO_INDEX);
                let name_idx = read_u32_le(chunk_bytes, header_size + 4).unwrap_or(NO_INDEX);
                let attr_start =
                    usize::from(read_u16_le(chunk_bytes, header_size + 8).unwrap_or(20));
                let attr_size =
                    usize::from(read_u16_le(chunk_bytes, header_size + 10).unwrap_or(20));
                let attr_count =
                    usize::from(read_u16_le(chunk_bytes, header_size + 12).unwrap_or(0));
                if attr_count > MAX_ATTRS_PER_ELEM {
                    return Err(AxmlError::LimitExceeded {
                        kind: "attributes on element",
                        count: attr_count,
                        limit: MAX_ATTRS_PER_ELEM,
                    });
                }
                if attr_count > 0 && attr_size < 20 {
                    return Err(AxmlError::InvalidChunkHeader {
                        offset: pos,
                        chunk_type: RES_XML_START_ELEMENT_TYPE,
                        header_size: hdr.header_size,
                        chunk_size: hdr.chunk_size,
                    });
                }

                let tag_name = format_xml_qname(
                    &ns_stack,
                    state.string_at(ns_idx),
                    state.string_at(name_idx).unwrap_or("unknown"),
                );
                let indent = "  ".repeat(open_tags.len());
                let _ = write!(out, "{indent}<{tag_name}");

                for (p, u) in pending_ns.drain(..) {
                    if p.is_empty() {
                        let _ = write!(out, " xmlns=\"");
                    } else {
                        let _ = write!(out, " xmlns:{p}=\"");
                    }
                    push_xml_escaped(&mut out, &u);
                    out.push('"');
                }

                let attrs_base = header_size.saturating_add(attr_start);
                for i in 0..attr_count {
                    let Some(a_off) = attrs_base
                        .checked_add(i.saturating_mul(attr_size))
                        .filter(|&o| o.saturating_add(20) <= chunk_bytes.len())
                    else {
                        return Err(AxmlError::Truncated {
                            offset: pos,
                            needed: attrs_base.saturating_add((i + 1).saturating_mul(attr_size)),
                            available: chunk_bytes.len(),
                        });
                    };
                    let a_ns_idx = read_u32_le(chunk_bytes, a_off).unwrap_or(NO_INDEX);
                    let a_name_idx = read_u32_le(chunk_bytes, a_off + 4).unwrap_or(NO_INDEX);
                    let raw_value = read_u32_le(chunk_bytes, a_off + 8).unwrap_or(NO_INDEX);
                    let data_type = chunk_bytes.get(a_off + 15).copied().unwrap_or(0);
                    let data = read_u32_le(chunk_bytes, a_off + 16).unwrap_or(0);

                    let attr_local = resolve_generic_attr_name(&state, a_name_idx);
                    let attr_qname =
                        format_xml_qname(&ns_stack, state.string_at(a_ns_idx), &attr_local);
                    let decoded = DecodedAttr {
                        known: None,
                        raw_value,
                        data_type,
                        data,
                    };
                    let val = state.attr_as_string(decoded)?.unwrap_or_default();
                    let _ = write!(out, " {attr_qname}=\"");
                    push_xml_escaped(&mut out, &val);
                    out.push('"');
                    if out.len() > MAX_OUTPUT_STR_BYTES {
                        return Err(AxmlError::LimitExceeded {
                            kind: "decoded XML output bytes",
                            count: out.len(),
                            limit: MAX_OUTPUT_STR_BYTES,
                        });
                    }
                }
                out.push_str(">\n");
                open_tags.push(tag_name);
                if out.len() > MAX_OUTPUT_STR_BYTES {
                    return Err(AxmlError::LimitExceeded {
                        kind: "decoded XML output bytes",
                        count: out.len(),
                        limit: MAX_OUTPUT_STR_BYTES,
                    });
                }
            }
            RES_XML_END_ELEMENT_TYPE => {
                validate_node_payload(pos, header_size, chunk_size, 8)?;
                if let Some(tag_name) = open_tags.pop() {
                    let indent = "  ".repeat(open_tags.len());
                    let _ = writeln!(out, "{indent}</{tag_name}>");
                    if out.len() > MAX_OUTPUT_STR_BYTES {
                        return Err(AxmlError::LimitExceeded {
                            kind: "decoded XML output bytes",
                            count: out.len(),
                            limit: MAX_OUTPUT_STR_BYTES,
                        });
                    }
                }
            }
            RES_XML_CDATA_TYPE => {
                validate_node_payload(pos, header_size, chunk_size, 12)?;
                let data_idx = read_u32_le(chunk_bytes, header_size).unwrap_or(NO_INDEX);
                if let Some(text) = state.string_at(data_idx) {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        let indent = "  ".repeat(open_tags.len());
                        out.push_str(&indent);
                        push_xml_escaped(&mut out, trimmed);
                        out.push('\n');
                        if out.len() > MAX_OUTPUT_STR_BYTES {
                            return Err(AxmlError::LimitExceeded {
                                kind: "decoded XML output bytes",
                                count: out.len(),
                                limit: MAX_OUTPUT_STR_BYTES,
                            });
                        }
                    }
                }
            }
            _ => {}
        }

        pos = chunk_end;
    }

    while let Some(tag_name) = open_tags.pop() {
        let indent = "  ".repeat(open_tags.len());
        let _ = writeln!(out, "{indent}</{tag_name}>");
    }

    Ok(out)
}

fn format_xml_qname(ns_stack: &[(String, String)], ns_uri: Option<&str>, local: &str) -> String {
    if let Some(uri) = ns_uri.filter(|u| !u.is_empty()) {
        if let Some((prefix, _)) = ns_stack.iter().rev().find(|(_, u)| u == uri) {
            if !prefix.is_empty() {
                return format!("{prefix}:{local}");
            }
        }
        if uri == ANDROID_NAMESPACE_URI {
            return format!("android:{local}");
        }
    }
    local.to_owned()
}

fn resolve_generic_attr_name(state: &ParserState, name_idx: u32) -> String {
    if name_idx != NO_INDEX {
        if let Some(&res_id) = state.resource_map.get(name_idx as usize) {
            if let Some(known) = KnownAttr::from_res_id(res_id) {
                return known.canonical_name().to_owned();
            }
            if let Some(raw) = state.string_at(name_idx).filter(|s| !s.is_empty()) {
                return raw.to_owned();
            }
            if res_id != 0 {
                return format!("attr_0x{res_id:08x}");
            }
        }
    }
    state
        .string_at(name_idx)
        .filter(|s| !s.is_empty())
        .unwrap_or("attr")
        .to_owned()
}

fn push_xml_escaped(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
}

// ---------------------------------------------------------------------------
// Internal parser state & chunk decoders
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct ChunkHeader {
    chunk_type: u16,
    header_size: u16,
    chunk_size: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KnownAttr {
    Package,
    Label,
    Icon,
    Name,
    Permission,
    Debuggable,
    Exported,
    Process,
    Authorities,
    MimeType,
    Scheme,
    Host,
    Port,
    Path,
    PathPrefix,
    PathPattern,
    MinSdkVersion,
    VersionCode,
    VersionCodeMajor,
    VersionName,
    TargetSdkVersion,
    MaxSdkVersion,
    AllowBackup,
    UsesCleartextTraffic,
    NetworkSecurityConfig,
    ExtractNativeLibs,
    Enabled,
    Value,
    Resource,
}

impl KnownAttr {
    const fn from_res_id(id: u32) -> Option<Self> {
        match id {
            ATTR_LABEL => Some(Self::Label),
            ATTR_ICON => Some(Self::Icon),
            ATTR_NAME => Some(Self::Name),
            ATTR_PERMISSION => Some(Self::Permission),
            ATTR_DEBUGGABLE => Some(Self::Debuggable),
            ATTR_EXPORTED => Some(Self::Exported),
            ATTR_ENABLED => Some(Self::Enabled),
            ATTR_PROCESS => Some(Self::Process),
            ATTR_AUTHORITIES => Some(Self::Authorities),
            ATTR_VALUE => Some(Self::Value),
            ATTR_RESOURCE => Some(Self::Resource),
            ATTR_MIME_TYPE => Some(Self::MimeType),
            ATTR_SCHEME => Some(Self::Scheme),
            ATTR_HOST => Some(Self::Host),
            ATTR_PORT => Some(Self::Port),
            ATTR_PATH => Some(Self::Path),
            ATTR_PATH_PREFIX => Some(Self::PathPrefix),
            ATTR_PATH_PATTERN => Some(Self::PathPattern),
            ATTR_MIN_SDK_VERSION => Some(Self::MinSdkVersion),
            ATTR_VERSION_CODE => Some(Self::VersionCode),
            ATTR_VERSION_CODE_MAJOR => Some(Self::VersionCodeMajor),
            ATTR_VERSION_NAME => Some(Self::VersionName),
            ATTR_TARGET_SDK_VERSION => Some(Self::TargetSdkVersion),
            ATTR_MAX_SDK_VERSION => Some(Self::MaxSdkVersion),
            ATTR_ALLOW_BACKUP => Some(Self::AllowBackup),
            ATTR_USES_CLEARTEXT_TRAFFIC => Some(Self::UsesCleartextTraffic),
            ATTR_NETWORK_SECURITY_CONFIG => Some(Self::NetworkSecurityConfig),
            ATTR_EXTRACT_NATIVE_LIBS => Some(Self::ExtractNativeLibs),
            _ => None,
        }
    }

    const fn canonical_name(self) -> &'static str {
        match self {
            Self::Package => "package",
            Self::Label => "label",
            Self::Icon => "icon",
            Self::Name => "name",
            Self::Permission => "permission",
            Self::Debuggable => "debuggable",
            Self::Exported => "exported",
            Self::Enabled => "enabled",
            Self::Process => "process",
            Self::Authorities => "authorities",
            Self::Value => "value",
            Self::Resource => "resource",
            Self::MimeType => "mimeType",
            Self::Scheme => "scheme",
            Self::Host => "host",
            Self::Port => "port",
            Self::Path => "path",
            Self::PathPrefix => "pathPrefix",
            Self::PathPattern => "pathPattern",
            Self::MinSdkVersion => "minSdkVersion",
            Self::VersionCode => "versionCode",
            Self::VersionCodeMajor => "versionCodeMajor",
            Self::VersionName => "versionName",
            Self::TargetSdkVersion => "targetSdkVersion",
            Self::MaxSdkVersion => "maxSdkVersion",
            Self::AllowBackup => "allowBackup",
            Self::UsesCleartextTraffic => "usesCleartextTraffic",
            Self::NetworkSecurityConfig => "networkSecurityConfig",
            Self::ExtractNativeLibs => "extractNativeLibs",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "package" => Some(Self::Package),
            "label" => Some(Self::Label),
            "icon" => Some(Self::Icon),
            "name" => Some(Self::Name),
            "permission" => Some(Self::Permission),
            "debuggable" => Some(Self::Debuggable),
            "exported" => Some(Self::Exported),
            "enabled" => Some(Self::Enabled),
            "process" => Some(Self::Process),
            "authorities" => Some(Self::Authorities),
            "value" => Some(Self::Value),
            "resource" => Some(Self::Resource),
            "mimeType" => Some(Self::MimeType),
            "scheme" => Some(Self::Scheme),
            "host" => Some(Self::Host),
            "port" => Some(Self::Port),
            "path" => Some(Self::Path),
            "pathPrefix" => Some(Self::PathPrefix),
            "pathPattern" => Some(Self::PathPattern),
            "minSdkVersion" => Some(Self::MinSdkVersion),
            "versionCode" => Some(Self::VersionCode),
            "versionCodeMajor" => Some(Self::VersionCodeMajor),
            "versionName" => Some(Self::VersionName),
            "targetSdkVersion" => Some(Self::TargetSdkVersion),
            "maxSdkVersion" => Some(Self::MaxSdkVersion),
            "allowBackup" => Some(Self::AllowBackup),
            "usesCleartextTraffic" => Some(Self::UsesCleartextTraffic),
            "networkSecurityConfig" => Some(Self::NetworkSecurityConfig),
            "extractNativeLibs" => Some(Self::ExtractNativeLibs),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct DecodedAttr {
    known: Option<KnownAttr>,
    raw_value: u32,
    data_type: u8,
    data: u32,
}

struct ComponentBuilder {
    kind: ManifestComponentKind,
    raw_name: Box<str>,
    exported: Option<bool>,
    enabled: EvalMetaValue,
    permission: Option<Box<str>>,
    process: Option<Box<str>>,
    authorities: Option<Box<str>>,
    intent_filters: Vec<IntentFilter>,
    meta_data: Vec<(String, EvalMetaValue)>,
}

enum ElementFrame {
    Manifest,
    Application,
    Component(ComponentBuilder),
    IntentFilter(IntentFilter),
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParentKind {
    Root,
    Manifest,
    Application,
    Component,
    IntentFilter,
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TagKind {
    Manifest,
    UsesSdk,
    UsesPermission,
    Permission,
    Application,
    Activity,
    ActivityAlias,
    Service,
    Receiver,
    Provider,
    IntentFilter,
    Action,
    Category,
    Data,
    MetaData,
    Other,
}

impl TagKind {
    fn from_str(tag: &str) -> Self {
        match tag {
            "manifest" => Self::Manifest,
            "uses-sdk" => Self::UsesSdk,
            "uses-permission" | "uses-permission-sdk-23" => Self::UsesPermission,
            "permission" => Self::Permission,
            "application" => Self::Application,
            "activity" => Self::Activity,
            "activity-alias" => Self::ActivityAlias,
            "service" => Self::Service,
            "receiver" => Self::Receiver,
            "provider" => Self::Provider,
            "intent-filter" => Self::IntentFilter,
            "action" => Self::Action,
            "category" => Self::Category,
            "data" => Self::Data,
            "meta-data" => Self::MetaData,
            _ => Self::Other,
        }
    }
}

struct ParserState {
    seen_string_pool: bool,
    strings: Vec<Arc<str>>,
    output_str_bytes: usize,
    resource_map: Vec<u32>,
    stack: Vec<ElementFrame>,
    element_count: usize,
    seen_manifest: bool,
    package: Box<str>,
    version_code_minor: Option<i32>,
    version_code_major: Option<i32>,
    version_name: Option<Box<str>>,
    min_sdk: Option<u32>,
    target_sdk: Option<u32>,
    max_sdk: Option<u32>,
    application_raw_name: Option<Box<str>>,
    icon: Option<u32>,
    debuggable: bool,
    allow_backup: Option<bool>,
    uses_cleartext_traffic: Option<bool>,
    network_security_config: Option<u32>,
    extract_native_libs: Option<bool>,
    permissions: Vec<Box<str>>,
    declared_permissions: Vec<Box<str>>,
    components: Vec<ComponentBuilder>,
    meta_data: Vec<(String, EvalMetaValue)>,
    anomalies: Vec<Box<str>>,
    noted_stripped_attr: bool,
    noted_lossy_string: bool,
}

impl ParserState {
    fn new() -> Self {
        Self {
            seen_string_pool: false,
            strings: Vec::new(),
            output_str_bytes: 0,
            resource_map: Vec::new(),
            stack: Vec::new(),
            element_count: 0,
            seen_manifest: false,
            package: Box::from(""),
            version_code_minor: None,
            version_code_major: None,
            version_name: None,
            min_sdk: None,
            target_sdk: None,
            max_sdk: None,
            application_raw_name: None,
            icon: None,
            debuggable: false,
            allow_backup: None,
            uses_cleartext_traffic: None,
            network_security_config: None,
            extract_native_libs: None,
            permissions: Vec::new(),
            declared_permissions: Vec::new(),
            components: Vec::new(),
            meta_data: Vec::new(),
            anomalies: Vec::new(),
            noted_stripped_attr: false,
            noted_lossy_string: false,
        }
    }

    fn push_anomaly(&mut self, msg: impl Into<Box<str>>) {
        if self.anomalies.len() < MAX_ANOMALIES {
            self.anomalies.push(msg.into());
        }
    }

    fn string_at(&self, idx: u32) -> Option<&str> {
        if idx == NO_INDEX {
            return None;
        }
        self.strings.get(idx as usize).map(Arc::as_ref)
    }

    fn charge_output_bytes(&mut self, bytes: usize) -> Result<(), AxmlError> {
        let next = self.output_str_bytes.saturating_add(bytes);
        if next > MAX_OUTPUT_STR_BYTES {
            return Err(AxmlError::LimitExceeded {
                kind: "decoded manifest output bytes",
                count: next,
                limit: MAX_OUTPUT_STR_BYTES,
            });
        }
        self.output_str_bytes = next;
        Ok(())
    }

    fn attr_as_string(&mut self, attr: DecodedAttr) -> Result<Option<String>, AxmlError> {
        let val = match attr.data_type {
            TYPE_STRING => {
                let s = self
                    .string_at(attr.data)
                    .or_else(|| self.string_at(attr.raw_value));
                let Some(s) = s else {
                    return Ok(None);
                };
                let len = s.len();
                self.charge_output_bytes(len)?;
                return Ok(Some(
                    self.string_at(attr.data)
                        .or_else(|| self.string_at(attr.raw_value))
                        .unwrap_or("")
                        .to_owned(),
                ));
            }
            TYPE_REFERENCE => Some(format!("@0x{:08x}", attr.data)),
            TYPE_ATTRIBUTE => Some(format!("?0x{:08x}", attr.data)),
            TYPE_INT_DEC => Some((attr.data as i32).to_string()),
            TYPE_INT_HEX => Some(format!("0x{:x}", attr.data)),
            TYPE_INT_BOOLEAN => Some(if attr.data != 0 {
                "true".to_owned()
            } else {
                "false".to_owned()
            }),
            TYPE_FLOAT => Some(f32::from_bits(attr.data).to_string()),
            _ => {
                let Some(len) = self.string_at(attr.raw_value).map(str::len) else {
                    return Ok(None);
                };
                self.charge_output_bytes(len)?;
                return Ok(self.string_at(attr.raw_value).map(str::to_owned));
            }
        };
        if let Some(ref s) = val {
            self.charge_output_bytes(s.len())?;
        }
        Ok(val)
    }

    fn attr_as_bool(&self, attr: DecodedAttr) -> Option<bool> {
        match attr.data_type {
            TYPE_INT_BOOLEAN | TYPE_INT_DEC | TYPE_INT_HEX => Some(attr.data != 0),
            TYPE_STRING => {
                let raw = self
                    .string_at(attr.data)
                    .or_else(|| self.string_at(attr.raw_value))?;
                if raw.eq_ignore_ascii_case("true") {
                    Some(true)
                } else if raw.eq_ignore_ascii_case("false") {
                    Some(false)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn attr_as_i32(&self, attr: DecodedAttr) -> Option<i32> {
        match attr.data_type {
            TYPE_INT_DEC | TYPE_INT_HEX => Some(attr.data as i32),
            TYPE_STRING => {
                let raw = self
                    .string_at(attr.data)
                    .or_else(|| self.string_at(attr.raw_value))?
                    .trim();
                if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
                    u32::from_str_radix(hex, 16).ok().map(|v| v as i32)
                } else {
                    raw.parse::<i32>().ok()
                }
            }
            _ => None,
        }
    }

    fn attr_as_u32(&self, attr: DecodedAttr) -> Option<u32> {
        match attr.data_type {
            TYPE_INT_DEC | TYPE_INT_HEX => Some(attr.data),
            TYPE_STRING => {
                let raw = self
                    .string_at(attr.data)
                    .or_else(|| self.string_at(attr.raw_value))?
                    .trim();
                if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    raw.parse::<u32>().ok()
                }
            }
            _ => None,
        }
    }

    const fn attr_as_res_id(attr: DecodedAttr) -> Option<u32> {
        match attr.data_type {
            TYPE_REFERENCE => Some(attr.data),
            TYPE_INT_HEX | TYPE_INT_DEC if attr.data != 0 => Some(attr.data),
            _ => None,
        }
    }

    fn handle_end_element(&mut self, offset: usize) {
        let Some(frame) = self.stack.pop() else {
            self.push_anomaly(format!(
                "unexpected end element at offset 0x{offset:x} with empty element stack"
            ));
            return;
        };
        self.finalize_frame(frame);
    }

    fn finalize_frame(&mut self, frame: ElementFrame) {
        match frame {
            ElementFrame::IntentFilter(filter) => {
                if let Some(ElementFrame::Component(comp)) = self.stack.last_mut() {
                    comp.intent_filters.push(filter);
                }
            }
            ElementFrame::Component(comp) => {
                self.components.push(comp);
            }
            ElementFrame::Manifest | ElementFrame::Application | ElementFrame::Other => {}
        }
    }

    fn finish(mut self) -> Result<AndroidManifest, AxmlError> {
        if !self.stack.is_empty() {
            let unclosed = self.stack.len();
            self.push_anomaly(format!(
                "unclosed XML elements at EOF ({unclosed} remaining)"
            ));
            while let Some(frame) = self.stack.pop() {
                self.finalize_frame(frame);
            }
        }

        if !self.seen_manifest {
            return Err(AxmlError::MissingManifestRoot);
        }

        let version_code = match (self.version_code_major, self.version_code_minor) {
            (Some(major), Some(minor)) => Some((i64::from(major) << 32) | i64::from(minor as u32)),
            (Some(major), None) => Some(i64::from(major) << 32),
            (None, Some(minor)) => Some(i64::from(minor as u32)),
            (None, None) => None,
        };

        let application_name = self
            .application_raw_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|raw| resolve_class_name(&self.package, raw).into_boxed_str());

        let effective_min = self.min_sdk.unwrap_or(1);
        let effective_target = self.target_sdk.unwrap_or(effective_min);
        let provider_default_exported = effective_min < 17 && effective_target < 17;
        let requires_explicit_exported = self.target_sdk.is_some_and(|sdk| sdk >= 31);

        let mut missing_exported_anomalies: Vec<String> = Vec::new();
        let components = std::mem::take(&mut self.components)
            .into_iter()
            .map(|comp| {
                let resolved = resolve_class_name(&self.package, &comp.raw_name);
                let descriptor = class_name_to_descriptor(&resolved);
                let effective_exported = match comp.kind {
                    ManifestComponentKind::Provider => {
                        comp.exported.unwrap_or(provider_default_exported)
                    }
                    ManifestComponentKind::Activity
                    | ManifestComponentKind::ActivityAlias
                    | ManifestComponentKind::Service
                    | ManifestComponentKind::Receiver => {
                        if requires_explicit_exported
                            && comp.exported.is_none()
                            && !comp.intent_filters.is_empty()
                        {
                            missing_exported_anomalies.push(format!(
                                "component `{resolved}` has intent-filter without explicit android:exported under targetSdk >= 31"
                            ));
                        }
                        comp.exported.unwrap_or(!comp.intent_filters.is_empty())
                    }
                };
                ManifestComponent {
                    kind: comp.kind,
                    name: resolved.into_boxed_str(),
                    raw_name: comp.raw_name,
                    descriptor,
                    exported: comp.exported,
                    enabled: comp.enabled,
                    effective_exported,
                    permission: comp.permission,
                    process: comp.process,
                    authorities: comp.authorities,
                    intent_filters: comp.intent_filters,
                    meta_data: comp.meta_data,
                }
            })
            .collect();
        for msg in missing_exported_anomalies {
            self.push_anomaly(msg);
        }

        Ok(AndroidManifest {
            package: self.package,
            version_code,
            version_name: self.version_name,
            min_sdk: self.min_sdk,
            target_sdk: self.target_sdk,
            max_sdk: self.max_sdk,
            application_name,
            icon: self.icon,
            debuggable: self.debuggable,
            allow_backup: self.allow_backup,
            uses_cleartext_traffic: self.uses_cleartext_traffic,
            network_security_config: self.network_security_config,
            extract_native_libs: self.extract_native_libs,
            permissions: self.permissions,
            declared_permissions: self.declared_permissions,
            components,
            meta_data: self.meta_data,
            anomalies: self.anomalies,
        })
    }
}

fn validate_node_payload(
    offset: usize,
    header_size: usize,
    chunk_size: usize,
    min_payload: usize,
) -> Result<(), AxmlError> {
    if header_size < 16 {
        return Err(AxmlError::InvalidElement {
            offset,
            reason: "XML node header_size is smaller than 16 bytes",
        });
    }
    let Some(min_total) = header_size.checked_add(min_payload) else {
        return Err(AxmlError::InvalidElement {
            offset,
            reason: "XML node size overflow",
        });
    };
    if chunk_size < min_total {
        return Err(AxmlError::InvalidElement {
            offset,
            reason: "XML node chunk smaller than required payload",
        });
    }
    Ok(())
}

fn parse_string_pool(
    chunk: &[u8],
    header_size: usize,
    state: &mut ParserState,
) -> Result<Vec<Arc<str>>, AxmlError> {
    if header_size < 28 || chunk.len() < header_size {
        return Err(AxmlError::InvalidStringPool {
            reason: "header_size is smaller than 28 bytes",
        });
    }

    let string_count = read_u32_le(chunk, 8).ok_or(AxmlError::InvalidStringPool {
        reason: "truncated string_count",
    })? as usize;
    let _style_count = read_u32_le(chunk, 12).ok_or(AxmlError::InvalidStringPool {
        reason: "truncated style_count",
    })?;
    let flags = read_u32_le(chunk, 16).ok_or(AxmlError::InvalidStringPool {
        reason: "truncated flags",
    })?;
    let strings_start = read_u32_le(chunk, 20).ok_or(AxmlError::InvalidStringPool {
        reason: "truncated strings_start",
    })? as usize;
    // `styles_start` at offset 24..28 is intentionally ignored (style pool is tolerated/skipped).

    if string_count > MAX_STRINGS {
        return Err(AxmlError::LimitExceeded {
            kind: "string pool",
            count: string_count,
            limit: MAX_STRINGS,
        });
    }

    let Some(offsets_bytes) = string_count.checked_mul(4) else {
        return Err(AxmlError::InvalidStringPool {
            reason: "string offset table size overflow",
        });
    };
    let Some(offsets_end) = header_size.checked_add(offsets_bytes) else {
        return Err(AxmlError::InvalidStringPool {
            reason: "string offset table end overflow",
        });
    };
    if offsets_end > chunk.len() {
        return Err(AxmlError::InvalidStringPool {
            reason: "string offset table extends past chunk",
        });
    }

    if string_count == 0 {
        return Ok(Vec::new());
    }
    if strings_start >= chunk.len() {
        return Err(AxmlError::InvalidStringPool {
            reason: "strings_start out of bounds",
        });
    }

    let is_utf8 = (flags & STRING_POOL_UTF8_FLAG) != 0;
    let mut strings: Vec<Arc<str>> = Vec::with_capacity(string_count.min(4096));
    let mut decoded_cache: HashMap<usize, Arc<str>> = HashMap::new();
    let mut decoded_bytes: usize = 0;

    for i in 0..string_count {
        let entry_off_pos = header_size + i * 4;
        let rel_offset = read_u32_le(chunk, entry_off_pos).ok_or(AxmlError::InvalidStringPool {
            reason: "truncated string offset entry",
        })? as usize;
        let Some(str_pos) = strings_start.checked_add(rel_offset) else {
            return Err(AxmlError::InvalidStringPool {
                reason: "string data offset overflow",
            });
        };
        if str_pos >= chunk.len() {
            return Err(AxmlError::InvalidStringPool {
                reason: "string data offset out of bounds",
            });
        }

        if let Some(cached) = decoded_cache.get(&str_pos) {
            strings.push(Arc::clone(cached));
            continue;
        }

        let (decoded, lossy) = if is_utf8 {
            decode_pool_utf8(chunk, str_pos)?
        } else {
            decode_pool_utf16(chunk, str_pos)?
        };
        decoded_bytes = decoded_bytes.saturating_add(decoded.len());
        if decoded_bytes > MAX_DECODED_POOL_BYTES {
            return Err(AxmlError::LimitExceeded {
                kind: "decoded string pool bytes",
                count: decoded_bytes,
                limit: MAX_DECODED_POOL_BYTES,
            });
        }
        if lossy && !state.noted_lossy_string {
            state.noted_lossy_string = true;
            state.push_anomaly(
                "string pool contained unpaired surrogate or invalid sequence decoded lossily",
            );
        }
        let shared: Arc<str> = Arc::from(decoded);
        decoded_cache.insert(str_pos, Arc::clone(&shared));
        strings.push(shared);
    }

    Ok(strings)
}

fn decode_pool_utf16(chunk: &[u8], start: usize) -> Result<(String, bool), AxmlError> {
    let mut pos = start;
    let first = read_u16_le(chunk, pos).ok_or(AxmlError::InvalidStringPool {
        reason: "truncated UTF-16 string length",
    })?;
    pos += 2;
    let char_len = if (first & 0x8000) != 0 {
        let second = read_u16_le(chunk, pos).ok_or(AxmlError::InvalidStringPool {
            reason: "truncated extended UTF-16 string length",
        })?;
        pos += 2;
        (usize::from(first & 0x7FFF) << 16) | usize::from(second)
    } else {
        usize::from(first)
    };

    let Some(byte_len) = char_len.checked_mul(2) else {
        return Err(AxmlError::InvalidStringPool {
            reason: "UTF-16 string byte length overflow",
        });
    };
    let Some(end) = pos.checked_add(byte_len) else {
        return Err(AxmlError::InvalidStringPool {
            reason: "UTF-16 string end overflow",
        });
    };
    let Some(raw) = chunk.get(pos..end) else {
        return Err(AxmlError::InvalidStringPool {
            reason: "UTF-16 string extends past string pool chunk",
        });
    };

    let mut out = String::with_capacity(char_len);
    let mut lossy = false;
    let units = raw.chunks_exact(2).filter_map(|pair| {
        let arr: [u8; 2] = pair.try_into().ok()?;
        Some(u16::from_le_bytes(arr))
    });
    for decoded in char::decode_utf16(units) {
        if let Ok(ch) = decoded {
            out.push(ch);
        } else {
            out.push(char::REPLACEMENT_CHARACTER);
            lossy = true;
        }
    }
    Ok((out, lossy))
}

fn read_utf8_len(chunk: &[u8], pos: &mut usize) -> Result<usize, AxmlError> {
    let first = *chunk.get(*pos).ok_or(AxmlError::InvalidStringPool {
        reason: "truncated UTF-8 string length",
    })?;
    *pos += 1;
    if (first & 0x80) != 0 {
        let second = *chunk.get(*pos).ok_or(AxmlError::InvalidStringPool {
            reason: "truncated extended UTF-8 string length",
        })?;
        *pos += 1;
        Ok((usize::from(first & 0x7F) << 8) | usize::from(second))
    } else {
        Ok(usize::from(first))
    }
}

fn decode_pool_utf8(chunk: &[u8], start: usize) -> Result<(String, bool), AxmlError> {
    let mut pos = start;
    let _utf16_len = read_utf8_len(chunk, &mut pos)?;
    let byte_len = read_utf8_len(chunk, &mut pos)?;

    let Some(end) = pos.checked_add(byte_len) else {
        return Err(AxmlError::InvalidStringPool {
            reason: "UTF-8 string end overflow",
        });
    };
    let Some(raw) = chunk.get(pos..end) else {
        return Err(AxmlError::InvalidStringPool {
            reason: "UTF-8 string extends past string pool chunk",
        });
    };

    if let Ok(valid) = std::str::from_utf8(raw) {
        return Ok((valid.to_owned(), false));
    }

    Ok(decode_mutf8_lossy(raw))
}

/// Decodes Android Modified UTF-8 (MUTF-8 / CESU-8) and standard UTF-8 lossily.
///
/// Handles MUTF-8 2-byte NUL (`0xC0 0x80`), valid 4-byte UTF-8, valid CESU-8
/// surrogate pairs (6 bytes -> single Unicode scalar), and replaces unpaired
/// surrogates or malformed byte sequences with `U+FFFD`.
fn decode_mutf8_lossy(raw: &[u8]) -> (String, bool) {
    let mut out = String::with_capacity(raw.len());
    let mut lossy = false;
    let mut i = 0;

    while let Some(&b0) = raw.get(i) {
        if b0 < 0x80 {
            out.push(char::from(b0));
            i += 1;
            continue;
        }

        // MUTF-8 encoded NUL: 0xC0 0x80.
        if b0 == 0xC0 && raw.get(i + 1) == Some(&0x80) {
            out.push('\0');
            i += 2;
            continue;
        }

        // 2-byte UTF-8 sequence.
        if (0xC2..=0xDF).contains(&b0) {
            if let Some(&b1) = raw.get(i + 1) {
                if (b1 & 0xC0) == 0x80 {
                    let cp = (u32::from(b0 & 0x1F) << 6) | u32::from(b1 & 0x3F);
                    if let Some(ch) = char::from_u32(cp) {
                        out.push(ch);
                        i += 2;
                        continue;
                    }
                }
            }
            out.push(char::REPLACEMENT_CHARACTER);
            lossy = true;
            i += 1;
            continue;
        }

        // 3-byte sequence (BMP or CESU-8 surrogate).
        if (0xE0..=0xEF).contains(&b0) {
            if let Some((cp, consumed)) = decode_utf8_3byte(raw, i) {
                if (0xD800..=0xDBFF).contains(&cp) {
                    // High surrogate: check if immediately followed by a low surrogate.
                    if let Some((lo, lo_consumed)) = decode_utf8_3byte(raw, i + consumed) {
                        if (0xDC00..=0xDFFF).contains(&lo) {
                            let scalar = 0x0001_0000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                            if let Some(ch) = char::from_u32(scalar) {
                                out.push(ch);
                                i += consumed + lo_consumed;
                                continue;
                            }
                        }
                    }
                    // Unpaired high surrogate.
                    out.push(char::REPLACEMENT_CHARACTER);
                    lossy = true;
                    i += consumed;
                    continue;
                }
                if (0xDC00..=0xDFFF).contains(&cp) {
                    // Unpaired low surrogate.
                    out.push(char::REPLACEMENT_CHARACTER);
                    lossy = true;
                    i += consumed;
                    continue;
                }
                if cp >= 0x0800 {
                    if let Some(ch) = char::from_u32(cp) {
                        out.push(ch);
                        i += consumed;
                        continue;
                    }
                }
            }
            out.push(char::REPLACEMENT_CHARACTER);
            lossy = true;
            i += 1;
            continue;
        }

        // 4-byte standard UTF-8 sequence.
        if (0xF0..=0xF4).contains(&b0) {
            if let (Some(&b1), Some(&b2), Some(&b3)) =
                (raw.get(i + 1), raw.get(i + 2), raw.get(i + 3))
            {
                if (b1 & 0xC0) == 0x80 && (b2 & 0xC0) == 0x80 && (b3 & 0xC0) == 0x80 {
                    let cp = (u32::from(b0 & 0x07) << 18)
                        | (u32::from(b1 & 0x3F) << 12)
                        | (u32::from(b2 & 0x3F) << 6)
                        | u32::from(b3 & 0x3F);
                    if (0x0001_0000..=0x0010_FFFF).contains(&cp) {
                        if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                            i += 4;
                            continue;
                        }
                    }
                }
            }
            out.push(char::REPLACEMENT_CHARACTER);
            lossy = true;
            i += 1;
            continue;
        }

        out.push(char::REPLACEMENT_CHARACTER);
        lossy = true;
        i += 1;
    }

    (out, lossy)
}

fn decode_utf8_3byte(raw: &[u8], i: usize) -> Option<(u32, usize)> {
    let b0 = *raw.get(i)?;
    if !(0xE0..=0xEF).contains(&b0) {
        return None;
    }
    let b1 = *raw.get(i + 1)?;
    let b2 = *raw.get(i + 2)?;
    if (b1 & 0xC0) != 0x80 || (b2 & 0xC0) != 0x80 {
        return None;
    }
    let cp = (u32::from(b0 & 0x0F) << 12) | (u32::from(b1 & 0x3F) << 6) | u32::from(b2 & 0x3F);
    Some((cp, 3))
}

fn parse_resource_map(
    chunk: &[u8],
    header_size: usize,
    state: &mut ParserState,
) -> Result<(), AxmlError> {
    let body_len = chunk.len().saturating_sub(header_size);
    if body_len % 4 != 0 {
        state.push_anomaly("resource map chunk payload length is not a multiple of 4");
    }
    let count = body_len / 4;
    if count > MAX_STRINGS {
        return Err(AxmlError::LimitExceeded {
            kind: "resource map",
            count,
            limit: MAX_STRINGS,
        });
    }

    let mut ids = Vec::with_capacity(count);
    for i in 0..count {
        if let Some(id) = read_u32_le(chunk, header_size + i * 4) {
            ids.push(id);
        }
    }
    state.resource_map = ids;
    Ok(())
}

fn parse_start_element(
    chunk: &[u8],
    offset: usize,
    header_size: usize,
    state: &mut ParserState,
) -> Result<(), AxmlError> {
    validate_node_payload(offset, header_size, chunk.len(), 20)?;

    state.element_count = state.element_count.saturating_add(1);
    if state.element_count > MAX_ELEMENTS {
        return Err(AxmlError::LimitExceeded {
            kind: "XML element",
            count: state.element_count,
            limit: MAX_ELEMENTS,
        });
    }
    if state.stack.len() >= MAX_DEPTH {
        return Err(AxmlError::MaxDepthExceeded { limit: MAX_DEPTH });
    }

    let ext = header_size;
    let _elem_ns = read_u32_le(chunk, ext).ok_or(AxmlError::InvalidElement {
        offset,
        reason: "truncated element namespace",
    })?;
    let elem_name_idx = read_u32_le(chunk, ext + 4).ok_or(AxmlError::InvalidElement {
        offset,
        reason: "truncated element name",
    })?;
    let attr_start = usize::from(
        read_u16_le(chunk, ext + 8).ok_or(AxmlError::InvalidElement {
            offset,
            reason: "truncated attribute_start",
        })?,
    );
    let attr_size = usize::from(
        read_u16_le(chunk, ext + 10).ok_or(AxmlError::InvalidElement {
            offset,
            reason: "truncated attribute_size",
        })?,
    );
    let attr_count = usize::from(read_u16_le(chunk, ext + 12).ok_or(
        AxmlError::InvalidElement {
            offset,
            reason: "truncated attribute_count",
        },
    )?);

    if attr_count > MAX_ATTRS_PER_ELEM {
        return Err(AxmlError::LimitExceeded {
            kind: "element attribute",
            count: attr_count,
            limit: MAX_ATTRS_PER_ELEM,
        });
    }

    let mut attrs = Vec::with_capacity(attr_count);
    if attr_count > 0 {
        if attr_size < 20 || attr_start < 20 {
            return Err(AxmlError::InvalidElement {
                offset,
                reason: "invalid attribute_start or attribute_size",
            });
        }
        let Some(attrs_base) = ext.checked_add(attr_start) else {
            return Err(AxmlError::InvalidElement {
                offset,
                reason: "attribute table offset overflow",
            });
        };
        let Some(attrs_len) = attr_count.checked_mul(attr_size) else {
            return Err(AxmlError::InvalidElement {
                offset,
                reason: "attribute table size overflow",
            });
        };
        let Some(attrs_end) = attrs_base.checked_add(attrs_len) else {
            return Err(AxmlError::InvalidElement {
                offset,
                reason: "attribute table end overflow",
            });
        };
        if attrs_end > chunk.len() {
            return Err(AxmlError::InvalidElement {
                offset,
                reason: "attribute table extends past element chunk",
            });
        }

        for i in 0..attr_count {
            let a_pos = attrs_base + i * attr_size;
            let ns_idx = read_u32_le(chunk, a_pos).ok_or(AxmlError::InvalidElement {
                offset,
                reason: "truncated attribute namespace",
            })?;
            let name_idx = read_u32_le(chunk, a_pos + 4).ok_or(AxmlError::InvalidElement {
                offset,
                reason: "truncated attribute name",
            })?;
            let raw_value = read_u32_le(chunk, a_pos + 8).ok_or(AxmlError::InvalidElement {
                offset,
                reason: "truncated attribute raw_value",
            })?;
            let data_type = *chunk.get(a_pos + 15).ok_or(AxmlError::InvalidElement {
                offset,
                reason: "truncated attribute data_type",
            })?;
            let data = read_u32_le(chunk, a_pos + 16).ok_or(AxmlError::InvalidElement {
                offset,
                reason: "truncated attribute data",
            })?;

            let known = identify_attr(state, ns_idx, name_idx);
            attrs.push(DecodedAttr {
                known,
                raw_value,
                data_type,
                data,
            });
        }
    }

    let parent_kind = match state.stack.last() {
        None => ParentKind::Root,
        Some(ElementFrame::Manifest) => ParentKind::Manifest,
        Some(ElementFrame::Application) => ParentKind::Application,
        Some(ElementFrame::Component(_)) => ParentKind::Component,
        Some(ElementFrame::IntentFilter(_)) => ParentKind::IntentFilter,
        Some(ElementFrame::Other) => ParentKind::Other,
    };
    let tag_kind = TagKind::from_str(state.string_at(elem_name_idx).unwrap_or(""));

    let frame = match parent_kind {
        ParentKind::Root => {
            if tag_kind == TagKind::Manifest {
                state.seen_manifest = true;
                for &attr in &attrs {
                    match attr.known {
                        Some(KnownAttr::Package) => {
                            if let Some(pkg) = state.attr_as_string(attr)? {
                                state.package = pkg.into_boxed_str();
                            }
                        }
                        Some(KnownAttr::VersionCode) => {
                            state.version_code_minor = state.attr_as_i32(attr);
                        }
                        Some(KnownAttr::VersionCodeMajor) => {
                            state.version_code_major = state.attr_as_i32(attr);
                        }
                        Some(KnownAttr::VersionName) => {
                            state.version_name =
                                state.attr_as_string(attr)?.map(String::into_boxed_str);
                        }
                        _ => {}
                    }
                }
                ElementFrame::Manifest
            } else {
                ElementFrame::Other
            }
        }
        ParentKind::Manifest => match tag_kind {
            TagKind::UsesSdk => {
                for &attr in &attrs {
                    match attr.known {
                        Some(KnownAttr::MinSdkVersion) => {
                            if let Some(v) = state.attr_as_u32(attr) {
                                state.min_sdk = Some(v);
                            }
                        }
                        Some(KnownAttr::TargetSdkVersion) => {
                            if let Some(v) = state.attr_as_u32(attr) {
                                state.target_sdk = Some(v);
                            }
                        }
                        Some(KnownAttr::MaxSdkVersion) => {
                            if let Some(v) = state.attr_as_u32(attr) {
                                state.max_sdk = Some(v);
                            }
                        }
                        _ => {}
                    }
                }
                ElementFrame::Other
            }
            TagKind::UsesPermission => {
                if let Some(name) = find_attr_string(state, &attrs, KnownAttr::Name)? {
                    if !name.is_empty() {
                        state.permissions.push(name.into_boxed_str());
                    }
                }
                ElementFrame::Other
            }
            TagKind::Permission => {
                if let Some(name) = find_attr_string(state, &attrs, KnownAttr::Name)? {
                    if !name.is_empty() {
                        state.declared_permissions.push(name.into_boxed_str());
                    }
                }
                ElementFrame::Other
            }
            TagKind::Application => {
                for &attr in &attrs {
                    match attr.known {
                        Some(KnownAttr::Name) => {
                            state.application_raw_name =
                                state.attr_as_string(attr)?.map(String::into_boxed_str);
                        }
                        Some(KnownAttr::Icon) => {
                            state.icon = ParserState::attr_as_res_id(attr);
                        }
                        Some(KnownAttr::Debuggable) => {
                            if let Some(v) = state.attr_as_bool(attr) {
                                state.debuggable = v;
                            }
                        }
                        Some(KnownAttr::AllowBackup) => {
                            state.allow_backup = state.attr_as_bool(attr);
                        }
                        Some(KnownAttr::UsesCleartextTraffic) => {
                            state.uses_cleartext_traffic = state.attr_as_bool(attr);
                        }
                        Some(KnownAttr::NetworkSecurityConfig) => {
                            state.network_security_config = ParserState::attr_as_res_id(attr);
                        }
                        Some(KnownAttr::ExtractNativeLibs) => {
                            state.extract_native_libs = state.attr_as_bool(attr);
                        }
                        _ => {}
                    }
                }
                ElementFrame::Application
            }
            _ => ElementFrame::Other,
        },
        ParentKind::Application => {
            let kind = match tag_kind {
                TagKind::Activity => Some(ManifestComponentKind::Activity),
                TagKind::ActivityAlias => Some(ManifestComponentKind::ActivityAlias),
                TagKind::Service => Some(ManifestComponentKind::Service),
                TagKind::Receiver => Some(ManifestComponentKind::Receiver),
                TagKind::Provider => Some(ManifestComponentKind::Provider),
                _ => None,
            };
            if let Some(kind) = kind {
                let mut builder = ComponentBuilder {
                    kind,
                    raw_name: Box::from(""),
                    exported: None,
                    enabled: EvalMetaValue::Bool(true),
                    permission: None,
                    process: None,
                    authorities: None,
                    intent_filters: Vec::new(),
                    meta_data: Vec::new(),
                };
                for &attr in &attrs {
                    match attr.known {
                        Some(KnownAttr::Name) => {
                            if let Some(name) = state.attr_as_string(attr)? {
                                builder.raw_name = name.into_boxed_str();
                            }
                        }
                        Some(KnownAttr::Exported) => {
                            builder.exported = state.attr_as_bool(attr);
                        }
                        Some(KnownAttr::Enabled) => {
                            builder.enabled = if attr.data_type == TYPE_REFERENCE {
                                EvalMetaValue::Resource(attr.data)
                            } else {
                                EvalMetaValue::Bool(state.attr_as_bool(attr).unwrap_or(true))
                            };
                        }
                        Some(KnownAttr::Permission) => {
                            builder.permission =
                                state.attr_as_string(attr)?.map(String::into_boxed_str);
                        }
                        Some(KnownAttr::Process) => {
                            builder.process =
                                state.attr_as_string(attr)?.map(String::into_boxed_str);
                        }
                        Some(KnownAttr::Authorities) => {
                            builder.authorities =
                                state.attr_as_string(attr)?.map(String::into_boxed_str);
                        }
                        _ => {}
                    }
                }
                ElementFrame::Component(builder)
            } else {
                if tag_kind == TagKind::MetaData {
                    if let Some(entry) = meta_data(state, &attrs)? {
                        state.meta_data.push(entry);
                    }
                }
                ElementFrame::Other
            }
        }
        ParentKind::Component => {
            if tag_kind == TagKind::IntentFilter {
                ElementFrame::IntentFilter(IntentFilter::default())
            } else {
                if tag_kind == TagKind::MetaData {
                    let entry = meta_data(state, &attrs)?;
                    if let Some(ElementFrame::Component(c)) = state.stack.last_mut() {
                        c.meta_data.extend(entry);
                    }
                }
                ElementFrame::Other
            }
        }
        ParentKind::IntentFilter => {
            match tag_kind {
                TagKind::Action => {
                    if let Some(name) = find_attr_string(state, &attrs, KnownAttr::Name)? {
                        if !name.is_empty() {
                            if let Some(ElementFrame::IntentFilter(filter)) = state.stack.last_mut()
                            {
                                filter.actions.push(name.into_boxed_str());
                            }
                        }
                    }
                }
                TagKind::Category => {
                    if let Some(name) = find_attr_string(state, &attrs, KnownAttr::Name)? {
                        if !name.is_empty() {
                            if let Some(ElementFrame::IntentFilter(filter)) = state.stack.last_mut()
                            {
                                filter.categories.push(name.into_boxed_str());
                            }
                        }
                    }
                }
                TagKind::Data => {
                    let mut data = IntentData::default();
                    for &attr in &attrs {
                        match attr.known {
                            Some(KnownAttr::Scheme) => {
                                data.scheme =
                                    state.attr_as_string(attr)?.map(String::into_boxed_str);
                            }
                            Some(KnownAttr::Host) => {
                                data.host = state.attr_as_string(attr)?.map(String::into_boxed_str);
                            }
                            Some(KnownAttr::Port) => {
                                data.port = state.attr_as_string(attr)?.map(String::into_boxed_str);
                            }
                            Some(KnownAttr::Path) => {
                                data.path = state.attr_as_string(attr)?.map(String::into_boxed_str);
                            }
                            Some(KnownAttr::PathPrefix) => {
                                data.path_prefix =
                                    state.attr_as_string(attr)?.map(String::into_boxed_str);
                            }
                            Some(KnownAttr::PathPattern) => {
                                data.path_pattern =
                                    state.attr_as_string(attr)?.map(String::into_boxed_str);
                            }
                            Some(KnownAttr::MimeType) => {
                                data.mime_type =
                                    state.attr_as_string(attr)?.map(String::into_boxed_str);
                            }
                            _ => {}
                        }
                    }
                    if let Some(ElementFrame::IntentFilter(filter)) = state.stack.last_mut() {
                        filter.data.push(data);
                    }
                }
                _ => {}
            }
            ElementFrame::Other
        }
        ParentKind::Other => ElementFrame::Other,
    };

    state.stack.push(frame);
    Ok(())
}

/// A `<meta-data>`, `None` without a name or a value.
fn meta_data(
    state: &mut ParserState,
    attrs: &[DecodedAttr],
) -> Result<Option<(String, EvalMetaValue)>, AxmlError> {
    let Some(name) = find_attr_string(state, attrs, KnownAttr::Name)? else {
        return Ok(None);
    };
    let find = |known| attrs.iter().copied().find(|a| a.known == Some(known));
    let value = if let Some(id) = find(KnownAttr::Resource).and_then(ParserState::attr_as_res_id) {
        EvalMetaValue::Int(id as i32)
    } else if let Some(attr) = find(KnownAttr::Value) {
        match attr.data_type {
            TYPE_REFERENCE => EvalMetaValue::Resource(attr.data),
            TYPE_FLOAT => EvalMetaValue::Float(attr.data),
            TYPE_INT_BOOLEAN => EvalMetaValue::Bool(attr.data != 0),
            TYPE_INT_DEC..=TYPE_LAST_INT => EvalMetaValue::Int(attr.data as i32),
            _ => match state.attr_as_string(attr)? {
                Some(text) => EvalMetaValue::Text(text),
                None => return Ok(None),
            },
        }
    } else {
        return Ok(None);
    };
    Ok(Some((name, value)))
}

fn identify_attr(state: &mut ParserState, ns_idx: u32, name_idx: u32) -> Option<KnownAttr> {
    let raw_name = state.string_at(name_idx);

    // Primary identification via `RES_XML_RESOURCE_MAP_TYPE` resource ID so
    // attributes remain recoverable even when obfuscators strip or mangle names.
    // When a non-zero resource ID is present, trust it exclusively so unrelated
    // attributes with mangled string names cannot masquerade as known manifest attributes.
    if name_idx != NO_INDEX {
        if let Some(&res_id) = state.resource_map.get(name_idx as usize) {
            if res_id != 0 {
                if let Some(known) = KnownAttr::from_res_id(res_id) {
                    if raw_name != Some(known.canonical_name()) && !state.noted_stripped_attr {
                        state.noted_stripped_attr = true;
                        state.push_anomaly(
                            "stripped or mangled attribute name recovered via Android resource ID",
                        );
                    }
                    return Some(known);
                }
                return None;
            }
        }
    }

    // Fallback identification by attribute name string (e.g. `package` which has no
    // Android resource ID, or AXML files without a resource map).
    let name = raw_name?;
    let known = KnownAttr::from_name(name)?;
    if known == KnownAttr::Package {
        return (ns_idx == NO_INDEX || state.string_at(ns_idx).is_none_or(str::is_empty))
            .then_some(known);
    }

    let ns_ok = match state.string_at(ns_idx) {
        None | Some("" | ANDROID_NAMESPACE_URI) => true,
        Some(_) => false,
    };
    ns_ok.then_some(known)
}

fn find_attr_string(
    state: &mut ParserState,
    attrs: &[DecodedAttr],
    target: KnownAttr,
) -> Result<Option<String>, AxmlError> {
    let Some(&attr) = attrs.iter().find(|a| a.known == Some(target)) else {
        return Ok(None);
    };
    state.attr_as_string(attr)
}

fn resolve_class_name(package: &str, raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    if raw.starts_with('.') {
        if package.is_empty() {
            raw.to_owned()
        } else {
            format!("{package}{raw}")
        }
    } else if !raw.contains('.') {
        if package.is_empty() {
            raw.to_owned()
        } else {
            format!("{package}.{raw}")
        }
    } else {
        raw.to_owned()
    }
}

fn class_name_to_descriptor(name: &str) -> Box<str> {
    if name.is_empty() {
        return Box::from("");
    }
    let mut out = String::with_capacity(name.len() + 2);
    out.push('L');
    for ch in name.chars() {
        out.push(if ch == '.' { '/' } else { ch });
    }
    out.push(';');
    out.into_boxed_str()
}

fn read_chunk_header(bytes: &[u8], offset: usize) -> Result<ChunkHeader, AxmlError> {
    let available = bytes.len().saturating_sub(offset);
    if available < 8 {
        return Err(AxmlError::Truncated {
            offset,
            needed: 8,
            available,
        });
    }
    let chunk_type = read_u16_le(bytes, offset).ok_or(AxmlError::Truncated {
        offset,
        needed: 8,
        available,
    })?;
    let header_size = read_u16_le(bytes, offset + 2).ok_or(AxmlError::Truncated {
        offset,
        needed: 8,
        available,
    })?;
    let chunk_size = read_u32_le(bytes, offset + 4).ok_or(AxmlError::Truncated {
        offset,
        needed: 8,
        available,
    })?;
    Ok(ChunkHeader {
        chunk_type,
        header_size,
        chunk_size,
    })
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    let end = offset.checked_add(2)?;
    let slice = bytes.get(offset..end)?;
    let arr: [u8; 2] = slice.try_into().ok()?;
    Some(u16::from_le_bytes(arr))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let end = offset.checked_add(4)?;
    let slice = bytes.get(offset..end)?;
    let arr: [u8; 4] = slice.try_into().ok()?;
    Some(u32::from_le_bytes(arr))
}

fn opt_str_json(value: Option<&str>) -> JsonValue {
    value.map_or(JsonValue::Null, JsonValue::str)
}

fn opt_bool_json(value: Option<bool>) -> JsonValue {
    value.map_or(JsonValue::Null, JsonValue::Bool)
}

fn opt_i64_json(value: Option<i64>) -> JsonValue {
    value.map_or(JsonValue::Null, JsonValue::int)
}

fn opt_u32_json(value: Option<u32>) -> JsonValue {
    value.map_or(JsonValue::Null, |v| JsonValue::int(i64::from(v)))
}
