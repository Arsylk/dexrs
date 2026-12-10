# Changelog

All notable changes to `dexrs` are documented in this file. Release versioning and schema compatibility follow [`docs/VERSIONING.md`](docs/VERSIONING.md).

## [0.2.0] - 2026-12-10

Phase 5 (`D0–D6`): multi-project on-demand decompiler engine, persistent content-addressed disk cache, binary AXML decoder, Thompson NFA package filters, extended RE queries, ProGuard/Tiny v2/JOBF mappings, full LSP 3.17 server, MCP `2025-03-26` server, and shared multi-client daemon (`docs/DAEMON.md`).

### Highlights

- **Unified feature-gated server crate (`crates/dexrs-server`, Cargo feature `server`)**
  - Strictly layered above `dexrs-decompile` (stripped cleanly by `--no-default-features` with `192/192` fixtures byte-identical), `#![forbid(unsafe_code)]`, `#![deny(clippy::print_stdout)]`, MSRV 1.85, zero new external dependencies.
  - Multi-project stack-scoped actor engine (`ProjectManager`) with dedicated fast and compute lanes, immutable blob snapshots (never `mmap`ing live user-writable paths), LRU resident-project eviction with transparent reactivation, and atomic content-addressed `.dxu` / `.dxs` disk cache with `.active.<pid>` cross-process leases.
  - Persistent lockfile-merged `.dexrs-project.json` sidecar storing user renames (classes, fields, methods, parameters, locals), comments (classes, fields, methods, bytecode offsets), and package filters — shared live across editors and AI agents.
- **LSP 3.17 server (`dexrs lsp`)**
  - Full LSP 3.17 navigation, hover, `workspace/symbol` + `workspaceSymbol/resolve`, bounded `references`, call & type hierarchies, `semanticTokens/full`, inlay hints, code lenses, diagnostics, `prepareRename` / `rename` (both generic `WorkspaceEdit` and `dexrsReload: true` atomic disk reload), lazy `didOpen` materialization, and **27 `dexrs/*` extensions** (`dexrs/openProject`, `dexrs/smali`, `dexrs/fromSmali`, `dexrs/ir`, `dexrs/reconfigureBuffer`, `dexrs/manifest`, `dexrs/listPackages`, `dexrs/getFilters`/`setFilters`/`togglePreset`/`addExcludePackage`, `dexrs/searchStrings`, `dexrs/searchConstants`, `dexrs/findCalls`, `dexrs/findCallPath`, `dexrs/importMappings`/`exportMappings`, `dexrs/setComment`, etc.).
  - Live 1 s revision-tracked background `.dexrs-project.json` watcher proactively pushing `dexrs/buffersReloaded` (or `workspace/applyEdit` for generic clients) and `workspace/*/refresh` when external MCP or editor sessions commit edits.
- **MCP `2025-03-26` server (`dexrs mcp`)**
  - Stdio (newline-delimited JSON-RPC 2.0) and pure-std hardened loopback Streamable HTTP (`--http 127.0.0.1:<port>`, endpoint `/mcp`, `Host`/`Origin` validation, CSPRNG `Mcp-Session-Id`, optional `--allow-remote` + `--auth-token`).
  - **27 token-bounded tools** with MCP `2025-03-26` `ToolAnnotations` (`open_project`, `list_projects`, `close_project`, `get_apk_info`, `read_archive_entry`, `list_packages`, `list_classes`, `get_class_outline`, `decompile_class`, `decompile_method`, `disassemble_method`, `search_symbols`, `search_strings`, `search_constants`, `find_calls`, `find_call_path`, `get_xrefs`, `get_call_graph`, `get_type_hierarchy`, `find_fallbacks`, `get_edits`, `rename_symbol`, `set_comment`, `get_filters`, `set_filters`, `import_mappings`, `export_mappings`), `dexrs://` resources & templates, and `triage_apk` / `trace_method` prompts.
  - On-the-fly `target` (`java` | `kotlin`) switching on `decompile_class` and `decompile_method` without opening a second project.
- **Shared multi-client daemon (`dexrs serve`)**
  - Hosts one `Arc<ProjectManager>` across separate `0600` Unix sockets (inside a `0700` directory) and/or Streamable HTTP, with transparent `--connect <socket>` proxying from `dexrs lsp` and `dexrs mcp`.
- **High-leverage RE modules (`axml`, `filter`, `index_ext`, `mappings`)**
  - Zero-dependency binary `AndroidManifest.xml` & generic binary XML (AXML) decoder with UTF-16LE/UTF-8 string-pool offset-aliasing OOM caps, `RES_XML_RESOURCE_MAP_TYPE` resource-ID recovery, `launcher_activities`, `deep_links`, and automatic `string-decrypt.min-sdk` defaulting from manifest `minSdkVersion`.
  - Zero-dependency linear-time Thompson NFA regex engine (`<= 256 B` / `<= 512` states, zero ReDoS) powering per-package filters/presets (`android_libs`, `google_gms`, `kotlin_std`, `third_party`, `app_only`), dense `AllowedClassBitSet`, and `search_strings` `match_mode: "regex"`.
  - Lazy parallel `ConstantIndex` + `search_constants` (integers, unsigned 32-bit hex, ranges, floats, ALU literals, switch keys, `fill-array-data` & static byte arrays), pattern-based `find_calls` (defined & external framework methods), and bounded bidirectional BFS `find_call_path`.
  - ProGuard/R8 (two-pass reverse type mapping), Tiny v2, and JADX JOBF mapping import and round-trip export.
- **Interactive performance (measured on 144.7 MiB / 112,887-class / 539,184-method production APK)**
  - Level-1 cold open `1.70 s`, `search_symbols` `5.51 ms`, `list_packages` `2.38 ms`, `get_xrefs` `0.51 ms`, cold single-unit decompile median `2.81 ms`, warm RAM `0.018 ms`, warm `.dxu` `0.11 ms`, live `rename_symbol` (incremental `replan_aliases`) `44.74 ms`.

## [0.1.0] - 2026-12-09

First public release of `dexrs`, completing Phases 0–4 of [`docs/ROADMAP.md`](docs/ROADMAP.md).

### Highlights

- **Format, disassembly & program model (Phases 0–2)**
  - Zero-copy DEX `035–041` parser and APK/multidex container reader (`dexrs-insn`, `dexrs-format`, `dexrs-container`) with `#![forbid(unsafe_code)]` across library crates and only 4 external runtime dependencies (`memmap2`, `miniz_oxide`, `sha2`, `rayon`).
  - `baksmali`-exact smali disassembler (`dexrs-smali`) with opt-in DEX code-unit offset tags (`dexrs disasm --offsets`).
  - Cross-DEX symbol interning, class hierarchy, member resolution, reverse-reference index (`dexrs-model`), and JVM class-file / `android.jar` framework class-set reader (`dexrs-classfile`, `dexrs classset`).
  - Verified SSA IR lifter (`dexrs-lift`, `dexrs-ir`) with explicit exception edges, dominance frontiers, and bounded fuel budgets.
- **Java decompiler & readability (Phase 3, R1, E1, R2)**
  - Constraint-based type inference (`dexrs-types`), region-based control-flow structuring (`dexrs-structure`), language-neutral typed AST with source maps (`dexrs-ast`), and javac/d8/R8 idiom recovery (`dexrs-idioms`).
  - Exact control-flow readability passes (`R2`: `multi-catch`, jump-to-return, nested condition folding, return sinking, `else-if` chains, inverted guards, declaration narrowing, widened `for` init).
  - Explicit fallback tiers (`expr → stmt → IR listing → smali`) plus separate `tiers.hollowed` accounting for proven packer-hollowed / ART-verifier-rejected bodies (`0.079%` plain Java fallback rate across 321 packer/obfuscation APKs).
  - Deterministic parallel export (`dexrs export`, byte-identical at 1 vs 16 threads) with interactive stderr progress (`--no-progress`) and machine-readable `--progress=json`.
- **Zero-overhead plugin architecture & first-party plugins (`dexrs-plugin`, `dexrs-deobf`, `dexrs-naming`)**
  - Compile-time feature-gated plugins with byte-identical neutrality when disabled or compiled out (`--no-default-features`).
  - `string-decrypt` (`dexrs-deobf`): fuel-bounded static constant/array evaluator, emulated JDK/JCE decryption (`Cipher`, `Mac`, `MessageDigest`, `Base64`, `BigInteger`) with optional isolated JVM helper, and reflective call/field de-indirection.
  - `smart-naming` (`dexrs-naming`): hierarchy-aware variable, field, class, and accessor naming.
- **Navigation index (`N1`)**
  - Opt-in `dexrs export --nav` emitting `nav.jsonl` v1 with exact UTF-16 identifier spans, resolved targets, per-method tiers, rename provenance, and string-decrypt fold records (zero overhead when off).
- **First-class Kotlin decompilation & coroutine/Compose recovery (Phase 4: `K0–K5`)**
  - `kotlin.Metadata` protobuf decoder and structural R8-obfuscation-resilient Kotlin runtime role resolver (`dexrs-kotlin`).
  - Recovery of `data class`, `object`, `companion`, properties, `by` delegation, default arguments, `when`, string templates, null-safety, lambdas, function references, and Jetpack Compose boilerplate (`remember`, `key`, singleton holders, `$stable`, restart/replace groups).
  - Coroutine state-machine inversion back to `suspend fun` and suspend lambdas (including loops, `try/catch`, `suspendCoroutine`, `suspendCancellableCoroutine`, and `suspendCoroutineUninterceptedOrReturn`) plus 4 R8 inversions (merged continuations, outlines, enum unboxing, inlined accessors).
  - `76.3%` d8 / `76.1%` R8 Kotlin fixture method recompilation under `kotlinc 2.4.21` with `0` execution-equivalence diffs.
- **Java & Kotlin re-lowering equivalence verifier (Phase 4: `V1`, `V2`)**
  - Independent AST → SSA re-lowering, canonicalisation, and simulation-based equivalence checking (`--verify off|report|enforce`, defaulting to `off` for Java and `enforce` for Kotlin).
  - `100.0%` tier-1 acceptance on all Java (`1,733/1,733`) and Kotlin (`333/333` d8, `360/360` R8, `23/23` Compose with `20` `AcceptedCanonical`) fixtures, `16/16` negative coroutine/Compose soundness checks, and `1,886/1,886` (`100%`) mutation-test kills (`1,261` Java + `625` Kotlin).
- **Development process documentation**
  - [`docs/PROCESS.md`](docs/PROCESS.md) and [`docs/process/`](docs/process/README.md) document the multi-agent orchestration loop, blind review schemas, oracle gates, wins, and losses.

### Planned next (Phase 5)

- Persistent content-addressed cache daemon
- On-demand LSP and MCP transports
- Persistent user renames, type overrides, and comments
- Per-method latency tuning (`<= 200 ms` budget) and `cargo bench` tracking
