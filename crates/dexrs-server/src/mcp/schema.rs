//! MCP `2025-03-26` tool catalog, JSON Schema definitions, annotations, and strict
//! argument parsing helpers (`docs/DAEMON.md` §5.1–§5.2).

use dexrs_json::JsonValue;

use crate::index_ext::{MAX_CALL_PATH_DEPTH, MAX_CALL_PATH_MAX_PATHS, MAX_CALL_PATH_VISITED};
use crate::project::MAX_EVAL_DEPTH;
use crate::rpc::{INVALID_PARAMS, RpcErrorObject};

/// Default pagination page size for list and search tools.
pub(crate) const DEFAULT_LIST_LIMIT: usize = 50;

/// Maximum pagination page size for list and search tools.
pub(crate) const MAX_LIST_LIMIT: usize = 500;

/// Default line limit for `decompile_class`.
pub(crate) const DEFAULT_DECOMPILE_LINE_LIMIT: usize = 200;

/// Maximum line limit for `decompile_class`.
pub(crate) const MAX_DECOMPILE_LINE_LIMIT: usize = 2000;

/// Default call-graph hop depth.
pub(crate) const DEFAULT_CALL_GRAPH_DEPTH: usize = 2;

/// Maximum call-graph hop depth (`docs/DAEMON.md` §5.2).
pub(crate) const MAX_CALL_GRAPH_DEPTH: usize = 4;

/// Default call-graph node limit.
pub(crate) const DEFAULT_CALL_GRAPH_MAX_NODES: usize = 50;

/// Maximum call-graph node limit.
pub(crate) const MAX_CALL_GRAPH_MAX_NODES: usize = 200;

/// Default type-hierarchy traversal depth.
pub(crate) const DEFAULT_HIERARCHY_DEPTH: usize = 4;

/// Maximum type-hierarchy traversal depth.
pub(crate) const MAX_HIERARCHY_DEPTH: usize = 16;

/// Default maximum nodes per direction returned by `get_type_hierarchy`.
pub(crate) const DEFAULT_HIERARCHY_MAX_NODES: usize = 200;

/// Maximum nodes per direction returned by `get_type_hierarchy`.
pub(crate) const MAX_HIERARCHY_MAX_NODES: usize = 500;

/// Builds the full MCP `tools/list` catalog (all 32 tools with JSON Schemas and
/// MCP `2025-03-26` tool annotations).
#[must_use]
pub(crate) fn tool_definitions() -> Vec<JsonValue> {
    vec![
        tool_def(
            "open_project",
            "Open an APK, DEX, JAR, ZIP, unpacked APK directory, or dexrs export directory as an isolated project. Returns project_id, SHA-256, DEX/class/method counts, Kotlin summary, readiness state, and resolved sidecar project_file.",
            schema_obj(
                vec![
                    (
                        "path",
                        prop_str(
                            "Filesystem path to an .apk, .dex, .jar, .zip, unpacked APK directory, or dexrs export directory.",
                        ),
                    ),
                    (
                        "target",
                        prop_enum(
                            "Decompilation target language (default: java).",
                            &["java", "kotlin"],
                        ),
                    ),
                    (
                        "plugins",
                        prop_str_array("Optional list of plugin identifiers to enable."),
                    ),
                    (
                        "plugin_options",
                        prop_str_map(
                            "Optional map of plugin option key-value pairs (`plugin.option` -> `value`).",
                        ),
                    ),
                    (
                        "verify",
                        prop_enum(
                            "Optional re-lowering verifier mode (`off`, `report`, `enforce`).",
                            &["off", "report", "enforce"],
                        ),
                    ),
                    (
                        "project_file",
                        prop_str(
                            "Optional explicit path to the .dexrs-project.json sidecar edits file.",
                        ),
                    ),
                ],
                &["path"],
            ),
            annotations_mutating(),
        ),
        tool_def(
            "list_projects",
            "List all currently open projects with their project_id, input path, target, plugins, readiness, and cache stats.",
            schema_obj(vec![], &[]),
            annotations_readonly(),
        ),
        tool_def(
            "close_project",
            "Close an open project by project_id, releasing its in-memory actor while preserving its disk cache and sidecar edits.",
            schema_obj(
                vec![(
                    "project_id",
                    prop_str(
                        "16-hex project identifier returned by open_project or list_projects.",
                    ),
                )],
                &["project_id"],
            ),
            annotations_mutating(),
        ),
        tool_def(
            "get_apk_info",
            "Inspect DEX entries, loading anomalies, decoded AndroidManifest.xml metadata, resources.arsc count and resolved network_security_config_resource, APK archive entries (.so/assets), Android framework components (Activity/Service/Receiver/Provider/Application), and ACC_NATIVE JNI methods.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "include_archive_entries",
                        prop_bool(
                            "Include paginated APK/ZIP archive inventory entries (default: false).",
                        ),
                    ),
                    (
                        "limit",
                        prop_int_range(
                            "Maximum archive entries to return (default: 50, max: 500).",
                            1,
                            MAX_LIST_LIMIT as i64,
                        ),
                    ),
                    (
                        "cursor",
                        prop_str("Pagination cursor from a previous call."),
                    ),
                ],
                &[],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "list_packages",
            "List aggregated Java/Kotlin packages with class_count, kotlin_count, and method_count, with optional prefix filter and depth roll-up.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "prefix",
                        prop_str("Optional dotted package prefix filter (e.g. `com.example`)."),
                    ),
                    (
                        "depth",
                        prop_int_min(
                            "Optional number of package segments below prefix to roll up.",
                            1,
                        ),
                    ),
                    ("ignore_filters", prop_ignore_filters()),
                    (
                        "limit",
                        prop_int_range(
                            "Maximum packages to return (default: 50, max: 500).",
                            1,
                            MAX_LIST_LIMIT as i64,
                        ),
                    ),
                    (
                        "cursor",
                        prop_str("Pagination cursor from a previous call."),
                    ),
                ],
                &[],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "list_classes",
            "List defined classes with optional package, name/camelCase query, superclass, implements, Kotlin metadata, and native-method filters.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "package",
                        prop_str(
                            "Optional dotted package filter (matches exact package and subpackages).",
                        ),
                    ),
                    (
                        "query",
                        prop_str(
                            "Optional case-insensitive substring or camelCase match on class name or descriptor.",
                        ),
                    ),
                    (
                        "superclass",
                        prop_str("Optional superclass filter (DEX descriptor or dotted name)."),
                    ),
                    (
                        "implements",
                        prop_str("Optional interface filter (DEX descriptor or dotted name)."),
                    ),
                    (
                        "has_kotlin",
                        prop_bool("Optional filter by presence of @kotlin.Metadata."),
                    ),
                    (
                        "is_native",
                        prop_bool("Optional filter for classes declaring ACC_NATIVE methods."),
                    ),
                    ("ignore_filters", prop_ignore_filters()),
                    (
                        "limit",
                        prop_int_range(
                            "Maximum classes to return (default: 50, max: 500).",
                            1,
                            MAX_LIST_LIMIT as i64,
                        ),
                    ),
                    (
                        "cursor",
                        prop_str("Pagination cursor from a previous call."),
                    ),
                ],
                &[],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "get_class_outline",
            "Get a fast Level-1 structural outline of a class: superclass, interfaces, annotations, fields (with static constant values), methods (descriptor, flags, insn count, throws), and active user comments.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "class",
                        prop_str(
                            "Class DEX descriptor (e.g. `Lcom/foo/Bar;`) or dotted name (`com.foo.Bar`).",
                        ),
                    ),
                ],
                &["class"],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "decompile_class",
            "Decompile a class to Java or Kotlin on demand, returning a bounded line slice alongside canonical path, per-method tiers, verifier summary, and fold count.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "class",
                        prop_str(
                            "Class DEX descriptor (e.g. `Lcom/foo/Bar;`) or dotted name (`com.foo.Bar`).",
                        ),
                    ),
                    (
                        "target",
                        prop_enum(
                            "Optional output language override (`java` or `kotlin`); switches on the fly without opening a separate project.",
                            &["java", "kotlin"],
                        ),
                    ),
                    (
                        "no_tidy",
                        prop_bool("Disable readability tidy passes for this request."),
                    ),
                    (
                        "line_start",
                        prop_int_min(
                            "1-based starting line number of the returned slice (default: 1).",
                            1,
                        ),
                    ),
                    (
                        "line_limit",
                        prop_int_range(
                            "Maximum lines to return (default: 200, max: 2000).",
                            1,
                            MAX_DECOMPILE_LINE_LIMIT as i64,
                        ),
                    ),
                ],
                &["class"],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "decompile_method",
            "Decompile a single method on demand, returning its extracted Java/Kotlin code, tier, fallback/verifier details, deobfuscation fold records, and user comments.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "method",
                        prop_str("Full DEX method descriptor (e.g. `Lcom/foo/Bar;->baz(I)V`)."),
                    ),
                    (
                        "target",
                        prop_enum(
                            "Optional output language override (`java` or `kotlin`); switches on the fly without opening a separate project.",
                            &["java", "kotlin"],
                        ),
                    ),
                    (
                        "no_tidy",
                        prop_bool("Disable readability tidy passes for this request."),
                    ),
                ],
                &["method"],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "disassemble_method",
            "Disassemble a single method into exact baksmali smali with `# @0x<hex>` instruction offsets, or lifted SSA IR listing.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "method",
                        prop_str("Full DEX method descriptor (e.g. `Lcom/foo/Bar;->baz(I)V`)."),
                    ),
                    (
                        "format",
                        prop_enum(
                            "Disassembly format (`smali` or `ir`, default: `smali`).",
                            &["smali", "ir"],
                        ),
                    ),
                ],
                &["method"],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "search_symbols",
            "Search defined classes, methods, and fields across original descriptors, printed names, and user aliases with exact/prefix/camelCase/substring ranking.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "query",
                        prop_str(
                            "Search query matched against symbol names, descriptors, and user aliases.",
                        ),
                    ),
                    (
                        "kind",
                        prop_enum(
                            "Optional symbol category filter (default: `all`).",
                            &["all", "class", "method", "field"],
                        ),
                    ),
                    ("ignore_filters", prop_ignore_filters()),
                    (
                        "limit",
                        prop_int_range(
                            "Maximum results to return (default: 50, max: 500).",
                            1,
                            MAX_LIST_LIMIT as i64,
                        ),
                    ),
                    (
                        "cursor",
                        prop_str("Pagination cursor from a previous call."),
                    ),
                ],
                &["query"],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "search_strings",
            "Search interned DEX string pool entries (and optionally Level-2 decrypted fold strings) with bytecode referencing sites and offsets.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    ("query", prop_str("String pattern to search for.")),
                    (
                        "match_mode",
                        prop_enum(
                            "Matching mode (default: `contains`; `regex` uses a bounded linear-time Thompson NFA).",
                            &["contains", "prefix", "exact", "glob", "regex"],
                        ),
                    ),
                    (
                        "case_sensitive",
                        prop_bool("Whether matching is case-sensitive (default: false)."),
                    ),
                    (
                        "include_decrypted",
                        prop_bool(
                            "Also include decrypted strings from Level-2 deobfuscation folds (default: false).",
                        ),
                    ),
                    ("ignore_filters", prop_ignore_filters()),
                    (
                        "limit",
                        prop_int_range(
                            "Maximum matched strings to return (default: 50, max: 500).",
                            1,
                            MAX_LIST_LIMIT as i64,
                        ),
                    ),
                    (
                        "cursor",
                        prop_str("Pagination cursor from a previous call."),
                    ),
                ],
                &["query"],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "get_xrefs",
            "Find incoming and/or outgoing bytecode and declaration/signature cross-references for a class, field, or method.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "target",
                        prop_str(
                            "Target class (DEX descriptor or dotted name), field descriptor, or method descriptor.",
                        ),
                    ),
                    (
                        "direction",
                        prop_enum(
                            "Reference direction (`to`, `from`, or `both`, default: `to`).",
                            &["to", "from", "both"],
                        ),
                    ),
                    (
                        "include_overrides",
                        prop_bool(
                            "When targeting a method, include references to overridden/overriding methods (default: false).",
                        ),
                    ),
                    (
                        "limit",
                        prop_int_range(
                            "Maximum xrefs to return (default: 50, max: 500).",
                            1,
                            MAX_LIST_LIMIT as i64,
                        ),
                    ),
                    (
                        "cursor",
                        prop_str("Pagination cursor from a previous call."),
                    ),
                ],
                &["target"],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "get_call_graph",
            "Build a bounded, cycle-safe N-hop call graph (callers, callees, or both) around a method.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "method",
                        prop_str("Full DEX method descriptor for the root method."),
                    ),
                    (
                        "direction",
                        prop_enum(
                            "Traversal direction (`callers`, `callees`, or `both`, default: `both`).",
                            &["callers", "callees", "both"],
                        ),
                    ),
                    (
                        "depth",
                        prop_int_range(
                            "Maximum hop depth (1..4, default: 2).",
                            1,
                            MAX_CALL_GRAPH_DEPTH as i64,
                        ),
                    ),
                    (
                        "max_nodes",
                        prop_int_range(
                            "Maximum method nodes to visit (default: 50, max: 200).",
                            1,
                            MAX_CALL_GRAPH_MAX_NODES as i64,
                        ),
                    ),
                ],
                &["method"],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "get_type_hierarchy",
            "Walk supertypes (extends/implements) and/or subtypes (subclasses/implementers) of a class or interface.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "class",
                        prop_str(
                            "Class or interface DEX descriptor (`Lcom/foo/Bar;`) or dotted name (`com.foo.Bar`).",
                        ),
                    ),
                    (
                        "direction",
                        prop_enum(
                            "Hierarchy direction (`supertypes`, `subtypes`, or `both`, default: `both`).",
                            &["supertypes", "subtypes", "both"],
                        ),
                    ),
                    (
                        "depth",
                        prop_int_range(
                            "Maximum traversal depth (default: 4, max: 16).",
                            1,
                            MAX_HIERARCHY_DEPTH as i64,
                        ),
                    ),
                    (
                        "max_nodes",
                        prop_int_range(
                            "Maximum supertypes and maximum subtypes to return (default: 200, max: 500).",
                            1,
                            MAX_HIERARCHY_MAX_NODES as i64,
                        ),
                    ),
                ],
                &["class"],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "find_fallbacks",
            "List degraded, hollowed, or verifier-rejected methods across cached units, a specific package, or the entire project.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "scope",
                        prop_enum(
                            "Scan scope (`cached`, `package`, or `all`, default: `cached`).",
                            &["cached", "package", "all"],
                        ),
                    ),
                    (
                        "package",
                        prop_str("Dotted package name when `scope` is `package`."),
                    ),
                    (
                        "reason",
                        prop_str("Optional case-insensitive substring filter on fallback reason."),
                    ),
                    (
                        "tier",
                        prop_enum(
                            "Optional decompilation tier filter.",
                            &["expression", "statement", "listing", "bytecode"],
                        ),
                    ),
                    (
                        "limit",
                        prop_int_range(
                            "Maximum fallback entries to return (default: 50, max: 500).",
                            1,
                            MAX_LIST_LIMIT as i64,
                        ),
                    ),
                    (
                        "cursor",
                        prop_str("Pagination cursor from a previous call."),
                    ),
                ],
                &[],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "rename_symbol",
            "Rename a class, field, method, or local/parameter and persist to .dexrs-project.json (pass empty string \"\" as new_name to revert).",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "kind",
                        prop_enum(
                            "Symbol category to rename.",
                            &["class", "field", "method", "local"],
                        ),
                    ),
                    (
                        "target",
                        prop_str(
                            "Target descriptor or local key (e.g. `La/B;`, `La/B;->f:I`, `La/B;->m(I)V`, `La/B;->m(I)V#param:0`).",
                        ),
                    ),
                    (
                        "new_name",
                        prop_str(
                            "Valid Java/Kotlin identifier, or empty string `\"\"` to revert the user rename.",
                        ),
                    ),
                ],
                &["kind", "target", "new_name"],
            ),
            annotations_mutating(),
        ),
        tool_def(
            "set_comment",
            "Attach a sanitized analyst comment to a class, field, method, or bytecode offset and persist to .dexrs-project.json (pass empty string \"\" as text to delete).",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "kind",
                        prop_enum(
                            "Comment anchor category.",
                            &["class", "field", "method", "offset"],
                        ),
                    ),
                    (
                        "target",
                        prop_str(
                            "Target descriptor or offset key (e.g. `La/B;`, `La/B;->f:I`, `La/B;->m(I)V`, `La/B;->m(I)V@0x001a`).",
                        ),
                    ),
                    (
                        "text",
                        prop_str(
                            "Comment text (up to 4 KiB), or empty string `\"\"` to delete the comment.",
                        ),
                    ),
                ],
                &["kind", "target", "text"],
            ),
            annotations_mutating(),
        ),
        tool_def(
            "get_filters",
            "Get active project package filters, manifest app package, visibility stats, persisted filter config, and built-in presets.",
            schema_obj(vec![("project_id", prop_project_id())], &[]),
            annotations_readonly(),
        ),
        tool_def(
            "set_filters",
            "Update active project package filters (presets, custom include/exclude regexes, toggle preset, exclude package, or reset) and persist to .dexrs-project.json.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "active_presets",
                        prop_str_array("Replace active built-in or saved preset IDs."),
                    ),
                    (
                        "include",
                        prop_str_array("Replace custom include package regex patterns."),
                    ),
                    (
                        "exclude",
                        prop_str_array("Replace custom exclude package regex patterns."),
                    ),
                    (
                        "toggle_preset",
                        prop_str("Toggle a single built-in or saved preset ID on or off."),
                    ),
                    (
                        "add_exclude_package",
                        prop_str(
                            "Add an exclude regex rule for this dotted package name (and subpackages unless `exact_only` is true).",
                        ),
                    ),
                    (
                        "exact_only",
                        prop_bool(
                            "With `add_exclude_package`, match only the exact package (`^<pkg>$`) instead of subpackages (default: false).",
                        ),
                    ),
                    (
                        "reset",
                        prop_bool(
                            "When true, clear active_presets, include, and exclude (preserving saved_presets and history).",
                        ),
                    ),
                ],
                &[],
            ),
            annotations_mutating_non_idempotent(),
        ),
        tool_def(
            "search_constants",
            "Search numeric and byte-array constants across bytecode immediates, ALU literals, sparse-switch keys, fill-array-data payloads, and static field initializers.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "value",
                        prop_int_or_str(
                            "Exact integer constant (JSON integer or decimal/hex string like \"0x67452301\" or \"-1\").",
                        ),
                    ),
                    (
                        "min",
                        prop_int_or_str(
                            "Inclusive lower bound for an integer range query (integer or decimal/hex string).",
                        ),
                    ),
                    (
                        "max",
                        prop_int_or_str(
                            "Inclusive upper bound for an integer range query (integer or decimal/hex string).",
                        ),
                    ),
                    (
                        "float32",
                        prop_number("32-bit IEEE-754 float constant to search."),
                    ),
                    (
                        "float64",
                        prop_number("64-bit IEEE-754 double constant to search."),
                    ),
                    (
                        "epsilon",
                        prop_number_min(
                            "Optional non-negative tolerance for float32/float64 queries (default: 0.0 for exact bit match).",
                            0,
                        ),
                    ),
                    (
                        "hex",
                        prop_str(
                            "Hex byte sequence to search in fill-array-data payloads and static byte arrays (e.g. \"637c777b\" or \"63 7c 77 7b\").",
                        ),
                    ),
                    ("ignore_filters", prop_ignore_filters()),
                    (
                        "limit",
                        prop_int_range(
                            "Maximum matches to return (default: 50, max: 500).",
                            1,
                            MAX_LIST_LIMIT as i64,
                        ),
                    ),
                    (
                        "cursor",
                        prop_str("Pagination cursor from a previous call."),
                    ),
                ],
                &[],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "find_calls",
            "Find every call site invoking methods matching class, method, and/or prototype patterns (supports both defined app methods and external Android/JDK framework APIs).",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "class_pattern",
                        prop_str(
                            "Optional class pattern (case-insensitive substring or `*`/`?` glob matched against DEX descriptor, Java name, or simple name).",
                        ),
                    ),
                    (
                        "method_pattern",
                        prop_str(
                            "Optional method name pattern (or full descriptor pattern containing `->`).",
                        ),
                    ),
                    (
                        "proto_pattern",
                        prop_str(
                            "Optional prototype descriptor pattern (e.g. `(Ljava/lang/String;)V` or `*String*`).",
                        ),
                    ),
                    ("ignore_filters", prop_ignore_filters()),
                    (
                        "limit",
                        prop_int_range(
                            "Maximum call sites to return (default: 50, max: 500).",
                            1,
                            MAX_LIST_LIMIT as i64,
                        ),
                    ),
                    (
                        "cursor",
                        prop_str("Pagination cursor from a previous call."),
                    ),
                ],
                &[],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "find_call_path",
            "Find shortest directed call path(s) between source and target method(s) or class(es) using bounded bidirectional BFS.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "from",
                        prop_str_or_str_array(
                            "Source method descriptor(s), `Class->method`, or class name(s) (string or array of strings).",
                        ),
                    ),
                    (
                        "to",
                        prop_str_or_str_array(
                            "Target method descriptor(s), `Class->method`, or class name(s) (string or array of strings).",
                        ),
                    ),
                    (
                        "max_depth",
                        prop_int_range(
                            "Maximum path length in call hops (default: 8, max: 16).",
                            0,
                            MAX_CALL_PATH_DEPTH as i64,
                        ),
                    ),
                    (
                        "max_visited",
                        prop_int_range(
                            "Maximum unique methods visited before truncating (default: 20000, max: 200000).",
                            1,
                            MAX_CALL_PATH_VISITED as i64,
                        ),
                    ),
                    (
                        "max_paths",
                        prop_int_range(
                            "Maximum shortest paths to return (default: 1, max: 10).",
                            1,
                            MAX_CALL_PATH_MAX_PATHS as i64,
                        ),
                    ),
                    (
                        "include_overrides",
                        prop_bool(
                            "Expand virtual/interface dispatch through override closure (default: false).",
                        ),
                    ),
                    ("ignore_filters", prop_ignore_filters()),
                ],
                &["from", "to"],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "import_mappings",
            "Import symbol renames from a ProGuard, Tiny v2, or JOBF mapping file or inline text, persisting to .dexrs-project.json and invalidating affected caches.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "path",
                        prop_str(
                            "Filesystem path to a ProGuard, Tiny v2, or JOBF mapping file (mutually exclusive with `content`).",
                        ),
                    ),
                    (
                        "content",
                        prop_str(
                            "Inline ProGuard, Tiny v2, or JOBF mapping text (mutually exclusive with `path`).",
                        ),
                    ),
                    (
                        "format",
                        prop_enum(
                            "Mapping format (default: `auto`).",
                            &["auto", "proguard", "tiny2", "tiny_v2", "jobf"],
                        ),
                    ),
                    (
                        "overwrite",
                        prop_bool(
                            "Whether imported renames overwrite existing user renames on conflict (default: false).",
                        ),
                    ),
                ],
                &[],
            ),
            annotations_mutating_non_idempotent(),
        ),
        tool_def(
            "export_mappings",
            "Export active user symbol renames from .dexrs-project.json in ProGuard, Tiny v2, or JOBF format.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "format",
                        prop_enum(
                            "Mapping export format (default: `proguard`).",
                            &["proguard", "tiny2", "tiny_v2", "jobf"],
                        ),
                    ),
                ],
                &[],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "read_archive_entry",
            "Read a file from the APK/ZIP archive or unpacked directory (such as assets/*.json, res/xml/network_security_config.xml, or META-INF/MANIFEST.MF) with bounded size and optional Android binary XML (AXML) decoding.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "entry",
                        prop_str(
                            "Archive-relative entry path (e.g. `res/xml/network_security_config.xml` or `assets/config.json`).",
                        ),
                    ),
                    (
                        "encoding",
                        prop_enum(
                            "Output encoding (default: `auto` — decodes binary AXML to XML, valid text to UTF-8, and binary blobs to base64).",
                            &["auto", "utf8", "hex", "base64", "axml"],
                        ),
                    ),
                    (
                        "max_bytes",
                        prop_int_range(
                            "Maximum raw bytes to read (default: 262144, max: 2097152).",
                            1,
                            crate::project::MAX_ARCHIVE_READ_BYTES as i64,
                        ),
                    ),
                ],
                &["entry"],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "get_edits",
            "Return all persisted user renames (classes, fields, methods, locals), comments (classes, fields, methods, bytecode offsets), and package filters from .dexrs-project.json.",
            schema_obj(vec![("project_id", prop_project_id())], &[]),
            annotations_readonly(),
        ),
        tool_def(
            "resolve_resource",
            "Resolve an Android resources.arsc ID (e.g. `0x7f1304a2` or `2131952802`) to its `@type/name` and value, or search resources by type (`string`, `xml`, `id`, etc.) and name/value substring.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "id",
                        prop_int_or_str(
                            "Optional unsigned 32-bit resource ID (decimal integer or hex string like `0x7f170007`) for exact lookup.",
                        ),
                    ),
                    (
                        "type_filter",
                        prop_str(
                            "Optional resource type filter when searching (e.g. `string`, `xml`, `id`, `layout`, `raw`).",
                        ),
                    ),
                    (
                        "query",
                        prop_str(
                            "Case-insensitive substring matched against resource name, `@type/name`, or value when `id` is omitted.",
                        ),
                    ),
                    (
                        "limit",
                        prop_int_range(
                            "Maximum matching resources to return (default: 50, max: 500).",
                            1,
                            MAX_LIST_LIMIT as i64,
                        ),
                    ),
                    (
                        "cursor",
                        prop_str("Pagination cursor from a previous search."),
                    ),
                ],
                &[],
            ),
            annotations_readonly(),
        ),
        tool_def(
            "eval_method",
            "Evaluate a DEX method in an isolated, fuel-bounded sandbox with optional typed arguments, composable environment `presets` (`clean-device`, `root-clean`, `telemetry-noop`, `net-offline`, `all-permissions`, `dexguard`), concrete member `mocks` + class/package `wildcard_mocks`, `vfs_seeds` (seed files or hide paths via `null`), `package_override`, declarative method `wires`, non-mutating `.dex`/`.java` `overlays` (`.java` overlays compile locally in isolation and may `import dexrs.Vm;`), Android `device` profiles, ordered stateful `setup_calls`, optional `runidbg-cli` ARM64 native co-emulation (`use_runidbg` / `runidbg_path`, local sessions only, backed by a unified shared `tmpfs` VFS), caller frame override, silent logging stubs, read-only APK manifest/resources/assets context, allowlisted JVM helper delegation (enabled by default), and structured `missing_env` diagnostics. Supports `\\uXXXX` Unicode escapes (including UTF-16 surrogate pairs) across `method`, `class`, `name`, `descriptor`, `wires`, `mocks`, `wildcard_mocks`, and `setup_calls`, resolves analyst-renamed symbols from `rename_symbol`, and suggests confusable homoglyph matches on method-not-found.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "project",
                        prop_str("Optional alias for `project_id` (16-hex project identifier)."),
                    ),
                    (
                        "method",
                        prop_str(
                            "Full DEX method descriptor (e.g. `La/b/Foo;->decrypt(Ljava/lang/String;)Ljava/lang/String;` or `\\uXXXX`-escaped non-ASCII names like `Lvdc/xf/ml/Vo;->\\u0435ay()[B`; also resolves analyst-renamed class/method names). Provide either `method` or `class` + `name`.",
                        ),
                    ),
                    (
                        "class",
                        prop_str(
                            "Target class DEX descriptor (`La/b/Foo;`), dotted Java name (`a.b.Foo`), `\\uXXXX`-escaped name, or analyst-renamed class name when resolving by `class` + `name`.",
                        ),
                    ),
                    (
                        "name",
                        prop_str(
                            "Target method name (e.g. `decrypt`, `\\u0435ay`, or analyst-assigned rename from `rename_symbol`) when resolving by `class` + `name`.",
                        ),
                    ),
                    (
                        "descriptor",
                        prop_str(
                            "Optional method prototype descriptor (e.g. `(Ljava/lang/String;)Ljava/lang/String;`; supports `\\uXXXX` escapes) to disambiguate overloaded methods when using `class` + `name`.",
                        ),
                    ),
                    (
                        "args",
                        JsonValue::object([
                            ("type", JsonValue::str("array")),
                            (
                                "description",
                                JsonValue::str(
                                    "Method arguments in declaration order (receiver first for instance methods; max 64). Supports JSON primitives (`null`, bool, int/long/double number, string), typed scalar objects (`{\"type\":\"null\",\"class\":\"L...;\"}`, `{\"type\":\"boolean\"|\"byte\"|\"short\"|\"char\"|\"int\"|\"long\"|\"float\"|\"double\"|\"string\"|\"class\",\"value\":...}` plus JVM descriptor aliases `Z`/`B`/`S`/`C`/`I`/`J`/`F`/`D`/`String`/`Class` and `\"bits\"` signed/unsigned integer or `0x...` hex bit patterns for `float`/`double`), typed array objects (`{\"type\":\"byte[]\",\"base64\"|\"hex\"|\"values\":...}`, `{\"type\":\"char[]\",\"value\":\"...\"|\"values\":[...]}`, and `boolean[]`/`short[]`/`int[]`/`long[]`/`float[]`/`double[]`/`String[]` or JVM array descriptors `[L...;`/`[[...` with `\"values\"`), and canonical `dexrs-plugin` scalar/array wire objects (`{\"t\":...}`; `object` recipes are rejected).",
                                ),
                            ),
                        ]),
                    ),
                    (
                        "mocks",
                        JsonValue::object([
                            ("type", JsonValue::str("array")),
                            (
                                "description",
                                JsonValue::str(
                                    "Optional member mocks (`{\"class\":\"L...;\",\"name\":\"...\",\"descriptor\":\"...\",\"return\":<arg>}`). Supports `\\uXXXX` escapes in `class`, `name`, and `descriptor`.",
                                ),
                            ),
                            (
                                "items",
                                JsonValue::object([
                                    ("type", JsonValue::str("object")),
                                    (
                                        "properties",
                                        JsonValue::object([
                                            (
                                                "class",
                                                prop_str("Declaring class descriptor (`L...;`)."),
                                            ),
                                            ("name", prop_str("Method or field name.")),
                                            (
                                                "descriptor",
                                                prop_str(
                                                    "Method prototype descriptor (`(...)...`) or field type descriptor.",
                                                ),
                                            ),
                                            (
                                                "return",
                                                JsonValue::object([(
                                                    "description",
                                                    JsonValue::str(
                                                        "Mock return/field value using the same argument encoding as `args`.",
                                                    ),
                                                )]),
                                            ),
                                        ]),
                                    ),
                                    (
                                        "required",
                                        JsonValue::strs(["class", "name", "descriptor", "return"]),
                                    ),
                                ]),
                            ),
                        ]),
                    ),
                    (
                        "max_fuel",
                        prop_int_range(
                            "Maximum execution fuel budget (default: 100000; no upper limit).",
                            1,
                            i64::MAX,
                        ),
                    ),
                    (
                        "max_depth",
                        prop_int_range(
                            "Maximum call-stack depth (default: 32, max: 64).",
                            1,
                            MAX_EVAL_DEPTH as i64,
                        ),
                    ),
                    (
                        "use_jdk_helper",
                        prop_bool(
                            "Allow delegating allowlisted pure JDK calls to the sandboxed JVM helper (default: true).",
                        ),
                    ),
                    (
                        "min_sdk",
                        prop_int_range(
                            "Optional API-availability floor (1..=1000) for VM/JVM helper API gating (defaults to APK manifest minSdkVersion or 21). Does NOT change `Build.VERSION.SDK_INT` (controlled by `device` or mocking `Landroid/os/Build$VERSION;->SDK_INT:I`).",
                            1,
                            1000,
                        ),
                    ),
                    (
                        "silent_logging",
                        prop_bool(
                            "Silently stub `android.util.Log`, `System.out`/`err`, and `Throwable.printStackTrace` calls unless explicitly mocked or wired (default: true).",
                        ),
                    ),
                    (
                        "wires",
                        JsonValue::object([
                            ("type", JsonValue::str("array")),
                            (
                                "description",
                                JsonValue::str(
                                    "Optional declarative method redirects (max 64) applied without mutating target bytecode: `{\"target\":\"Lcls;->m(D)R\",\"replacement\":\"Lprobe/K;->impl(D)R\"}` or structured `{target_class, target_name, target_descriptor, replacement_class, replacement_name, replacement_descriptor}`. Supports `\\uXXXX` Unicode escapes.",
                                ),
                            ),
                            (
                                "items",
                                JsonValue::object([("type", JsonValue::str("object"))]),
                            ),
                        ]),
                    ),
                    (
                        "overlays",
                        JsonValue::object([
                            ("type", JsonValue::str("array")),
                            (
                                "description",
                                JsonValue::str(
                                    "Optional non-mutating read-only overlays joined in memory alongside the target APK/DEX (max 8; target classes are never modified or overwritten): `{\"dex_path\":\"...\"}`, `{\"java_path\":\"...\"}`, or `{\"filename\":\"K.java\",\"java_source\":\"...\"}` (inline Java <= 256 KiB; `filename` must match `[A-Za-z_][A-Za-z0-9_]*\\.java`). `.java` overlays are compiled locally via isolated `javac`/`d8` into ephemeral in-memory DEX and can `import dexrs.Vm;` (`callStatic`/`callVirtual`/`callDirect`/`newInstance`/`getStatic`/`setStatic`/`getField`/`setField`) to invoke obfuscated or non-ASCII target methods and fields from pure ASCII Java.",
                                ),
                            ),
                            (
                                "items",
                                JsonValue::object([("type", JsonValue::str("object"))]),
                            ),
                        ]),
                    ),
                    (
                        "device",
                        prop_enum(
                            "Optional Android device profile preset (case-insensitive; sets `Build.VERSION.SDK_INT` [pixel8pro/s24ultra/xiaomi14=34, pixel5=33], `android.os.Build.*` fields, and system properties).",
                            &["pixel8pro", "pixel5", "s24ultra", "xiaomi14"],
                        ),
                    ),
                    (
                        "use_runidbg",
                        prop_bool(
                            "Bridge `System.loadLibrary` and `ACC_NATIVE` calls to an external `runidbg-cli` ARM64 emulator subprocess with bidirectional JNI callbacks and a unified shared `tmpfs` VFS (default: false; disabled on remote HTTP sessions).",
                        ),
                    ),
                    (
                        "runidbg_path",
                        prop_str(
                            "Optional explicit path to the `runidbg-cli` binary when `use_runidbg` is enabled (auto-discovered when omitted; disabled on remote HTTP sessions).",
                        ),
                    ),
                    (
                        "setup_calls",
                        JsonValue::object([
                            ("type", JsonValue::str("array")),
                            (
                                "description",
                                JsonValue::str(
                                    "Optional ordered setup calls (max 16) executed in the same stateful sandbox session before the main target method, persisting initialized statics, SharedPreferences, heap objects, and loaded native libraries. Each entry accepts either `method` OR `class` + `name` (with optional `descriptor`), plus optional `args` (supports `\\uXXXX` escapes).",
                                ),
                            ),
                            (
                                "items",
                                JsonValue::object([
                                    ("type", JsonValue::str("object")),
                                    (
                                        "properties",
                                        JsonValue::object([
                                            (
                                                "method",
                                                prop_str(
                                                    "Full DEX method descriptor (e.g. `La/b/Foo;->init()V`). Mutually exclusive with `class`/`name`/`descriptor`.",
                                                ),
                                            ),
                                            (
                                                "class",
                                                prop_str(
                                                    "Target class DEX descriptor (`La/b/Foo;`) or dotted Java name (`a.b.Foo`).",
                                                ),
                                            ),
                                            ("name", prop_str("Target method name.")),
                                            (
                                                "descriptor",
                                                prop_str(
                                                    "Optional method prototype descriptor (e.g. `(I)V`) to disambiguate overloads.",
                                                ),
                                            ),
                                            (
                                                "args",
                                                JsonValue::object([
                                                    ("type", JsonValue::str("array")),
                                                    (
                                                        "description",
                                                        JsonValue::str(
                                                            "Arguments for the setup call using the same encoding as top-level `args`.",
                                                        ),
                                                    ),
                                                ]),
                                            ),
                                        ]),
                                    ),
                                    ("additionalProperties", JsonValue::Bool(false)),
                                ]),
                            ),
                        ]),
                    ),
                    (
                        "trace_calls",
                        prop_bool(
                            "Record an execution call trace in the response (default: false; auto-enabled when any trace filter/limit is provided unless explicitly false).",
                        ),
                    ),
                    (
                        "trace_limit",
                        JsonValue::object([
                            ("type", JsonValue::strs(["integer", "null"])),
                            ("minimum", JsonValue::int(0)),
                            (
                                "description",
                                JsonValue::str(
                                    "Maximum call-trace entries recorded (default: 8192; 0 or null = unlimited, bounded only by max_fuel). Implies trace_calls unless explicitly false.",
                                ),
                            ),
                        ]),
                    ),
                    (
                        "trace_program_only",
                        prop_bool(
                            "When true, only record calls targeting program/overlay DEX methods (skip JDK/framework) before consuming trace_limit (default: false). Implies trace_calls unless explicitly false.",
                        ),
                    ),
                    (
                        "trace_include",
                        JsonValue::object([
                            ("type", JsonValue::str("array")),
                            (
                                "items",
                                JsonValue::object([("type", JsonValue::str("string"))]),
                            ),
                            ("maxItems", JsonValue::int(32)),
                            (
                                "description",
                                JsonValue::str(
                                    "Optional substring include patterns (<= 32; OR-matched against DEX method descriptor or dotted class name) applied before consuming trace_limit. Implies trace_calls unless explicitly false.",
                                ),
                            ),
                        ]),
                    ),
                    (
                        "trace_exclude",
                        JsonValue::object([
                            ("type", JsonValue::str("array")),
                            (
                                "items",
                                JsonValue::object([("type", JsonValue::str("string"))]),
                            ),
                            ("maxItems", JsonValue::int(32)),
                            (
                                "description",
                                JsonValue::str(
                                    "Optional substring exclude patterns (<= 32; wins over trace_include) applied before consuming trace_limit. Implies trace_calls unless explicitly false.",
                                ),
                            ),
                        ]),
                    ),
                    ("caller", prop_eval_caller()),
                    ("capture_calls", prop_eval_capture_calls()),
                    ("http_mocks", prop_eval_http_mocks()),
                    ("presets", prop_eval_presets()),
                    ("wildcard_mocks", prop_eval_wildcard_mocks()),
                    ("vfs_seeds", prop_eval_vfs_seeds()),
                    ("package_override", prop_eval_package_override()),
                ],
                &[],
            ),
            annotations_readonly_non_idempotent(),
        ),
        tool_def(
            "eval_session_open",
            "Open a persistent stateful sandbox evaluation session bound to a project (retaining live heap, initialized statics, SharedPreferences, VFS, allowlisted JVM helper session, and optional local runidbg ARM64 process sharing a unified `tmpfs` VFS across subsequent eval_session_call invocations). Supports composable `presets`, session-wide `mocks`, `wildcard_mocks`, `vfs_seeds`, and `package_override`. Returns an opaque session_id and any setup_reports.",
            schema_obj(
                vec![
                    ("project_id", prop_project_id()),
                    (
                        "project",
                        prop_str("Optional alias for `project_id` (16-hex project identifier)."),
                    ),
                    (
                        "min_sdk",
                        prop_int_range(
                            "Optional API-availability floor (1..=1000) for VM/JVM helper API gating (defaults to APK manifest minSdkVersion or 21). Does NOT change `Build.VERSION.SDK_INT` (controlled by `device` or mocking `Landroid/os/Build$VERSION;->SDK_INT:I`).",
                            1,
                            1000,
                        ),
                    ),
                    (
                        "silent_logging",
                        prop_bool(
                            "Silently stub `android.util.Log`, `System.out`/`err`, and `Throwable.printStackTrace` calls unless explicitly mocked or wired (default: true).",
                        ),
                    ),
                    ("mocks", prop_eval_mocks()),
                    ("wires", prop_eval_wires()),
                    ("overlays", prop_eval_overlays()),
                    (
                        "device",
                        prop_enum(
                            "Optional Android device profile preset (case-insensitive; sets `Build.VERSION.SDK_INT` [pixel8pro/s24ultra/xiaomi14=34, pixel5=33], `android.os.Build.*` fields, and system properties).",
                            &["pixel8pro", "pixel5", "s24ultra", "xiaomi14"],
                        ),
                    ),
                    (
                        "use_runidbg",
                        prop_bool(
                            "Bridge `System.loadLibrary` and `ACC_NATIVE` calls to an external `runidbg-cli` ARM64 emulator subprocess with bidirectional JNI callbacks and a unified shared `tmpfs` VFS (default: false; disabled on remote HTTP sessions).",
                        ),
                    ),
                    (
                        "runidbg_path",
                        prop_str(
                            "Optional explicit path to the `runidbg-cli` binary when `use_runidbg` is enabled (auto-discovered when omitted; disabled on remote HTTP sessions).",
                        ),
                    ),
                    ("setup_calls", prop_eval_setup_calls()),
                    ("capture_calls", prop_eval_capture_calls()),
                    ("http_mocks", prop_eval_http_mocks()),
                    ("presets", prop_eval_presets()),
                    ("wildcard_mocks", prop_eval_wildcard_mocks()),
                    ("vfs_seeds", prop_eval_vfs_seeds()),
                    ("package_override", prop_eval_package_override()),
                ],
                &[],
            ),
            annotations_mutating_non_idempotent(),
        ),
        tool_def(
            "eval_session_call",
            "Invoke a method inside an open persistent evaluation session created by `eval_session_open`, preserving heap, statics, SharedPreferences, VFS, and native state across calls. Supports `\\uXXXX` Unicode escapes and analyst-renamed symbols from `rename_symbol`.",
            schema_obj(
                vec![
                    (
                        "session_id",
                        prop_str("Opaque session identifier returned by `eval_session_open`."),
                    ),
                    (
                        "method",
                        prop_str(
                            "Full DEX method descriptor (e.g. `La/b/Foo;->decrypt(Ljava/lang/String;)Ljava/lang/String;`; supports `\\uXXXX` escapes and analyst-renamed symbols). Provide either `method` or `class` + `name`.",
                        ),
                    ),
                    (
                        "class",
                        prop_str(
                            "Target class DEX descriptor (`La/b/Foo;`), dotted Java name (`a.b.Foo`), `\\uXXXX`-escaped name, or analyst-renamed class name when resolving by `class` + `name`.",
                        ),
                    ),
                    (
                        "name",
                        prop_str(
                            "Target method name (e.g. `decrypt`, `\\u0435ay`, or analyst-assigned rename) when resolving by `class` + `name`.",
                        ),
                    ),
                    (
                        "descriptor",
                        prop_str(
                            "Optional method prototype descriptor (e.g. `(Ljava/lang/String;)Ljava/lang/String;`) to disambiguate overloaded methods when using `class` + `name`.",
                        ),
                    ),
                    ("args", prop_eval_args()),
                    ("mocks", prop_eval_mocks()),
                    (
                        "max_fuel",
                        prop_int_range(
                            "Maximum execution fuel budget for this call (default: 100000; no upper limit).",
                            1,
                            i64::MAX,
                        ),
                    ),
                    (
                        "max_depth",
                        prop_int_range(
                            "Maximum call-stack depth for this call (default: 32, max: 64).",
                            1,
                            MAX_EVAL_DEPTH as i64,
                        ),
                    ),
                    (
                        "use_jdk_helper",
                        prop_bool(
                            "Allow delegating allowlisted pure JDK calls to the sandboxed JVM helper (default: true).",
                        ),
                    ),
                    (
                        "trace_calls",
                        prop_bool(
                            "Record an execution call trace in the response (default: false; auto-enabled when any trace filter/limit is provided unless explicitly false).",
                        ),
                    ),
                    ("trace_limit", prop_eval_trace_limit()),
                    (
                        "trace_program_only",
                        prop_bool(
                            "When true, only record calls targeting program/overlay DEX methods before consuming trace_limit (default: false). Implies trace_calls unless explicitly false.",
                        ),
                    ),
                    ("trace_include", prop_eval_trace_include()),
                    ("trace_exclude", prop_eval_trace_exclude()),
                    ("caller", prop_eval_caller()),
                    ("capture_calls", prop_eval_capture_calls()),
                    ("http_mocks", prop_eval_http_mocks()),
                ],
                &["session_id"],
            ),
            annotations_mutating_non_idempotent(),
        ),
        tool_def(
            "eval_session_close",
            "Close an open persistent evaluation session created by `eval_session_open`, releasing its heap, JVM helper, and native emulator resources and returning final call/fuel statistics and captured artifacts/events.",
            schema_obj(
                vec![(
                    "session_id",
                    prop_str("Opaque session identifier returned by `eval_session_open`."),
                )],
                &["session_id"],
            ),
            annotations_mutating(),
        ),
    ]
}

fn tool_def(
    name: &str,
    description: &str,
    input_schema: JsonValue,
    annotations: JsonValue,
) -> JsonValue {
    JsonValue::object([
        ("name", JsonValue::str(name)),
        ("description", JsonValue::str(description)),
        ("inputSchema", input_schema),
        ("annotations", annotations),
    ])
}

fn annotations_readonly() -> JsonValue {
    JsonValue::object([
        ("readOnlyHint", JsonValue::Bool(true)),
        ("destructiveHint", JsonValue::Bool(false)),
        ("idempotentHint", JsonValue::Bool(true)),
        ("openWorldHint", JsonValue::Bool(false)),
    ])
}

fn annotations_readonly_non_idempotent() -> JsonValue {
    JsonValue::object([
        ("readOnlyHint", JsonValue::Bool(true)),
        ("destructiveHint", JsonValue::Bool(false)),
        ("idempotentHint", JsonValue::Bool(false)),
        ("openWorldHint", JsonValue::Bool(false)),
    ])
}

fn annotations_mutating() -> JsonValue {
    JsonValue::object([
        ("readOnlyHint", JsonValue::Bool(false)),
        ("destructiveHint", JsonValue::Bool(false)),
        ("idempotentHint", JsonValue::Bool(true)),
        ("openWorldHint", JsonValue::Bool(false)),
    ])
}

fn annotations_mutating_non_idempotent() -> JsonValue {
    JsonValue::object([
        ("readOnlyHint", JsonValue::Bool(false)),
        ("destructiveHint", JsonValue::Bool(false)),
        ("idempotentHint", JsonValue::Bool(false)),
        ("openWorldHint", JsonValue::Bool(false)),
    ])
}

fn schema_obj(properties: Vec<(&str, JsonValue)>, required: &[&str]) -> JsonValue {
    let mut members = vec![
        ("type".to_owned(), JsonValue::str("object")),
        ("properties".to_owned(), JsonValue::object(properties)),
        ("additionalProperties".to_owned(), JsonValue::Bool(false)),
    ];
    if !required.is_empty() {
        members.push(("required".to_owned(), JsonValue::strs(required)));
    }
    JsonValue::Object(members)
}

fn prop_project_id() -> JsonValue {
    prop_str("Optional 16-hex project_id. Omissible when exactly one project is open.")
}

fn prop_ignore_filters() -> JsonValue {
    prop_bool("Bypass active project package filters for this query (default: false).")
}

fn prop_str(desc: &str) -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("string")),
        ("description", JsonValue::str(desc)),
    ])
}

fn prop_int_or_str(desc: &str) -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::strs(["integer", "string"])),
        ("description", JsonValue::str(desc)),
    ])
}

fn prop_number(desc: &str) -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("number")),
        ("description", JsonValue::str(desc)),
    ])
}

fn prop_number_min(desc: &str, minimum: i64) -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("number")),
        ("description", JsonValue::str(desc)),
        ("minimum", JsonValue::int(minimum)),
    ])
}

fn prop_str_or_str_array(desc: &str) -> JsonValue {
    JsonValue::object([
        (
            "oneOf",
            JsonValue::Array(vec![
                JsonValue::object([("type", JsonValue::str("string"))]),
                JsonValue::object([
                    ("type", JsonValue::str("array")),
                    (
                        "items",
                        JsonValue::object([("type", JsonValue::str("string"))]),
                    ),
                ]),
            ]),
        ),
        ("description", JsonValue::str(desc)),
    ])
}

fn prop_bool(desc: &str) -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("boolean")),
        ("description", JsonValue::str(desc)),
    ])
}

fn prop_enum(desc: &str, values: &[&str]) -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("string")),
        ("description", JsonValue::str(desc)),
        ("enum", JsonValue::strs(values)),
    ])
}

fn prop_int_min(desc: &str, minimum: i64) -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("integer")),
        ("description", JsonValue::str(desc)),
        ("minimum", JsonValue::int(minimum)),
    ])
}

fn prop_int_range(desc: &str, minimum: i64, maximum: i64) -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("integer")),
        ("description", JsonValue::str(desc)),
        ("minimum", JsonValue::int(minimum)),
        ("maximum", JsonValue::int(maximum)),
    ])
}

fn prop_str_array(desc: &str) -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("array")),
        ("description", JsonValue::str(desc)),
        (
            "items",
            JsonValue::object([("type", JsonValue::str("string"))]),
        ),
    ])
}

fn prop_str_map(desc: &str) -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("object")),
        ("description", JsonValue::str(desc)),
        (
            "additionalProperties",
            JsonValue::object([("type", JsonValue::str("string"))]),
        ),
    ])
}

fn prop_eval_args() -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("array")),
        (
            "description",
            JsonValue::str(
                "Method arguments in declaration order (receiver first for instance methods; max 64). Supports JSON primitives, typed scalar/array objects, and canonical `dexrs-plugin` scalar/array wire objects.",
            ),
        ),
    ])
}

fn prop_eval_mocks() -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("array")),
        (
            "description",
            JsonValue::str(
                "Optional member mocks (`{\"class\":\"L...;\",\"name\":\"...\",\"descriptor\":\"...\",\"return\":<arg>}`). Supports `\\uXXXX` escapes in `class`, `name`, and `descriptor`.",
            ),
        ),
        (
            "items",
            JsonValue::object([
                ("type", JsonValue::str("object")),
                (
                    "properties",
                    JsonValue::object([
                        ("class", prop_str("Declaring class descriptor (`L...;`).")),
                        ("name", prop_str("Method or field name.")),
                        (
                            "descriptor",
                            prop_str(
                                "Method prototype descriptor (`(...)...`) or field type descriptor.",
                            ),
                        ),
                        (
                            "return",
                            JsonValue::object([(
                                "description",
                                JsonValue::str(
                                    "Mock return/field value using the same argument encoding as `args`.",
                                ),
                            )]),
                        ),
                    ]),
                ),
                (
                    "required",
                    JsonValue::strs(["class", "name", "descriptor", "return"]),
                ),
            ]),
        ),
    ])
}

fn prop_eval_wires() -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("array")),
        (
            "description",
            JsonValue::str(
                "Optional declarative method redirects (max 64) applied without mutating target bytecode: `{\"target\":\"Lcls;->m(D)R\",\"replacement\":\"Lprobe/K;->impl(D)R\"}` or structured fields. Supports `\\uXXXX` Unicode escapes.",
            ),
        ),
        (
            "items",
            JsonValue::object([("type", JsonValue::str("object"))]),
        ),
    ])
}

fn prop_eval_overlays() -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("array")),
        (
            "description",
            JsonValue::str(
                "Optional non-mutating read-only overlays joined in memory alongside the target APK/DEX (max 8): `{\"dex_path\":\"...\"}`, `{\"java_path\":\"...\"}`, or `{\"filename\":\"K.java\",\"java_source\":\"...\"}` (inline Java <= 256 KiB).",
            ),
        ),
        (
            "items",
            JsonValue::object([("type", JsonValue::str("object"))]),
        ),
    ])
}

fn prop_eval_setup_calls() -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("array")),
        (
            "description",
            JsonValue::str(
                "Optional ordered setup calls (max 16) executed in the same stateful sandbox session before returning/calling. Each entry accepts `method` OR `class` + `name` (with optional `descriptor`), plus optional `args`.",
            ),
        ),
        (
            "items",
            JsonValue::object([
                ("type", JsonValue::str("object")),
                (
                    "properties",
                    JsonValue::object([
                        (
                            "method",
                            prop_str(
                                "Full DEX method descriptor (e.g. `La/b/Foo;->init()V`). Mutually exclusive with `class`/`name`/`descriptor`.",
                            ),
                        ),
                        (
                            "class",
                            prop_str(
                                "Target class DEX descriptor (`La/b/Foo;`) or dotted Java name (`a.b.Foo`).",
                            ),
                        ),
                        ("name", prop_str("Target method name.")),
                        (
                            "descriptor",
                            prop_str(
                                "Optional method prototype descriptor (e.g. `(I)V`) to disambiguate overloads.",
                            ),
                        ),
                        (
                            "args",
                            JsonValue::object([
                                ("type", JsonValue::str("array")),
                                (
                                    "description",
                                    JsonValue::str(
                                        "Arguments for the setup call using the same encoding as top-level `args`.",
                                    ),
                                ),
                            ]),
                        ),
                    ]),
                ),
                ("additionalProperties", JsonValue::Bool(false)),
            ]),
        ),
    ])
}

fn prop_eval_trace_limit() -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::strs(["integer", "null"])),
        ("minimum", JsonValue::int(0)),
        (
            "description",
            JsonValue::str(
                "Maximum call-trace entries recorded (default: 8192; 0 or null = unlimited on local sessions, bounded only by max_fuel). Implies trace_calls unless explicitly false.",
            ),
        ),
    ])
}

fn prop_eval_trace_include() -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("array")),
        (
            "items",
            JsonValue::object([("type", JsonValue::str("string"))]),
        ),
        ("maxItems", JsonValue::int(32)),
        (
            "description",
            JsonValue::str(
                "Optional substring include patterns (<= 32; OR-matched against DEX method descriptor or dotted class name) applied before consuming trace_limit. Implies trace_calls unless explicitly false.",
            ),
        ),
    ])
}

fn prop_eval_trace_exclude() -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("array")),
        (
            "items",
            JsonValue::object([("type", JsonValue::str("string"))]),
        ),
        ("maxItems", JsonValue::int(32)),
        (
            "description",
            JsonValue::str(
                "Optional substring exclude patterns (<= 32; wins over trace_include) applied before consuming trace_limit. Implies trace_calls unless explicitly false.",
            ),
        ),
    ])
}

fn prop_eval_caller() -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("object")),
        (
            "description",
            JsonValue::str(
                "Optional synthetic caller frame (`{\"class\":\"com.example.Main\",\"method\":\"onCreate\",\"file\":\"Main.java\",\"line\":1}`).",
            ),
        ),
        (
            "properties",
            JsonValue::object([
                ("class", prop_str("Binary caller class name.")),
                ("method", prop_str("Caller method name.")),
                ("file", prop_str("Optional source file name.")),
                (
                    "line",
                    prop_int_min("Optional 1-based line number (or -1).", -1),
                ),
            ]),
        ),
        ("required", JsonValue::strs(["class", "method"])),
    ])
}

fn prop_eval_capture_calls() -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("array")),
        (
            "items",
            JsonValue::object([("type", JsonValue::str("string"))]),
        ),
        ("maxItems", JsonValue::int(32)),
        (
            "description",
            JsonValue::str(
                "Optional method descriptor/substring patterns (<= 32; supports `\\uXXXX` escapes) whose arguments and return values are tapped into `captured_events` as `call_capture` records.",
            ),
        ),
    ])
}

fn prop_eval_http_mocks() -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("array")),
        ("maxItems", JsonValue::int(32)),
        (
            "description",
            JsonValue::str(
                "Optional canned offline HTTP responses (<= 32) matched by `url_prefix` when sandboxed code reads from `HttpURLConnection.getInputStream()`: `{url_prefix?, status?: 100..=599 (default 200), body?: string | body_base64?: string}` (<= 256 KiB).",
            ),
        ),
        (
            "items",
            JsonValue::object([
                ("type", JsonValue::str("object")),
                (
                    "properties",
                    JsonValue::object([
                        (
                            "url_prefix",
                            prop_str(
                                "URL prefix or substring to match (defaults to `\"\"` matching any URL).",
                            ),
                        ),
                        (
                            "status",
                            prop_int_range("HTTP status code (default: 200).", 100, 599),
                        ),
                        (
                            "body",
                            prop_str(
                                "UTF-8 response body text (<= 256 KiB; mutually exclusive with `body_base64`).",
                            ),
                        ),
                        (
                            "body_base64",
                            prop_str(
                                "RFC 4648 Base64-encoded binary response body (<= 256 KiB decoded; mutually exclusive with `body`).",
                            ),
                        ),
                    ]),
                ),
                ("additionalProperties", JsonValue::Bool(false)),
            ]),
        ),
    ])
}

fn prop_eval_presets() -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("array")),
        ("maxItems", JsonValue::int(16)),
        (
            "description",
            JsonValue::str(
                "Composable environment preset bundles (`clean-device`, `root-clean`, `telemetry-noop`, `net-offline`, `all-permissions`, `dexguard`). Explicit `device`, `max_fuel`, `mocks`, `http_mocks`, and `vfs_seeds` override preset defaults.",
            ),
        ),
        (
            "items",
            prop_enum(
                "Preset bundle name.",
                &[
                    "clean-device",
                    "root-clean",
                    "telemetry-noop",
                    "net-offline",
                    "all-permissions",
                    "dexguard",
                ],
            ),
        ),
    ])
}

fn prop_eval_wildcard_mocks() -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("array")),
        ("maxItems", JsonValue::int(64)),
        (
            "items",
            JsonValue::object([("type", JsonValue::str("string"))]),
        ),
        (
            "description",
            JsonValue::str(
                "Optional class/package wildcard noop patterns (<= 64; e.g. `\"io.sentry.**\"`, `\"com.foo.Bar.*\"`) returning default zero/false/null/void without executing the target method.",
            ),
        ),
    ])
}

fn prop_eval_vfs_seeds() -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::str("object")),
        (
            "description",
            JsonValue::str(
                "Optional initial VFS overrides mapping absolute Android paths (`\"/...\"`, <= 64 entries) to UTF-8 text string, `{\"text\":\"...\"}`, `{\"base64\":\"...\"}` (<= 256 KiB each, 2 MiB total), or `null` to hide/whiteout a path (e.g. `{\"/system/bin/su\": null}`). Shared across Java and `runidbg` when `use_runidbg` is enabled.",
            ),
        ),
    ])
}

fn prop_eval_package_override() -> JsonValue {
    prop_str(
        "Optional Android package name override (e.g. `com.example.app`), used for `Context.getPackageName()`, `/data/user/0/<pkg>`, and `/data/data/<pkg>` canonicalization across Java and `runidbg`.",
    )
}

// ---------------------------------------------------------------------------
// Strict JSON argument extraction helpers (schema violations -> -32602)
// ---------------------------------------------------------------------------

pub(crate) fn invalid_params(msg: impl Into<String>) -> RpcErrorObject {
    RpcErrorObject::new(INVALID_PARAMS, msg)
}

pub(crate) fn req_str(args: &JsonValue, key: &str) -> Result<String, RpcErrorObject> {
    let val = args
        .get(key)
        .ok_or_else(|| invalid_params(format!("missing required string argument `{key}`")))?;
    val.as_string()
        .ok_or_else(|| invalid_params(format!("argument `{key}` must be a string")))
}

pub(crate) fn opt_str(args: &JsonValue, key: &str) -> Result<Option<String>, RpcErrorObject> {
    match args.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(v) => v
            .as_string()
            .map(Some)
            .ok_or_else(|| invalid_params(format!("argument `{key}` must be a string"))),
    }
}

pub(crate) fn opt_bool(args: &JsonValue, key: &str) -> Result<Option<bool>, RpcErrorObject> {
    match args.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(v) => v
            .as_bool()
            .map(Some)
            .ok_or_else(|| invalid_params(format!("argument `{key}` must be a boolean"))),
    }
}

pub(crate) fn opt_usize_min(
    args: &JsonValue,
    key: &str,
    min: usize,
) -> Result<Option<usize>, RpcErrorObject> {
    match args.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(v) => {
            let n = v
                .as_i64()
                .ok_or_else(|| invalid_params(format!("argument `{key}` must be an integer")))?;
            if n < min as i64 {
                return Err(invalid_params(format!(
                    "argument `{key}` must be >= {min}, got {n}"
                )));
            }
            usize::try_from(n)
                .map(Some)
                .map_err(|_| invalid_params(format!("argument `{key}` integer `{n}` out of range")))
        }
    }
}

pub(crate) fn opt_usize_clamped(
    args: &JsonValue,
    key: &str,
    default: usize,
    min: usize,
    max: usize,
) -> Result<usize, RpcErrorObject> {
    match opt_usize_min(args, key, min)? {
        None => Ok(default),
        Some(v) => Ok(v.min(max)),
    }
}

pub(crate) fn opt_u64_clamped(
    args: &JsonValue,
    key: &str,
    default: u64,
    min: u64,
    max: u64,
) -> Result<u64, RpcErrorObject> {
    match args.get(key) {
        None | Some(JsonValue::Null) => Ok(default),
        Some(v) => {
            let n = v
                .as_i64()
                .ok_or_else(|| invalid_params(format!("argument `{key}` must be an integer")))?;
            if n < 0 || (n as u64) < min {
                return Err(invalid_params(format!(
                    "argument `{key}` must be >= {min}, got {n}"
                )));
            }
            Ok((n as u64).min(max))
        }
    }
}

pub(crate) fn opt_str_vec(args: &JsonValue, key: &str) -> Result<Vec<String>, RpcErrorObject> {
    Ok(opt_str_vec_opt(args, key)?.unwrap_or_default())
}

pub(crate) fn opt_str_vec_opt(
    args: &JsonValue,
    key: &str,
) -> Result<Option<Vec<String>>, RpcErrorObject> {
    match args.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(v) if v.is_array() => {
            let mut out = Vec::with_capacity(v.items().len());
            for item in v.items() {
                let s = item.as_string().ok_or_else(|| {
                    invalid_params(format!("every element of `{key}` must be a string"))
                })?;
                out.push(s);
            }
            Ok(Some(out))
        }
        Some(_) => Err(invalid_params(format!(
            "argument `{key}` must be an array of strings"
        ))),
    }
}

pub(crate) fn req_str_or_str_vec(
    args: &JsonValue,
    key: &str,
) -> Result<Vec<String>, RpcErrorObject> {
    let val = args
        .get(key)
        .filter(|v| !v.is_null())
        .ok_or_else(|| invalid_params(format!("missing required argument `{key}`")))?;
    if let Some(s) = val.as_string() {
        return Ok(vec![s]);
    }
    if val.is_array() {
        let mut out = Vec::with_capacity(val.items().len());
        for item in val.items() {
            let s = item.as_string().ok_or_else(|| {
                invalid_params(format!("every element of `{key}` must be a string"))
            })?;
            out.push(s);
        }
        return Ok(out);
    }
    Err(invalid_params(format!(
        "argument `{key}` must be a string or an array of strings"
    )))
}

pub(crate) fn opt_i64_or_str(args: &JsonValue, key: &str) -> Result<Option<i64>, RpcErrorObject> {
    match args.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::Number(raw)) => {
            if let Ok(v) = raw.parse::<i64>() {
                return Ok(Some(v));
            }
            if let Ok(u) = raw.parse::<u64>() {
                return Ok(Some(i64::from_ne_bytes(u.to_ne_bytes())));
            }
            Err(invalid_params(format!(
                "argument `{key}` must be a 64-bit integer, got `{raw}`"
            )))
        }
        Some(v) => {
            let Some(s) = v.as_string() else {
                return Err(invalid_params(format!(
                    "argument `{key}` must be an integer or decimal/hex string"
                )));
            };
            parse_i64_str(&s, key).map(Some)
        }
    }
}

fn parse_i64_str(raw: &str, key: &str) -> Result<i64, RpcErrorObject> {
    let cleaned: String = raw.trim().chars().filter(|&c| c != '_').collect();
    if cleaned.is_empty() {
        return Err(invalid_params(format!(
            "argument `{key}` integer string cannot be empty"
        )));
    }
    let (neg, rest) = if let Some(r) = cleaned.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = cleaned.strip_prefix('+') {
        (false, r)
    } else {
        (false, cleaned.as_str())
    };
    if let Some(hex) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
        if hex.is_empty() {
            return Err(invalid_params(format!(
                "argument `{key}` has invalid hex integer `{raw}`"
            )));
        }
        let mag = u64::from_str_radix(hex, 16).map_err(|_| {
            invalid_params(format!("argument `{key}` has invalid hex integer `{raw}`"))
        })?;
        if neg {
            if mag == (1u64 << 63) {
                return Ok(i64::MIN);
            }
            let signed = i64::try_from(mag).map_err(|_| {
                invalid_params(format!(
                    "argument `{key}` hex integer `{raw}` out of i64 range"
                ))
            })?;
            return Ok(-signed);
        }
        return Ok(i64::from_ne_bytes(mag.to_ne_bytes()));
    }
    cleaned.parse::<i64>().or_else(|_| {
        if !neg {
            if let Ok(u) = rest.parse::<u64>() {
                return Ok(i64::from_ne_bytes(u.to_ne_bytes()));
            }
        }
        Err(invalid_params(format!(
            "argument `{key}` has invalid integer `{raw}`"
        )))
    })
}

pub(crate) fn opt_f64(args: &JsonValue, key: &str) -> Result<Option<f64>, RpcErrorObject> {
    match args.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::Number(raw)) => {
            let v = raw.parse::<f64>().map_err(|_| {
                invalid_params(format!(
                    "argument `{key}` must be a finite number, got `{raw}`"
                ))
            })?;
            if !v.is_finite() {
                return Err(invalid_params(format!(
                    "argument `{key}` must be a finite number"
                )));
            }
            Ok(Some(v))
        }
        Some(_) => Err(invalid_params(format!("argument `{key}` must be a number"))),
    }
}

pub(crate) fn opt_plugin_options(
    args: &JsonValue,
    key: &str,
) -> Result<Vec<(String, String)>, RpcErrorObject> {
    match args.get(key) {
        None | Some(JsonValue::Null) => Ok(Vec::new()),
        Some(JsonValue::Object(members)) => {
            let mut out = Vec::with_capacity(members.len());
            for (k, v) in members {
                let val = v
                    .as_string()
                    .ok_or_else(|| invalid_params(format!("`{key}.{k}` must be a string")))?;
                out.push((k.clone(), val));
            }
            Ok(out)
        }
        Some(v) if v.is_array() => {
            let mut out = Vec::with_capacity(v.items().len());
            for item in v.items() {
                let s = item.as_string().ok_or_else(|| {
                    invalid_params(format!("`{key}` entries must be `key=value` strings"))
                })?;
                let Some((k, val)) = s.split_once('=') else {
                    return Err(invalid_params(format!(
                        "`{key}` entry `{s}` must be formatted as `key=value`"
                    )));
                };
                out.push((k.to_owned(), val.to_owned()));
            }
            Ok(out)
        }
        Some(_) => Err(invalid_params(format!(
            "argument `{key}` must be an object mapping option keys to string values"
        ))),
    }
}

/// Wraps a JSON payload into an MCP `tools/call` success result.
#[must_use]
pub(crate) fn tool_ok(payload: &JsonValue) -> JsonValue {
    JsonValue::object([
        (
            "content",
            JsonValue::Array(vec![JsonValue::object([
                ("type", JsonValue::str("text")),
                ("text", JsonValue::str(&payload.to_json())),
            ])]),
        ),
        ("isError", JsonValue::Bool(false)),
    ])
}

/// Wraps an actionable domain error message into an MCP `tools/call` error result (`isError: true`).
#[must_use]
pub(crate) fn tool_err(message: impl AsRef<str>) -> JsonValue {
    JsonValue::object([
        (
            "content",
            JsonValue::Array(vec![JsonValue::object([
                ("type", JsonValue::str("text")),
                ("text", JsonValue::str(message.as_ref())),
            ])]),
        ),
        ("isError", JsonValue::Bool(true)),
    ])
}

/// Formats a [`u64`] cleanly as a JSON number.
#[must_use]
pub(crate) fn json_u64(v: u64) -> JsonValue {
    JsonValue::Number(v.to_string())
}

/// Formats a [`usize`] cleanly as a JSON number.
#[must_use]
pub(crate) fn json_usize(v: usize) -> JsonValue {
    JsonValue::Number(v.to_string())
}

/// Returns the exact set of argument keys permitted by the tool's `inputSchema`
/// (`additionalProperties: false`), or `None` for an unknown tool name.
#[must_use]
pub(crate) fn allowed_tool_keys(name: &str) -> Option<&'static [&'static str]> {
    match name {
        "open_project" => Some(&[
            "path",
            "target",
            "plugins",
            "plugin_options",
            "verify",
            "project_file",
        ]),
        "list_projects" => Some(&[]),
        "close_project" | "get_filters" | "get_edits" => Some(&["project_id"]),
        "get_apk_info" => Some(&["project_id", "include_archive_entries", "limit", "cursor"]),
        "list_packages" => Some(&[
            "project_id",
            "prefix",
            "depth",
            "ignore_filters",
            "limit",
            "cursor",
        ]),
        "list_classes" => Some(&[
            "project_id",
            "package",
            "query",
            "superclass",
            "implements",
            "has_kotlin",
            "is_native",
            "ignore_filters",
            "limit",
            "cursor",
        ]),
        "get_class_outline" => Some(&["project_id", "class"]),
        "decompile_class" => Some(&[
            "project_id",
            "class",
            "target",
            "no_tidy",
            "line_start",
            "line_limit",
        ]),
        "decompile_method" => Some(&["project_id", "method", "target", "no_tidy"]),
        "disassemble_method" => Some(&["project_id", "method", "format"]),
        "search_symbols" => Some(&[
            "project_id",
            "query",
            "kind",
            "ignore_filters",
            "limit",
            "cursor",
        ]),
        "search_strings" => Some(&[
            "project_id",
            "query",
            "match_mode",
            "case_sensitive",
            "include_decrypted",
            "ignore_filters",
            "limit",
            "cursor",
        ]),
        "get_xrefs" => Some(&[
            "project_id",
            "target",
            "direction",
            "include_overrides",
            "limit",
            "cursor",
        ]),
        "get_call_graph" => Some(&["project_id", "method", "direction", "depth", "max_nodes"]),
        "get_type_hierarchy" => Some(&["project_id", "class", "direction", "depth", "max_nodes"]),
        "find_fallbacks" => Some(&[
            "project_id",
            "scope",
            "package",
            "reason",
            "tier",
            "limit",
            "cursor",
        ]),
        "rename_symbol" => Some(&["project_id", "kind", "target", "new_name"]),
        "set_comment" => Some(&["project_id", "kind", "target", "text"]),
        "set_filters" => Some(&[
            "project_id",
            "active_presets",
            "include",
            "exclude",
            "toggle_preset",
            "add_exclude_package",
            "exact_only",
            "reset",
        ]),
        "search_constants" => Some(&[
            "project_id",
            "value",
            "min",
            "max",
            "float32",
            "float64",
            "epsilon",
            "hex",
            "ignore_filters",
            "limit",
            "cursor",
        ]),
        "find_calls" => Some(&[
            "project_id",
            "class_pattern",
            "method_pattern",
            "proto_pattern",
            "ignore_filters",
            "limit",
            "cursor",
        ]),
        "find_call_path" => Some(&[
            "project_id",
            "from",
            "to",
            "max_depth",
            "max_visited",
            "max_paths",
            "include_overrides",
            "ignore_filters",
        ]),
        "import_mappings" => Some(&["project_id", "path", "content", "format", "overwrite"]),
        "export_mappings" => Some(&["project_id", "format"]),
        "read_archive_entry" => Some(&["project_id", "entry", "encoding", "max_bytes"]),
        "resolve_resource" => Some(&[
            "project_id",
            "id",
            "type_filter",
            "query",
            "limit",
            "cursor",
        ]),
        "eval_method" => Some(&[
            "project_id",
            "project",
            "method",
            "class",
            "name",
            "descriptor",
            "args",
            "mocks",
            "max_fuel",
            "max_depth",
            "use_jdk_helper",
            "min_sdk",
            "silent_logging",
            "wires",
            "overlays",
            "device",
            "use_runidbg",
            "runidbg_path",
            "setup_calls",
            "trace_calls",
            "trace_limit",
            "trace_program_only",
            "trace_include",
            "trace_exclude",
            "caller",
            "capture_calls",
            "http_mocks",
            "presets",
            "wildcard_mocks",
            "vfs_seeds",
            "package_override",
        ]),
        "eval_session_open" => Some(&[
            "project_id",
            "project",
            "min_sdk",
            "silent_logging",
            "mocks",
            "wires",
            "overlays",
            "device",
            "use_runidbg",
            "runidbg_path",
            "setup_calls",
            "capture_calls",
            "http_mocks",
            "presets",
            "wildcard_mocks",
            "vfs_seeds",
            "package_override",
        ]),
        "eval_session_call" => Some(&[
            "session_id",
            "method",
            "class",
            "name",
            "descriptor",
            "args",
            "mocks",
            "max_fuel",
            "max_depth",
            "use_jdk_helper",
            "trace_calls",
            "trace_limit",
            "trace_program_only",
            "trace_include",
            "trace_exclude",
            "caller",
            "capture_calls",
            "http_mocks",
        ]),
        "eval_session_close" => Some(&["session_id"]),
        _ => None,
    }
}

/// Validates that `args` contains only keys present in `allowed`, enforcing
/// `additionalProperties: false` across every tool schema with `-32602 Invalid params`.
pub(crate) fn reject_unknown_keys(
    args: &JsonValue,
    tool_name: &str,
    allowed: &[&str],
) -> Result<(), RpcErrorObject> {
    if let JsonValue::Object(members) = args {
        for (key, _) in members {
            if !allowed.contains(&key.as_str()) {
                return Err(invalid_params(format!(
                    "unknown argument `{key}` for tool `{tool_name}`"
                )));
            }
        }
    }
    Ok(())
}

/// Formats a [`dexrs_model::CodeUnit`] as `"0x0000"`.
#[must_use]
pub(crate) fn format_code_unit(cu: dexrs_model::CodeUnit) -> String {
    format!("0x{:04x}", cu.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_tool_keys_match_input_schema_properties() {
        let defs = tool_definitions();
        assert_eq!(defs.len(), 32);
        for def in &defs {
            let name = def.get("name").and_then(JsonValue::as_string).unwrap();
            let allowed = allowed_tool_keys(&name)
                .unwrap_or_else(|| panic!("missing allowed_tool_keys entry for `{name}`"));
            let props = def
                .get("inputSchema")
                .and_then(|s| s.get("properties"))
                .unwrap();
            let JsonValue::Object(members) = props else {
                panic!("inputSchema.properties for `{name}` must be an object");
            };
            let schema_keys: Vec<&str> = members.iter().map(|(k, _)| k.as_str()).collect();
            assert_eq!(
                allowed,
                schema_keys.as_slice(),
                "allowed_tool_keys drifted from schema for `{name}`"
            );
        }
    }

    #[test]
    fn opt_i64_or_str_parses_decimal_and_hex() {
        let obj = |v: JsonValue| JsonValue::object([("value", v)]);
        assert_eq!(
            opt_i64_or_str(&obj(JsonValue::int(42)), "value").unwrap(),
            Some(42)
        );
        assert_eq!(
            opt_i64_or_str(&obj(JsonValue::int(-1)), "value").unwrap(),
            Some(-1)
        );
        assert_eq!(
            opt_i64_or_str(&obj(JsonValue::str("0x67452301")), "value").unwrap(),
            Some(0x6745_2301)
        );
        assert_eq!(
            opt_i64_or_str(&obj(JsonValue::str("0xCAFEBABE")), "value").unwrap(),
            Some(0xCAFE_BABE_i64)
        );
        assert_eq!(
            opt_i64_or_str(&obj(JsonValue::str("-0x10")), "value").unwrap(),
            Some(-16)
        );
        assert_eq!(
            opt_i64_or_str(&obj(JsonValue::str("-0x8000000000000000")), "value").unwrap(),
            Some(i64::MIN)
        );
        assert!(opt_i64_or_str(&obj(JsonValue::str("not-a-num")), "value").is_err());
        assert!(opt_i64_or_str(&obj(JsonValue::Bool(true)), "value").is_err());
    }

    #[test]
    fn req_str_or_str_vec_handles_string_and_array() {
        let single = JsonValue::object([("from", JsonValue::str("La/B;->m()V"))]);
        assert_eq!(
            req_str_or_str_vec(&single, "from").unwrap(),
            vec!["La/B;->m()V".to_owned()]
        );
        let multi = JsonValue::object([("from", JsonValue::strs(["La/B;->m()V", "La/C;->n()V"]))]);
        assert_eq!(
            req_str_or_str_vec(&multi, "from").unwrap(),
            vec!["La/B;->m()V".to_owned(), "La/C;->n()V".to_owned()]
        );
        let bad = JsonValue::object([("from", JsonValue::int(7))]);
        assert!(req_str_or_str_vec(&bad, "from").is_err());
    }
}
