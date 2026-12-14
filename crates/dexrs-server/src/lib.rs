//! Multi-project on-demand decompiler engine, persistent content-addressed cache,
//! spec-compliant LSP 3.17 server, and MCP `2025-03-26` server (`docs/DAEMON.md`).
//!
//! Strictly layered above `dexrs-decompile` and gated behind Cargo feature `server` on `dexrs`.
//! `lsp` and `mcp` are independent protocol adapters over the shared engine and never import
//! each other.

#![forbid(unsafe_code)]
#![deny(clippy::print_stdout)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic,
        clippy::print_stdout
    )
)]

pub mod arsc;
pub mod axml;
pub mod cache;
pub mod edits;
pub mod eval_json;
pub mod filter;
pub mod hooks;
pub mod index;
pub mod index_ext;
pub mod line_index;
pub mod lsp;
pub mod mappings;
pub mod mcp;
pub mod project;
pub mod rpc;
pub mod uri;

pub use arsc::{
    ArscError, MAX_ARSC_BYTES, MAX_ENTRIES as MAX_ARSC_ENTRIES, ResourceEntry, ResourceTable,
    extract_resources_from_zip, parse_arsc, parse_resources_from_artifact,
};
pub use axml::{
    AndroidManifest, AxmlError, IntentData, IntentFilter, ManifestComponent, ManifestComponentKind,
    decode_axml_to_xml, extract_manifest_from_zip, is_axml_bytes, parse_axml,
    parse_manifest_from_artifact,
};
pub use cache::{
    ACTIVE_LEASE_TTL, CACHE_FORMAT_VERSION, CACHE_LAYOUT_VERSION, CacheError, CachedClassReport,
    CachedFold, CachedKotlinParts, CachedLocalNavSpan, CachedMethodReport, CachedMethodVerdict,
    CachedSmali, CachedUnit, DEFAULT_INLINE_LIMIT_BYTES, DEFAULT_MAX_CACHE_BYTES, DXS_MAGIC,
    DXU_MAGIC, DiskCache, EvictionStats, ProjectLease, ProjectMeta, SnapshottedInput,
    default_cache_root,
};
pub use edits::{
    CommentEdits, CommentKind, DEFAULT_LOCK_TIMEOUT, DEFAULT_STALE_LOCK_AGE, EDITS_SCHEMA_VERSION,
    EditDelta, EditsDiff, EditsError, MAX_COMMENT_BYTES, MAX_EDITS_FILE_BYTES,
    MAX_IDENTIFIER_BYTES, ProjectEdits, RenameEdits, RenameKind, SidecarStore,
    format_comment_lines, lock_path_for, sanitize_comment, validate_identifier,
};
pub use filter::{
    APP_ONLY_PRESET_ID, AllowedClassBitSet, BUILTIN_PRESETS, BuiltinPreset, CompiledFilter,
    FilterConfig, FilterError, FilterHistoryEntry, FilterMode, MAX_FILTER_HISTORY, MAX_NFA_STATES,
    MAX_PATTERNS, MAX_REGEX_BYTES, MAX_REPEAT, MAX_SAVED_PRESETS, PackageFilterStats, PackageRegex,
    SavedPreset, builtin_preset, escape_regex_literal,
};
pub use hooks::{HookFactory, HookSession, NoopHookFactory, NoopHookSession};
pub use index::{
    AndroidComponent, AndroidComponentKind, ArchiveEntry, CallGraph, CallGraphDirection,
    CallGraphEdge, CallGraphNode, ClassFilter, ClassOutline, ClassSummary, DeclRef, DeclRefKind,
    DexEntrySummary, FieldOutline, HierarchyNode, HierarchyRelation, Level1Index, MethodOutline,
    PackageSummary, PackageTreeEntry, PagedResult, StringMatch, StringMatchMode,
    StringSearchResult, StringSite, SymbolId, SymbolKind, SymbolKindFilter, SymbolMatch, XrefEntry,
    XrefResult, XrefSource, XrefTarget, glob_match,
};
pub use index_ext::{
    CallPath, CallPathOptions, CallPathResult, CallPathStep, CallQuery, CallSiteMatch,
    ConstantIndex, ConstantMatch, ConstantMatchKind, ConstantQuery, ConstantSearchResult,
    DEFAULT_CALL_PATH_DEPTH, DEFAULT_CALL_PATH_MAX_PATHS, DEFAULT_CALL_PATH_VISITED,
    FindCallsResult, MAX_CALL_PATH_DEPTH, MAX_CALL_PATH_MAX_PATHS, MAX_CALL_PATH_VISITED,
    MAX_SITES_PER_CONST, find_call_path, find_calls, parse_hex_bytes,
};
pub use line_index::{LineIndex, Position, Range};
pub use mappings::{
    DEFAULT_MAX_MAPPING_BYTES, MAX_MAPPING_WARNINGS, MappingError, MappingFormat,
    MappingImportOptions, MappingImportReport, ParsedMappings, apply_mappings_to_edits,
    detect_format, export_mappings, import_mappings, parse_mappings,
};
pub use project::{
    AffectedFile, ApkInfo, ArchiveEntryContent, ArchiveEntryEncoding, BackgroundExportStatus,
    BufferDecompileOverrides, ClassOutlineResult, CombinedStringSearchResult, CursorTarget,
    DEFAULT_ARCHIVE_READ_BYTES, DEFAULT_COMPUTE_LANE_THREADS, DEFAULT_EVAL_MAX_DEPTH,
    DEFAULT_EVAL_MAX_FUEL, DEFAULT_FAST_LANE_THREADS, DEFAULT_KEEP_STAGE_IRS,
    DEFAULT_MAX_CACHED_UNITS, DEFAULT_MAX_RESIDENT_PROJECTS, DecryptedStringMatch, DisasmFormat,
    DisasmResult, EditResult, EvalMethodParams, EvalMethodTarget, EvalSessionCallParams,
    EvalSessionOpenParams, ExternalSidecarUpdate, FallbackEntry, FallbackScope,
    FallbackSearchResult, FilterState, HierarchyDirection, MAX_ARCHIVE_READ_BYTES,
    MAX_EVAL_ASSET_BYTES, MAX_EVAL_DEPTH, MAX_EVAL_FUEL, MappingImportOutcome, MaterializedFile,
    MethodDecompileResult, NativeMethodInfo, PackageTreeResult, PlannedFileEntry, ProjectError,
    ProjectId, ProjectInputKind, ProjectManager, ProjectSpec, ProjectStatus, ProjectSummary,
    Readiness, ReconfiguredFile, ResolvedCursor, SymbolInfo, TypeHierarchyResult, XrefDirection,
};
pub use rpc::{
    CONTENT_MODIFIED, CancelGuard, CancelRegistry, INTERNAL_ERROR, INVALID_PARAMS, INVALID_REQUEST,
    MAX_BATCH_LEN, MAX_FRAME_BYTES, METHOD_NOT_FOUND, PARSE_ERROR, REQUEST_CANCELLED, RequestId,
    RpcError, RpcErrorObject, RpcMessage, RpcNotification, RpcRequest, RpcResponse,
    SERVER_NOT_INITIALIZED, generate_session_id, read_content_length_frame,
    read_content_length_message, read_ndjson_line, read_ndjson_message, write_content_length_frame,
    write_content_length_message, write_ndjson_frame, write_ndjson_message,
};
pub use uri::{
    MAX_COMPONENT_BYTES, MAX_REL_PATH_BYTES, PathDisambiguator, UriError, disambiguate_rel_path,
    is_windows_reserved, path_to_uri, sanitize_rel_path, uri_to_path,
};
