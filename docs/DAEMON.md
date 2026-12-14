# Phase 5: Daemon, Persistent Cache, LSP 3.17, and MCP

This is the contract and reference for Phase 5 of `dexrs` (`docs/ROADMAP.md`, unified under Option A — one feature-gated crate `dexrs-server`): the multi-project on-demand engine and persistent content-addressed cache (`project`, `cache`, `index`, `index_ext`, `axml`, `filter`, `mappings`, `edits`, `uri`, `line_index`, `hooks`), shared JSON-RPC 2.0 core (`rpc`), spec-compliant Language Server Protocol 3.17 server (`lsp`), Model Context Protocol `2025-03-26` server (`mcp`), persistent user edits and package filters (`.dexrs-project.json`), and CLI entry points (`dexrs lsp`, `dexrs mcp`, `dexrs serve`).

Read `docs/ARCHITECTURE.md`, `docs/DECOMPILE.md`, `docs/PLUGINS.md`, `docs/KOTLIN.md`, and `docs/VERSIONING.md` first.

## 1. Standing rules

1. **dex-rs is first a decompiler (`docs/ROADMAP.md`, N1 & Phase 5).**
   - **One separate feature-gated crate above `dexrs-decompile`.** `dexrs-server` lives strictly above `dexrs-decompile` and is gated behind Cargo feature `server` (enabled in `default` on `dexrs`, removed cleanly by `--no-default-features`). `dexrs-naming` and `dexrs-deobf` are wired only at the `dexrs` binary layer through `HookFactory`, preserving plugin neutrality. No crate at or below `dexrs-decompile` may depend on `dexrs-server`, and inside `dexrs-server` the `lsp/` and `mcp/` modules never import each other.
   - **Batch export is unchanged and never slower.** `dexrs export` and `dexrs decompile` produce byte-identical output and equal performance with the `server` feature enabled or disabled. Every additive seam below `dexrs-server` defaults to `None` / `false` with a single branch check and zero allocation when off.
   - **Dependency allowlist unchanged.** `dexrs-server` uses ONLY the workspace allowlist (`memmap2`, `miniz_oxide`, `sha2`, `rayon`) plus internal workspace crates and Rust `std` (MSRV 1.85). It carries `#![forbid(unsafe_code)]` and `#![deny(clippy::print_stdout)]` (`lsp` and `mcp` write protocol frames exclusively to their transport sink and logs to stderr).
2. **Instant startup, zero lag.**
   - Opening an APK or DEX never runs a full batch export.
   - Readiness has two non-blocking levels:
     - **Level 1 (Indexed, target `< 2.5 s` cold on 145–151 MB / 112k-class APK):** snapshot/load artifact safely, decode binary `AndroidManifest.xml` (AXML) when present, build `Program` + `xrefs` + declaration/signature reverse type index + compact symbol/string/hierarchy lookup tables. Immediately serves `workspace/symbol`, `list_packages`, `list_classes`, `get_apk_info` (including decoded `manifest`), `read_archive_entry`, `search_symbols`, `search_strings` (DEX pool, including `glob` and `regex`; `include_decrypted: true` runs on Level 2), `find_calls`, `find_call_path`, `get_xrefs`, `get_call_graph`, `get_type_hierarchy`, `get_class_outline`, `disassemble_method`, `dexrs/smali` & `dexrs/ir` (in descriptor mode; cursor mode uses Level 2), `dexrs/manifest`, and `dexrs/listPackages`.
     - **Level 2 (Planned, lazy or background):** compute base `Plan` (`StageRun`, `KotlinPlanned`, units, canonical file paths, throws, inner table, `AliasTable`, `NameEnv`). Decompiles units strictly on demand and caches each unit to memory and disk.
   - Level-1 requests execute on a dedicated **fast lane** and never block on Level-2 planning, cold `ConstantIndex::build`, or cold unit decompilation. Requests needing Level 2 or heavy scanning check cooperative cancellation (`Arc<AtomicBool>`) at every boundary.
3. **Strict multi-project isolation.**
   - Every open project has an immutable content-derived `ProjectId` (`sha256` 16-hex prefix) covering: input domain (`domain:binary` for single files & unpacked dirs — distinguished via `"unpacked-dir-v1"` in `input_sha256` — vs `domain:export-dir-with-input` / `domain:export-dir-only`, with export dirs also hashing their canonical path), canonical input content SHA-256 (for unpacked directories, sorted `(rel_path, sha256)` of every DEX/APK), framework `ClassSet` SHA-256 (computed once via `ClassSet::as_bytes()`), `--kotlin-lib` JAR SHA-256s, canonical `DecompileOptions` (`target`, `no_tidy`, `rename_short`, `compose_plain`, `verify`, `qualify_all`, `erase_class`, `force_fallback`, `budgets`), enabled plugins & plugin options (including auto-defaulted `string-decrypt.min-sdk` from binary `AndroidManifest.xml` when omitted), JVM helper identity or absence, and cache layout/format versions (`CACHE_LAYOUT_VERSION`, `CACHE_FORMAT_VERSION`).
   - Multiple APKs, DEX files, unpacked directories, or two different versions of the same APK (`v1.apk` and `v2.apk`) can be open simultaneously with zero shared symbols, URIs, caches, or sidecar edits.
   - Every materialized document lives under `<cache_root>/v1/projects/<project_id>/src/...`, mapping canonical OS path -> `(ProjectId, FileKey)` in O(1).
4. **Correctness over speed.**
   - Never hold a live `Mmap` on a user-writable input path (prevents `SIGBUS` / Rust UB if overwritten or truncated in place).
   - Never serve stale source after a user rename, comment change, mapping import, or options change.
   - Corrupted or truncated cache files return a cache miss (never an error or panic) and are atomically replaced.

## 2. Crate graph and minimal seams below `dexrs-server`

```text
dexrs              (bin)   CLI: info, dump, disasm, classset, decompile, export,
                           plugins, lsp, mcp, serve  (feature "server" gates dexrs-server)
dexrs-server               Unified server crate:
                             - uri, line_index, hooks, edits, cache, project (engine & persistence)
                             - index, index_ext (Level-1 symbols/xrefs/hierarchy + constants/calls/paths)
                             - axml (binary AndroidManifest.xml + generic binary XML decoder)
                             - arsc (lightweight resources.arsc ID -> @type/name + value resolver)
                             - filter (linear-time Thompson NFA regex engine, presets, class bitsets)
                             - mappings (ProGuard/R8, Tiny v2, and JADX JOBF import & export)
                             - rpc (shared JSON-RPC 2.0 framing, ID preservation, cancellation)
                             - lsp (LSP 3.17 server: stdio + Unix socket + live sidecar watcher)
                             - mcp (MCP 2025-03-26 server: stdio + loopback Streamable HTTP)
  └── depends on: dexrs-decompile, dexrs-smali, dexrs-lift, dexrs-insn, dexrs-ast,
                  dexrs-idioms, dexrs-ir, dexrs-model, dexrs-container, dexrs-format,
                  dexrs-json, dexrs-plugin, dexrs-verify, dexrs-structure
```

### Minimal additive seams in existing crates (zero impact when unused)

1. **`dexrs-ast`**:
   - `NameHint::User(Box<str>)` (`source_rank() == 0`, outranking `Metadata`, `DebugMetadata`, `Intrinsic`, `ToString`, and `Dex`).
   - `PrintOptions::local_nav: bool` (default `false`, separate from `PrintOptions::nav` so `nav.jsonl` stays 100% byte-identical) and `LocalNavSpan { start: u32, end: u32, method: MethodId, local: LocalId, is_decl: bool, is_param: bool, param_index: Option<u16>, def_at: Option<CodeUnit>, ty: Option<TypeId> }` on `JavaOutput` and `KotlinOutput`.
   - `UserComments` (keyed by `ClassId`, `FieldId`, `MethodId`, and `(MethodId, CodeUnit)`) passed via `PrintContext::user_comments: Option<&'a UserComments>` (default `None`, kept out of `UnitAst` and `dexrs-verify`). Both Java and Kotlin printers emit sanitized `// <line>` lines above `ClassAst`, `FieldAst`, `MethodAst`, `PropertyAst` (checking backing field + getter + setter), and matching statements (with any folded/elided offset comments emitted at the top of the method body so analyst notes never disappear).
2. **`dexrs-idioms`**:
   - `Plan::with_aliases_and_env(self, aliases: AliasTable, env: NameEnv) -> Self`.
3. **`dexrs-decompile`**:
   - `UserRenames` (classes, fields, methods, parameters `#param:<k>`, locals `#def:@0x<cu>` / `#local:<idx>`) and `DecompileOptions::user_renames: Option<Arc<UserRenames>>` (default `None`), `DecompileOptions::user_comments: Option<Arc<UserComments>>` (default `None`), and `DecompileOptions::local_nav: bool` (default `false`).
   - Applies `user_renames` in `aliases::compute` (over all targeted classes/fields/methods regardless of original name validity, with override-group closure, `resolve_renamed_fields`, and collision disambiguation) and in `finish::propose_locals` (`NameHint::User`).
   - `replan_aliases(program, base_plan, opts, hooks) -> Plan` reusing `base_plan`'s `StageRun`, `KotlinPlanned`, `decl_refs`, `units`, `throws`, `inner`, and `synthesised_ctors` via `Arc::clone` — never re-running `string-decrypt`, `throws`, or Kotlin language analysis on a user rename. (Incremental fast-path replanning in `dexrs-server` additionally avoids full-program alias walks on single-symbol renames.)
   - Public Kotlin file-group assembly and deterministic canonical file-path assignment helpers (`FileKey`, `plan_file_paths`, `can_merge_kotlin_group`, `assemble_kotlin_group`) delegating to `export.rs`'s existing logic so on-demand materialization matches `dexrs export` identically.
4. **`dexrs-plugin`**:
   - `FoldRecord::from_json` alongside existing `FoldRecord::to_json` and `FoldRoot::from_json`.
5. **No changes** in `dexrs-insn`, `dexrs-format`, `dexrs-container`, `dexrs-model`, `dexrs-ir`, `dexrs-lift`, `dexrs-types`, `dexrs-structure`, `dexrs-kotlin`, `dexrs-verify`, `dexrs-smali`, `dexrs-naming`, or `dexrs-deobf`.

## 3. Shared engine (`project`, `cache`, `index`, `index_ext`, `axml`, `filter`, `mappings`, `edits`)

### 3.1 Safe lifetime architecture (per-project stack-scoped actor)

Because `Artifact` -> `Vec<DexEntry<'a>>` -> `Dex<'b>` -> `Program<'b>` and `Hooks<'h>` use borrowed lifetimes and `dexrs-server` enforces `#![forbid(unsafe_code)]`, `ProjectManager` never stores self-referential structs:

- `ProjectManager` owns:
  - One shared `Arc<ClassSet>` inflated once from `dexrs_decompile::embedded_framework()` (reused across all projects).
  - `Arc<dyn HookFactory>` (creating per-project `Box<dyn HookSession>`).
  - `RwLock<ProjectRegistry>` mapping `ProjectId -> ProjectSlot` (persisting `ProjectSpec` metadata even if an idle project's actor is evicted past `max_resident_projects`, default 4, so subsequent requests transparently re-activate the actor rather than failing).
- Each active project runs a **supervisor thread** that owns on its stack, in order:
  1. Immutable input storage (`Vec<Artifact>` backed by owned RAM `Bytes::from_vec` for inputs `<= 64 MiB`, or `Mmap` over an immutable content-addressed blob `<cache_root>/v1/blobs/<sha256>.bin` for larger inputs — **never** `Mmap` on a live user-writable path).
  2. `entries: Vec<DexEntry<'_>>` borrowing `&artifacts`.
  3. `program: Program<'_>` borrowing `&entries` and `&*framework_arc`.
  4. `level1: Level1Index` (symbols, strings, declaration/signature reverse type index, hierarchy, cached callees) + decoded `manifest: Option<AndroidManifest>` + lazy `constant_index: OnceLock<ConstantIndex>`.
  5. `hook_session: Box<dyn HookSession>` (owning configured plugin instances + optional `JdkClient`).
  6. `plan_state: RwLock<PlanState>` (`Unplanned | Planning | Ready(Arc<ProjectPlans>) | Failed(String)`), where `ProjectPlans` holds immutable `base_plan: Plan`, active `effective_plan: Plan`, deterministic `FilePathTable`, and optional `DecryptedStringIndex`, plus a bounded `alt_plans` cache (max 4 entries) for per-buffer/per-call target and flag overrides (`decompile_with_overrides`).
  7. `unit_cache: Mutex<UnitCache>` with per-`UnitId` single-flight `Arc<(Mutex<Flight>, Condvar)>` slots (always releasing `unit_cache` lock before calling `decompile_unit` or `plan`, preventing Rayon deadlock).
  8. `recent_edits: Mutex<VecDeque<EditResult>>` (bounded revision ring) so background watchers across multiple LSP sessions never lose sidecar updates consumed by fast-lane syncs.
- Inside the supervisor thread, `std::thread::scope` spawns:
  - **Fast lane (2 threads):** Level-1 queries (`search_symbols`, `search_strings`, `list_packages`, `list_packages_tree`, `list_classes`, `get_apk_info`, `read_archive_entry`, `get_xrefs`, `get_call_graph`, `find_calls`, `find_call_path`, warm `search_constants`, `get_type_hierarchy`, `get_class_outline`, `disassemble_method`, `get_filters`, `export_mappings`) and warm cache hits — never blocked by `plan()`, cold `ConstantIndex::build`, or cold decompiles.
  - **Compute lane (bounded worker pool, default 2 threads):** background/lazy Level-2 `plan()`, `replan_aliases()`, cold `ConstantIndex::build`, cold `decompile_unit` / Kotlin group assembly, `decompile_with_overrides`, and serialized sidecar mutations (`apply_rename`, `apply_comment`, `set_filters`, `import_mappings`), checking per-request `Arc<AtomicBool>` cancellation tokens.
- `DecompileOptions::keep_stage_irs` defaults to `512` inside `dexrs-server` (bounded RAM across resident projects; `ir_of` deterministically recomputes unkept cleaned IRs on cold misses).

### 3.2 `HookFactory` and `HookSession`

```rust
pub trait HookSession: Send + Sync {
    fn hooks(&self) -> dexrs_plugin::Hooks<'_>;
    fn identity_bytes(&self) -> Vec<u8>;
}

pub trait HookFactory: Send + Sync {
    fn create(
        &self,
        plugins: &[String],
        plugin_options: &[(String, String)],
    ) -> Result<(dexrs_plugin::PluginOptions, Box<dyn HookSession>), String>;
}
```

### 3.3 Input types, discovery, and file-change detection

`ProjectSpec` accepts:
1. A single `.apk`, `.aab`, `.dex`, `.jar`, or `.zip` file.
2. An unpacked APK directory containing `*.dex` (`classes*.dex` for `discover_for_path`) or `base.apk` (and optionally `AndroidManifest.xml`, `assets/`, `res/`).
3. An existing `dexrs export` directory containing `report.json` (and optionally `nav.jsonl`), paired with its original APK/DEX (`--export <dir> --input <apk>` in LSP). Note: opening an **unpaired** `dexrs export` directory (without its backing APK/DEX binary) produces a 0-class `Program` where only `report.json`-based `dexrs/fallbacks` and `read_archive_entry` operate — full symbol, xref, smali, and decompile queries always require the binary APK/DEX (or unpacked DEX directory). Export directory keys derive from `nav.jsonl` header's `input_sha256` when present, else `SHA-256(canonical_export_root || report.json_bytes)`.

When `string-decrypt` is enabled and the caller did not explicitly pass `-P string-decrypt.min-sdk=<N>`, `open_project` safely probes the binary `AndroidManifest.xml` (via immutable snapshot blobs or bounded regular-file reads — never live-path `mmap`) and auto-defaults `string-decrypt.min-sdk` to the manifest's `minSdkVersion`.

On `open_project`, record `(canonical_input_path, len, mtime)`. Re-calling `open_project(path)` or `dexrs/reloadProject` re-`stat`s the source; if `(len, mtime)` changed and content SHA-256 differs, a fresh `ProjectId` is opened cleanly (never mutating the old snapshot in place).

Auto-discovery (`discover_for_path(path)`):
- Canonicalize `path`. If inside `<cache_root>/v1/projects/<project_id>/src/...`, read `<cache_root>/v1/projects/<project_id>/meta.json` to reload or reuse `<project_id>` even across fresh editor restarts.
- If inside an export directory (walking up for `report.json`), attach that export project automatically.
- If `path` is an `.apk`/`.dex`/`.jar`/`.zip` or an unpacked APK directory, open or reuse its `ProjectId`.

### 3.4 Persistent content-addressed disk cache and cross-process leases

Default cache root: `$DEXRS_CACHE_DIR`, else `$XDG_CACHE_HOME/dexrs`, else `~/.cache/dexrs` (Windows: `%LOCALAPPDATA%\dexrs`).

Unified layout:
```text
<cache_root>/
  v1/
    blobs/<sha256>.bin             # immutable snapshotted APK/DEX blobs (> 64 MiB)
    projects/<project_id>/
      meta.json                    # ProjectSpec, input SHA-256, tool version, last_used_unix
      .active.<pid>                # active-process lease file (refreshed periodically, removed on close)
      edits.json                   # fallback sidecar when input directory is read-only
      units/<unit_key>.dxu         # zlib-compressed binary CachedUnit DTO (magic b"DXU1" + ver + SHA-256)
      smali/<class_key>.dxs        # zlib-compressed smali with # @0x<hex> offsets (magic b"DXS1" + ver + SHA-256)
      src/<canonical_rel_path>     # materialized 0600 server-managed file:// view (written on demand)
```

Key design details:
- **Owned DTOs (`CachedUnit`):** All deserialized fields use owned `Box<str>` / `String` (never `&'static str`). Each `.dxu` stores: `text`, `SourceMap`, `NavSpans`, `LocalNavSpans`, `CachedMethodReport`s, `CachedClassReport`s, `CachedMethodVerdict`s, `CachedFold`s, and optional `CachedKotlinParts` (`KotlinUnitOutput` + `facade_simple`). `UnitAst` is NOT serialized; `LineIndex` is rebuilt on load in `< 0.2 ms`.
- **File identity (`FileKey`) & stable materialized paths:**
  - `FileKey::Unit(UnitId)` (Java or split Kotlin unit) or `FileKey::Group(GroupId)` (merged Kotlin file group).
  - Canonical relative paths under `src/` are pre-assigned deterministically in `UnitId`/`GroupId` order from the **base** (pre-user-rename) aliases, sanitizing Windows-reserved names, NTFS-unsafe chars (`< > : * ? " |`), trailing dots/spaces, case-insensitive collisions (`_<4hex>`), and path lengths > 200 bytes. Because materialized paths stay stable across user renames, open editor buffers never orphan when a class is renamed.
- **Per-unit effective edits hash:** Computed from post-resolution printed names of all symbols defined or referenced by the unit (`xrefs` ∪ `decl_refs` ∪ `added_refs`), plus `package_renames_hash(unit_package)`, plus the unit's local renames and comments.
- **Safe atomic writes & cross-process eviction:** Every write goes to `<file>.tmp.<pid>.<seq>`, flushes, and atomically `rename`s. On Windows, materialized files are normal writable (`0600` on Unix) so atomic replace never hits `PermissionDenied`. LRU eviction (default `max_cache_bytes = 2 GiB`) skips any project with a live `.active.<pid>` lease (mtime `< 5 min`), evicts `units/` and `smali/` before `src/`, and ignores concurrent `ENOENT`/`PermissionDenied`.

### 3.5 Fast Level-1 index, AXML, filters, extended queries, and mappings

Built in parallel immediately after `Program::finish` + `Program::build_xrefs`:
1. **Symbol index:** Compact lowercase/simple/descriptor tables with 64-bit ASCII character-presence prefilters and Rayon chunk scanning; case-insensitive exact, prefix, camelCase, and substring search in `< 10 ms` over 112k classes / 650k symbols.
2. **Package index & tree picker:** Aggregated `(package, class_count, kotlin_count, method_count)` for instant `list_packages`, plus `list_packages_tree` returning `visible_class_count`, `excluded`, and `partially_excluded` flags under the active package filter.
3. **Declaration & signature reverse type index:** Single parallel pass over `Program::classes()` indexing `extends`, `implements`, field types, method parameter/return types, annotations, and `try`/`catch` handler types (`< 50 ms` on 112k classes). Merged with `Program::xrefs()` for `references`, `get_xrefs`, and class-rename invalidation.
4. **String index:** Over `Program::symbols()` strings + `Program::xrefs()` string sites (with `Anomaly::XrefsTruncated` surfaced as `truncated: bool`). Supports `contains`, `prefix`, `exact`, linear-time `*`/`?` `glob`, and linear-time Thompson NFA `regex` (`<= 256 B` / `<= 512` states, zero ReDoS). Decrypted strings from `StageRun` (`MethodDeobf::folds`) are indexed automatically once Level 2 finishes.
5. **Hierarchy, entrypoints & call graph:** Subclasses, interfaces, override closures (`Program::overrides_of` / `overridden_by`), `Program::callees(m)` (with per-method memoization), Android component subclasses (`Activity`, `Service`, `BroadcastReceiver`, `ContentProvider`, `Application`), `ACC_NATIVE` JNI methods, and APK archive inventory (`lib/*/*.so`, `assets/`, `res/xml/`, etc.).
6. **Binary AXML decoder (`axml`):** Zero-dependency parser for Android binary XML (`RES_XML_TYPE`, UTF-16LE & UTF-8/MUTF-8 string pools with offset-aliasing `Arc<str>` dedup and 32 MiB decoded/output byte caps, `RES_XML_RESOURCE_MAP_TYPE` resource-ID recovery even when obfuscators strip attribute names). Serializes structured `AndroidManifest` JSON with snake_case keys (`package`, `version_code`, `version_name`, `min_sdk`, `target_sdk`, `max_sdk`, `application_name`, `debuggable`, `allow_backup`, `uses_cleartext_traffic`, `network_security_config`, `extract_native_libs`, `permissions`, `declared_permissions`, `components`, `launcher_activities`, `deep_links`, `anomalies`) and renders any binary XML file (`res/xml/network_security_config.xml`, `file_paths.xml`, layouts) to indented UTF-8 XML (`decode_axml_to_xml`).
7. **Per-package Thompson NFA regex filters (`filter`):** Zero-dependency linear-time regex engine (`MAX_REGEX_BYTES = 256`, `MAX_NFA_STATES = 512`, `MAX_REPEAT = 64`, `MAX_PATTERNS = 128`, `MAX_SAVED_PRESETS = 64`, MRU history cap `25`). Precedence: a package is allowed iff `(effective_include.is_empty() || any_include_matches(pkg)) && !any_exclude_matches(pkg)`. Built-in presets: `android_libs`, `google_gms`, `kotlin_std`, `third_party`, and `app_only` (dynamically scoped to the manifest `package`). Compiled once over distinct package names into a dense `AllowedClassBitSet` (`Vec<u64>`, zero work when unfiltered) honored by `list_packages`, `list_classes`, `search_symbols`, `search_strings`, `search_constants`, `find_calls`, `find_call_path`, and LSP `workspace/symbol` (each query tool overridable via `ignore_filters: true`).
8. **Extended RE queries (`index_ext`):**
   - **Lazy `ConstantIndex` (`search_constants`):** Built once on first use on the compute lane in parallel via `dexrs-insn::real_insns` (zero IR lifting), indexing static field initializers, `const*`/`const-wide*` immediates, all 19 integer ALU literal opcodes, `sparse-switch` keys, and `fill-array-data` / static byte array payloads (with per-method payload dedup and per-value caps at `4,096` sites). Supports exact integers (matching both unsigned 32-bit hex like `0xCAFEBABE` and sign-extended `i32` storage), integer ranges, `float32`/`float64` with optional `epsilon`, and raw `hex` byte-sequence search (e.g., AES S-boxes, magic headers).
   - **Pattern-based call search (`find_calls`):** Finds all call sites invoking methods matching optional `class_pattern`, `method_pattern`, and/or `proto_pattern` (glob or substring) across BOTH defined app methods and external Android/JDK APIs (e.g., `class_pattern: "javax.crypto.Cipher", method_pattern: "doFinal"`, or DEX descriptor glob `method_pattern: "*Cipher;->doFinal*"`).
   - **Bounded bidirectional BFS (`find_call_path`):** Finds shortest directed call path(s) between one or more `from` and `to` method descriptors, `Class->method` patterns, or class names (including external framework classes), always expanding the smaller frontier, bounded by `max_depth` (`0..=16`, default `8`), `max_visited` (`1..=200_000`, default `20_000`), `max_paths` (`1..=10`, default `1`), optional `include_overrides`, and cooperative cancellation.
9. **Symbol mapping import & export (`mappings`):** Auto-detecting parser and round-trip exporter for **ProGuard/R8** (two-pass reverse type resolution, arrays, primitives, R8 line ranges), **Tiny v2** (multi-namespace, `escaped-names`), and **JADX JOBF** (`c`/`f`/`m`), validating identifiers and external-override safety before committing atomically to `.dexrs-project.json`.

### 3.6 Persistent user edits & filters (`.dexrs-project.json`) and cross-process sync

Stored beside the input as `<input>.dexrs-project.json` (or `--project-file <path>`, falling back to `<cache_root>/v1/projects/<id>/edits.json` if the input directory is read-only). Max file size: `16 MiB`.

Schema (`schema_version: 1`; `"filters"` is optional and omitted when completely default for full backward compatibility):
```json
{
  "schema_version": 1,
  "revision": 3,
  "input_sha256": "<64-hex>",
  "renames": {
    "classes": { "La/b;": "AuthClient" },
    "fields": { "La/b;->c:Ljava/lang/String;": "apiToken" },
    "methods": { "La/b;->d(I)Z": "verifyToken" },
    "locals": {
      "La/b;->d(I)Z#param:0": "flags",
      "La/b;->d(I)Z#def:@0x000c": "retryCount"
    }
  },
  "comments": {
    "classes": { "La/b;": "Handles token refresh" },
    "methods": { "La/b;->d(I)Z": "Returns false on expired HMAC" },
    "fields": { "La/b;->c:Ljava/lang/String;": "Bearer JWT" },
    "offsets": { "La/b;->d(I)Z@0x001a": "AES-GCM tag check" }
  },
  "filters": {
    "active_presets": ["android_libs", "google_gms"],
    "include": [],
    "exclude": ["^com\\.analytics\\."],
    "saved_presets": {},
    "history": []
  }
}
```

Concurrency and safety guarantees:
- **Lockfile merge (MSRV 1.85 safe):** Mutations (`Rename`, `SetComment`, `SetFilters`, `ToggleFilterPreset`, `AddExcludePackage`, `ImportRenames`) acquire `<project_file>.lock` via `OpenOptions::new().write(true).create_new(true)` (writing `pid` + `unix_ms`, retrying up to 2 s, reclaiming stale locks `mtime > 30 s`), re-read the latest `.dexrs-project.json`, merge only the delta mutation, increment `revision`, write to `.tmp`, `sync_all()`, atomically `rename`, and delete `.lock`. Simultaneous edits from `dexrs lsp` and `dexrs mcp` never lose updates.
- **Live cross-process sync & background watcher:** Before serving unit queries or edits, `stat()` `<project_file>` (`(mtime, len)`). In addition, `dexrs lsp` runs a lightweight 1 s background watcher (`LspOptions::sidecar_poll_interval`) using revision-tracked `poll_sidecar_updates_since` so external edits from MCP or another editor session proactively reload affected open buffers (`dexrs/buffersReloaded` for `dexrsReload: true` clients, or `workspace/applyEdit` for generic clients) and trigger `workspace/*/refresh` without waiting for a client request.
- **Revert & validation:** Empty `new_name` (`""`) on `rename_symbol` reverts a user rename; non-empty names must be valid Java/Kotlin identifiers (rejecting keywords, `<init>`/`<clinit>`, and override groups containing framework/external methods). Comments are capped at `4 KiB`, split on all line breaks (`\r\n`, `\n`, `\r`, `\u{2028}`, `\u{2029}`), stripped of control/bidi chars, and every line is prefixed with `// ` so comments can never inject code.

## 4. LSP 3.17 server (`dexrs-server::lsp`)

### 4.1 Transport, framing, URIs, and lifecycle

- Entry point: `dexrs lsp [--input <apk|dex|dir>] [--export <dir>] [--target java|kotlin] [--plugins ...] [-P ...] [--verify ...] [--no-tidy] [--rename-short] [--compose-plain] [--kotlin-lib <jar>] [--project-file <path>] [--cache-dir <dir>] [--jdk <path>] [--no-jdk-helper] [--connect <socket>]`.
- Strict `Content-Length: <n>\r\n\r\n<utf8-json>` framing, bounded at `max_frame_bytes = 16 MiB`, preserving exact JSON-RPC `id` types (`integer` vs `string`).
- Strict LSP 3.17 lifecycle: pre-`initialize` requests return `-32002` (`ServerNotInitialized`); `shutdown` replies `null` and rejects further non-`exit` requests with `-32600`; `exit` exits `0` after `shutdown` else `1`.
- **UTF-16 `LineIndex`:** Every `CachedUnit` builds a `LineIndex` (`line_utf16_starts`, `line_byte_starts`) mapping flat UTF-16 `NavSpans` offsets <-> LSP `(line, character)` in `O(log lines)` with `\r\n` and EOL clamping.
- **RFC 8089 URI normalization:** `uri_to_path` decodes `file://` URIs (handling percent-encoding, `$`, spaces, Windows `file:///c%3A/...` -> uppercase `C:\...`), canonicalizes OS paths for routing & `openDocs` keys, and echoes the client's original URI in `publishDiagnostics` and `WorkspaceEdit`.
- **Server-initiated requests:** Gate `window/workDoneProgress/create` and `workspace/*/refresh` on client capabilities, track outgoing IDs, and handle client responses cleanly.
- **Concurrency & cancellation:** Reader loop handles lifecycle & `$/cancelRequest` immediately; queries run on a bounded worker pool checking `Arc<AtomicBool>`, returning `-32800` (`RequestCancelled`) on cancel and `-32801` (`ContentModified`) if invalidated mid-flight by a rename/reload.

### 4.2 Seamless multi-project discovery, bounded navigation, and `dexrs/*` extensions

- **Auto-attachment:** Projects attach via `--input`/`--export`, `initializationOptions`, `workspaceFolders`, `workspace/didChangeWorkspaceFolders`, `dexrs/openProject`, OR automatically on `textDocument/didOpen` (discovering export dirs via `report.json`, cached `src/<project_id>/` via `meta.json`, or unpacked APK dirs).
- **Lazy `didOpen` recovery:** If `didOpen` arrives for a `<cache_root>/v1/projects/<id>/src/...` URI that is not yet materialized on disk (e.g., from an uncached `workspace/symbol` hit), immediately decompile & materialize it and populate the buffer.
- **Bounded `references` / `implementation` / hierarchy:** Rust-API `LspOptions` defaults: `max_reference_results = 250`, `max_cold_units_per_request = 32`, `max_request_ms = 1500`, `sidecar_poll_interval = 1 s`. Client `initializationOptions` / `settings.dexrs` keys: `dexrsReload` (default `false`), `inlayHints` (default `true`), `codeLens` (default `true`), `diagnostics` (default `true`). Prioritizes open docs -> cached units -> cold units (in parallel with cancel checks). Every returned `Location`/`LocationLink` (respecting `linkSupport`) exists on disk with exact UTF-16 ranges. Emits an informational notice if truncated.
- **Zero-lag `workspace/symbol`:** Advertises `workspaceSymbolProvider: { resolveProvider: true }`. Runs pure Level-1 (`< 10 ms`, 0 decompiles), respects active package filters, adds `[<apk_name>] ` prefix to `containerName` whenever `open_projects.len() > 1`; `workspaceSymbol/resolve` materializes the chosen unit and fills its exact range.
- **Clean `textDocument/rename` & `dexrs/buffersReloaded`:**
  - Persists rename to `.dexrs-project.json`, runs incremental `replan_aliases`, atomically rewrites affected **unopened** materialized files on disk.
  - For **currently open** affected buffers: generic LSP clients receive a `WorkspaceEdit` (`documentChanges` or `changes` per client capability) without conflicting disk overwrites; `dexrs.nvim` clients setting `initializationOptions.dexrsReload: true` get atomic disk rewrite + `dexrs/buffersReloaded { projectId, revision, filtersChanged, uris, files: [{ uri, relPath, text }] }` + empty `WorkspaceEdit {}` so read-only buffers reload cleanly with zero dirty state.
- **LSP 3.17 full method surface:** `textDocument/didOpen|didChange|didClose|didSave` (`textDocumentSync: Full`), `definition`, `declaration`, `typeDefinition`, `implementation`, `references`, `hover`, `documentHighlight`, `documentSymbol` (non-empty names, `selectionRange ⊆ range`), `workspace/symbol` + `workspaceSymbol/resolve`, `prepareCallHierarchy` / `incomingCalls` / `outgoingCalls`, `prepareTypeHierarchy` / `supertypes` / `subtypes`, `inlayHint`, `codeLens`, `codeAction`, `workspace/executeCommand`, `prepareRename` / `rename`, `semanticTokens/full` (single-line, sorted, non-overlapping tokens), `publishDiagnostics`.
- **Custom `dexrs/*` extensions (27 methods):**
  - **Project lifecycle:** `dexrs/openProject`, `dexrs/closeProject`, `dexrs/reloadProject`, `dexrs/listProjects`, `dexrs/status`, `dexrs/info`, `dexrs/manifest` (including resolved `networkSecurityConfigResource` & `resourceCount`), `dexrs/resolveResource`, `dexrs/searchResources`.
  - **Disassembly, IR & per-buffer views:** `dexrs/smali` (alias `dexrs/smaliTarget`), `dexrs/fromSmali`, `dexrs/ir` (SSA IR with `@<hex>` cursor line highlighting), `dexrs/reconfigureBuffer` (on-the-fly per-buffer `target`, `noTidy`, `renameShort`, `composePlain` overrides without mutating project cache), `dexrs/outline`.
  - **Navigation, search & fallbacks:** `dexrs/references` (paginated), `dexrs/referencesSupers`, `dexrs/fallbacks` (default `scope: "cached"` unless export `report.json` exists), `dexrs/searchStrings` (`contains|prefix|exact|glob|regex`, `ignoreFilters?`), `dexrs/searchConstants`, `dexrs/findCalls`, `dexrs/findCallPath`.
  - **Package tree & filters:** `dexrs/listPackages` (tree-picker metadata with `visibleClassCount`, `excluded`, `partiallyExcluded`, overall `stats`), `dexrs/getFilters`, `dexrs/setFilters`, `dexrs/togglePreset`, `dexrs/addExcludePackage`.
  - **Annotations & mappings:** `dexrs/setComment`, `dexrs/importMappings`, `dexrs/exportMappings` (always returns inline `content`, and optionally writes atomically via `O_CREAT|O_EXCL` when `path` is given).
  - **Server-to-client notification:** `dexrs/buffersReloaded { projectId, revision, filtersChanged, uris, files }`.

## 5. MCP server (`dexrs-server::mcp`, protocol `2025-03-26`)

### 5.1 Transports and protocol compliance

- Entry point: `dexrs mcp [--input <apk|dex|dir>] [--target java|kotlin] [--plugins ...] [-P ...] [--verify ...] [--no-tidy] [--rename-short] [--compose-plain] [--kotlin-lib <jar>] [--project-file <path>] [--cache-dir <dir>] [--jdk <path>] [--no-jdk-helper] [--http <127.0.0.1:port>] [--allow-remote] [--auth-token <token>] [--connect <socket>]`.
- Protocol: **MCP `2025-03-26`** (also negotiates cleanly with `2024-11-05` clients).
- **Stdio (default):** Newline-delimited JSON-RPC 2.0 (single-line JSON per frame, bounded read `max_frame_bytes = 16 MiB`, stderr-only logging, ordered barrier/fast/heavy worker pool).
- **Loopback Streamable HTTP (`--http 127.0.0.1:<port>`):**
  - `POST /mcp`: requires `Content-Type: application/json` (`415` otherwise); checks `MCP-Protocol-Version` if present (`400` if unsupported); returns `202 Accepted` (empty body) for notifications/responses and `200 OK` (`application/json`) for requests; supports JSON-RPC batch arrays capped at `max_batch_len = 32`.
  - `GET /mcp`: returns `405 Method Not Allowed` (`Allow: POST, DELETE`).
  - `DELETE /mcp`: closes session and returns `204 No Content` (`404` if unknown).
  - Sessions: 128-bit unpredictable hex `Mcp-Session-Id` generated via OS CSPRNG (Unix `/dev/urandom`, Windows entropy fallback without `unsafe`); `400` if missing post-init, `404` if unknown/evicted; `max_sessions = 64`, 30-min idle TTL.
  - Security: Refuses non-loopback bind unless `--allow-remote` + `--auth-token` are both set; in loopback mode validates `Host` (`127.0.0.1`/`localhost`/`[::1]`, `403` otherwise); under `--allow-remote`, requires a non-empty `Host` (`400` if missing); validates `Origin` when present (loopback only, `403` otherwise); 30 s read timeout, `16 KiB` max headers, `16 MiB` max body (`413`), `max_concurrent_http = 32`.
- **Supported methods:** `initialize`, `notifications/initialized`, `notifications/cancelled`, `ping`, `tools/list`, `tools/call`, `resources/list`, `resources/templates/list`, `resources/read`, `prompts/list`, `prompts/get`.
- **Ergonomics:**
  - Every tool declares MCP `2025-03-26` `annotations` (`readOnlyHint`, `destructiveHint`, `idempotentHint`, `openWorldHint`) so read-only tools execute without approval prompts in Claude Code / OpenCode.
  - Domain errors (unknown class/method, ambiguous `project_id`, invalid rename/regex, file missing) return `{ "content": [...], "isError": true }` with actionable guidance; JSON-RPC errors (`-32602`) are reserved for protocol/schema violations and unknown argument keys (`additionalProperties: false`).
  - `project_id` omission: 0 projects -> `isError` telling model to call `open_project`; 1 project -> auto-select; 2+ projects -> `isError` listing all open `{ project_id, input, target }`.
  - All class-taking tools accept both DEX descriptors (`Lcom/foo/Bar;`) and dotted names (`com.foo.Bar`).

### 5.2 MCP tool catalog (32 focused, token-bounded tools)

| Tool | Read-Only | Inputs | Output |
|---|---|---|---|
| `open_project` | No | `path`, `target?`, `plugins?`, `plugin_options?`, `verify?`, `project_file?` | `project_id`, SHA-256, DEX/class/method counts, Kotlin count, readiness state, resolved `project_file` |
| `list_projects` | Yes | `{}` | Open projects (`project_id`, input, target, plugins, cache stats) |
| `close_project` | No | `project_id` | Releases in-memory actor (disk cache & sidecar remain intact) |
| `get_apk_info` | Yes | `project_id?`, `include_archive_entries?`, `limit?`, `cursor?` | DEX entries/anomalies, decoded `manifest` (binary `AndroidManifest.xml`), `resource_count`, resolved `network_security_config_resource`, APK `.so`/asset entries, Android components, `ACC_NATIVE` JNI methods |
| `resolve_resource` | Yes | `project_id?`, `id?`, `type_filter?`, `query?`, `limit?`, `cursor?` | Resolves an Android `resources.arsc` ID (`0x7f...`) to `@type/name` + value, or searches decoded resources by type and substring |
| `read_archive_entry` | Yes | `project_id?`, `entry`, `encoding?` (`auto`\|`utf8`\|`hex`\|`base64`\|`axml`), `max_bytes?` | Bounded file read from snapshotted APK/ZIP or unpacked dir (auto-decodes binary AXML such as `res/xml/network_security_config.xml`) |
| `list_packages` | Yes | `project_id?`, `prefix?`, `depth?`, `ignore_filters?`, `limit?`, `cursor?` | Paginated package list with `class_count`, `kotlin_count`, `method_count` |
| `list_classes` | Yes | `project_id?`, `package?`, `query?`, `superclass?`, `implements?`, `has_kotlin?`, `is_native?`, `ignore_filters?`, `limit?`, `cursor?` | Paginated classes with descriptor, printed name, flags, method count |
| `get_class_outline` | Yes | `project_id?`, `class` | Superclass, interfaces, annotations, fields (+ static const values), methods (descriptor, insn count, flags, throws, param names), user comments |
| `decompile_class` | Yes | `project_id?`, `class`, `target?` (`java`\|`kotlin`), `no_tidy?`, `line_start?`, `line_limit?` | Decompiled Java/Kotlin slice (supports on-the-fly `target` override without opening a second project), path, method tiers, verifier summary, fold count |
| `decompile_method` | Yes | `project_id?`, `method`, `target?` (`java`\|`kotlin`), `no_tidy?` | Single-method decompiled code (supports on-the-fly `target` override), tier, fallback/verifier reason, fold records, user comments |
| `disassemble_method` | Yes | `project_id?`, `method`, `format?` (`smali`\|`ir`) | Exact `baksmali` smali with `# @0x<hex>` offsets, or lifted SSA IR listing |
| `search_symbols` | Yes | `project_id?`, `query`, `kind?` (`all`\|`class`\|`method`\|`field`), `ignore_filters?`, `limit?`, `cursor?` | Ranked matches across descriptors, printed names, and user aliases |
| `search_strings` | Yes | `project_id?`, `query`, `match_mode?` (`contains`\|`prefix`\|`exact`\|`glob`\|`regex`), `case_sensitive?`, `include_decrypted?`, `ignore_filters?`, `limit?`, `cursor?` | Matching DEX strings (+ decrypted strings from Level-2 `StageRun` when requested) with referencing methods & offsets |
| `search_constants` | Yes | `project_id?`, `value?`, `min?`, `max?`, `float32?`, `float64?`, `epsilon?`, `hex?`, `ignore_filters?`, `limit?`, `cursor?` | Matching integer/hex/range/float/ALU-literal/switch-key/byte-array constants with sites and offsets |
| `find_calls` | Yes | `project_id?`, `class_pattern?`, `method_pattern?`, `proto_pattern?`, `ignore_filters?`, `limit?`, `cursor?` | All invoke sites calling matching defined or external framework methods |
| `find_call_path` | Yes | `project_id?`, `from`, `to`, `max_depth?` (0..16), `max_visited?`, `max_paths?` (1..10), `include_overrides?`, `ignore_filters?` | Shortest directed call path(s) via bounded bidirectional BFS |
| `get_xrefs` | Yes | `project_id?`, `target`, `direction?` (`to`\|`from`\|`both`), `include_overrides?`, `limit?`, `cursor?` | Bytecode + declaration/signature xrefs with kinds and code-unit offsets (`truncated` flagged if `MAX_SITES` hit) |
| `get_call_graph` | Yes | `project_id?`, `method`, `direction?` (`callers`\|`callees`\|`both`), `depth?` (1..4), `max_nodes?` | Bounded cycle-safe call graph (`nodes` + `edges`) |
| `get_type_hierarchy` | Yes | `project_id?`, `class`, `direction?` (`supertypes`\|`subtypes`\|`both`), `depth?`, `max_nodes?` (1..500) | Inheritance tree and interface/abstract implementations |
| `find_fallbacks` | Yes | `project_id?`, `scope?` (`cached`\|`package`\|`all`, default `cached`), `package?`, `reason?`, `tier?`, `limit?`, `cursor?` | Paginated degraded/hollowed/verifier-rejected methods (`scanned_units`, `total_units`) |
| `get_edits` | Yes | `project_id?` | Full persisted `.dexrs-project.json` document (renames, comments, and filters) |
| `rename_symbol` | No | `project_id?`, `kind` (`class`\|`field`\|`method`\|`local`), `target`, `new_name` (`""` reverts) | Validates, persists via lockfile merge, incremental `replan_aliases`, invalidates affected units |
| `set_comment` | No | `project_id?`, `kind` (`class`\|`field`\|`method`\|`offset`), `target`, `text` (`""` deletes) | Sanitizes, persists via lockfile merge, refreshes declaring unit |
| `get_filters` | Yes | `project_id?` | Active filter config, `app_package`, `mode`, visibility `stats`, and built-in presets |
| `set_filters` | No | `project_id?`, `active_presets?`, `include?`, `exclude?`, `toggle_preset?`, `add_exclude_package?`, `exact_only?`, `reset?` | Updates & persists per-package Thompson NFA filters, returns updated `FilterState` |
| `import_mappings` | No | `project_id?`, `path?`, `content?`, `format?` (`auto`\|`proguard`\|`tiny2`\|`tiny_v2`\|`jobf`), `overwrite?` | Imports ProGuard/R8, Tiny v2, or JOBF renames into `.dexrs-project.json`, replans aliases, returns import report |
| `export_mappings` | Yes | `project_id?`, `format?` (`proguard`\|`tiny2`\|`tiny_v2`\|`jobf`) | Exports active user renames in ProGuard, Tiny v2 (`tiny_v2`), or JOBF format |
| `eval_method` | Yes | `project_id?`, `method`, `args?`, `mocks?`, `overlays?`, `wires?`, `setup_calls?`, `capture_calls?`, `http_mocks?`, `device_profile?`, `use_jdk_helper?`, `use_runidbg?`, `trace_calls?`, `trace_limit?`, `trace_include?`, `trace_exclude?`, `trace_program_only?`, `max_fuel?`, `max_depth?` | One-shot sandboxed DEX (and optional ARM64 `runidbg`) execution returning value/exception, trace, `captured_artifacts`, `captured_events`, `missing_env`, and fuel used |
| `eval_session_open` | No | `project_id?`, `overlays?`, `wires?`, `mocks?`, `http_mocks?`, `capture_calls?`, `device_profile?`, `use_jdk_helper?`, `use_runidbg?`, `max_fuel?`, `max_depth?` | Opens a persistent local sandbox eval session (`EvalSessionPool`, max 8 sessions, 10-min idle reap; disabled on remote HTTP) returning `session_id` |
| `eval_session_call` | No | `session_id`, `method`, `args?`, `trace_calls?`, `trace_limit?`, `trace_include?`, `trace_exclude?`, `trace_program_only?`, `max_fuel?`, `max_depth?` | Calls a method on an open persistent eval session preserving heap, statics, `SandboxVfs`, and `runidbg` state across turns |
| `eval_session_close` | No | `session_id` | Closes a persistent eval session and joins its worker thread cleanly |

### 5.3 MCP resources, templates, and prompts

- **Concrete resources (`resources/list`):** `dexrs://{project_id}/summary`, `dexrs://{project_id}/edits`.
- **Resource templates (`resources/templates/list`):** `dexrs://{project_id}/class/{descriptor}`, `dexrs://{project_id}/smali/{descriptor}` (accepting percent-encoded descriptors or dotted class names).
- **Prompts (`prompts/list` + `prompts/get`):** `triage_apk`, `trace_method`.

## 6. Shared daemon (`dexrs serve`)

- `dexrs serve [--lsp-socket <path>] [--mcp-socket <path>] [--http <127.0.0.1:port>] [--allow-remote] [--auth-token <token>] [--cache-dir <dir>] [--jdk <path>] [--no-jdk-helper] [--max-projects <N>]` hosts one `Arc<ProjectManager>` across separate, unambiguous listeners (no framing collision between LSP `Content-Length` and MCP NDJSON).
- Each client connection runs its own isolated `LspSession` or `McpSession`: a client sending `shutdown`/`exit` closes only its own connection, never the shared daemon.
- Unix sockets are created inside a `0700` directory (`$XDG_RUNTIME_DIR/dexrs/` or `<cache_dir>/run/` by default) with `0600` permissions, probing before unlinking stale sockets on startup.
- Standalone `dexrs lsp` and `dexrs mcp` work directly in-process with zero setup, collaborating cleanly via the shared disk cache and lock-merged `.dexrs-project.json` sidecar (with live 1 s background watch in LSP); passing `--connect <socket>` proxies transparently to `dexrs serve`.

## 7. Performance budgets and measured results

1. **Batch export neutrality:** `dexrs export` wall time and output bytes with `server` + plugin crates present vs absent match (`192/192` fixtures byte-identical, `0` diffs).
2. **Instant Level-1 open:** Budget `< 2.5 s` cold on 145–151 MB / 112k-class APK. Measured on 144.7 MiB `pl.nask.mobywatel.apk` (10 DEX, 112,887 classes, 539,184 methods): **`1.70 s`**.
3. **Interactive latency (measured on `pl.nask.mobywatel.apk` in `release-test`):**
   - `search_symbols` / `workspace/symbol` (650k symbols): **`5.51 ms`** (budget `< 10 ms`)
   - `list_packages`: **`2.38 ms`**
   - `get_xrefs`: **`0.51 ms`** (budget `< 5 ms`)
   - Cold single-unit decompile median: **`2.81 ms`** (budget `< 50 ms`)
   - Warm RAM cache lookup median: **`0.018 ms`** (budget `< 2 ms`)
   - Warm `.dxu` disk cache lookup median: **`0.11 ms`** (budget `< 2 ms`)
   - Live `rename_symbol` (incremental `replan_aliases` + targeted invalidation): **`44.74 ms`** (budget `< 50 ms`)
4. **Remaining D5 work:** `cargo bench` harness and worst-case 200 ms per-method tail profiling (`docs/DECOMPILE.md` §13.8).

## 8. Integrator notes & common gotchas

- **`dexrs/reconfigureBuffer` is stateless (use a scratch/preview buffer):** It returns `{ uri, relPath, isKotlin, target, noTidy, renameShort, composePlain, text, editsRevision }` without writing to disk or altering the LSP session's tracked buffer. Display its `text` in a scratch/split preview buffer rather than overwriting the LSP-tracked buffer in place (otherwise subsequent `hover`/`definition`/`rename` positions will still resolve against the original project-default layout).
- **Package filters (`app_only`, `search_strings`, precedence):**
  - Precedence is `(include.is_empty() || any_include_matches(pkg)) && !any_exclude_matches(pkg)`. Regexes are unanchored by default (use `^` to anchor a package prefix) and capped at `256` bytes / `512` NFA states (no lookaround or backreferences).
  - On standalone `.dex`/`.jar` files (no `AndroidManifest.xml`), `app_package` is `null` and toggling `app_only` is a harmless no-op (`mode: "unfiltered"`).
  - When any package filter is active, `search_strings` drops strings that have no referencing sites in allowed classes (including unreferenced DEX pool strings). Pass `ignore_filters: true` to search the entire string pool.
  - `get_xrefs`, `get_call_graph`, `get_type_hierarchy`, and `find_fallbacks` do not apply package filters.
- **`import_mappings` / `export_mappings` scope:** Applies simple class, field, and method renames (package renames, Tiny v2 comments/locals, and `renames.locals` are not imported/exported). Tiny v2 maps column `0` (obfuscated) to the last column (named). `overwrite` defaults to `false`; invalid identifiers and methods whose override group touches an external framework method are skipped by default (`skipInvalid: false` in LSP aborts instead).
- **`find_call_path` endpoints & filters:** `from`/`to` accept full DEX method descriptors (`Lcom/a/B;->foo(I)V`), fully-qualified `Class->method` without prototype (`java.lang.Runtime->exec`, matching all overloads), or a fully-qualified class name/descriptor (expanding to all methods of that class, including external framework classes). Package filters restrict intermediate hops only (never `from`/`to` endpoints); pass `ignore_filters: true` if a call chain may pass through an excluded library package.
- **`search_constants` semantics:** Specify exactly one query mode (`value`, `min`+`max`, `float32`, `float64`, or `hex`). First call per project builds `ConstantIndex` lazily on the compute lane. Common values (`0`, `1`, `-1`) cap at `4,096` sites (`truncated: true`). Because Dalvik `const`/`const-wide` instructions are untyped 32/64-bit bit patterns, `float32`/`float64` queries also match integer `const` instructions with the same IEEE-754 bits (e.g., `0.0` matches integer `0`). `hex` byte-sequence search scans `fill-array-data` payloads and static `byte[]` initializers (not element-by-element `aput-byte` code).
- **`read_archive_entry` discovery & caps:** Call `get_apk_info` with `include_archive_entries: true` first to discover exact entry paths. Default `max_bytes` is `256 KiB` (hard max `2 MiB`; binary XML in ZIPs allows up to `4 MiB` raw input before XML expansion). Unpacked-directory reads truncate at `max_bytes` (`truncated: true`); ZIP/APK non-XML entries exceeding `max_bytes` return an actionable size error. Under `encoding: "auto"`, binary AXML decodes to indented XML (`"axml"`), clean UTF-8 returns `"utf8"`, and binary blobs (including `resources.arsc`) return `"base64"`.
- **Shared daemon (`dexrs serve`) & `--connect`:** `--connect <socket>` on `dexrs lsp` / `dexrs mcp` is a pure transparent byte proxy and cannot be combined with `--input`, `--export`, `--target`, `--plugins`, or `--cache-dir`; open projects via MCP `open_project` or LSP `dexrs/openProject` / `initializationOptions`. Passing `--http` alone to `dexrs serve` disables the default Unix sockets unless `--lsp-socket`/`--mcp-socket` are also specified, and Unix socket parent directories must be mode `0700`.
- **Sidecar `.dexrs-project.json` in read-only directories:** In writable directories, standalone `dexrs lsp` and `dexrs mcp` targeting the same input share `<input>.dexrs-project.json` regardless of `--target`. In read-only directories, the fallback path `<cache_root>/v1/projects/<project_id>/edits.json` is scoped per `project_id` (which depends on `--target` and `--plugins`), so pass `--project-file <writable_path>` to share edits across different targets on read-only inputs.
