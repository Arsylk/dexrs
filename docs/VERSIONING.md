# Versioning and Release Policy

This document defines how `dexrs` assigns version numbers, evolves file and protocol schemas, and cuts releases.

## 1. Lockstep Workspace Version

- All crates in the workspace inherit `[workspace.package].version` from the root `Cargo.toml`.
- Every release corresponds to an annotated Git tag `vX.Y.Z` matching `[workspace.package].version`. Pushing a `v*` tag triggers `.github/workflows/release.yml` to build all release targets (`x86_64` / `aarch64` Linux, `aarch64` macOS, `x86_64` Windows) and publish `SHA256SUMS.txt`.

## 2. Semantic Versioning Rules

### Pre-`1.0` (`0.Y.Z`, current)

- **`0.Y.0` (minor bump):**
  - New user-facing subsystems, CLI subcommands, protocol surfaces, or major roadmap phases (for example, Phase 5 on-demand engine, LSP 3.17, MCP `2025-03-26`, and `dexrs serve` → `0.2.0`).
  - Any breaking change to CLI flags, MCP tool names or required parameters, LSP `dexrs/*` contracts, or public Rust crate APIs. Breaking changes are called out explicitly in `CHANGELOG.md`.
- **`0.Y.Z` (patch bump):**
  - Bug fixes, crash/OOM/hostile-input hardening, and performance optimizations.
  - Decompilation accuracy, fallback-rate, or readability improvements.
  - Small backward-compatible additions (new optional CLI flags, optional JSON fields, new built-in filter presets, or additive read-only queries).

### `1.0.0` and Post-`1.0` (`X.Y.Z`)

- `1.0.0` is cut once the CLI flag surface, `.dexrs-project.json`, `nav.jsonl`, MCP tool contracts, and `dexrs/*` LSP extensions have stabilized under real daily use with no planned breaking changes.
- From `1.0.0` onward, `dexrs` follows strict Semantic Versioning 2.0.0:
  - **`MAJOR` (`X.0.0`):** Incompatible CLI, protocol, schema, or public library API changes.
  - **`MINOR` (`X.Y.0`):** Backward-compatible features, subcommands, tools, or optional parameters.
  - **`PATCH` (`X.Y.Z`):** Backward-compatible bug fixes, security fixes, performance wins, and decompilation improvements.

## 3. Decompiled Output Stability

- Improving Java or Kotlin decompilation quality, idiom recovery, or fallback rates intentionally changes emitted source text. Those improvements ship in **patch** or **minor** releases and are not treated as breaking API changes.
- Byte-for-byte determinism (across repeated runs, across `1` vs `16` threads, and with optional features disabled/stripped) is guaranteed **within** a given release version.

## 4. Decoupled Format and Schema Versions

On-disk and wire formats carry independent version constants so routine releases never force unnecessary cache or sidecar churn:

- **Persistent disk cache (`CACHE_LAYOUT_VERSION`, `CACHE_FORMAT_VERSION` in `dexrs-server::cache`):**
  - Bumped independently only when the directory layout (`v1/`) or `.dxu` / `.dxs` binary DTO framing changes.
  - Older or corrupted cache files return a cache miss and regenerate atomically — never a breaking user error.
- **Persistent project sidecar (`.dexrs-project.json`, `EDITS_SCHEMA_VERSION` in `dexrs-server::edits`):**
  - Additive optional top-level keys (such as `"filters"`, omitted when empty and defaulted on read) stay on `schema_version: 1`.
  - Incompatible layout changes bump `schema_version` and preserve a forward-migration reader for `schema_version - 1`.
- **Export metadata (`report.json`, `nav.jsonl`):**
  - Additive fields stay on the current format version; renaming or removing fields bumps the format version.
- **Protocol versions (LSP 3.17, MCP `2025-03-26`):**
  - Protocol negotiation follows each specification's handshake independently of `dexrs`'s crate version.

## 5. Release Checklist

1. Run the full quality gate and confirm zero failures and zero warnings:
   ```bash
   DEXRS_APKS=/path/to/app.apk scripts/check.sh --apk
   ```
2. Update `README.md` and `docs/*.md` if any user-facing behavior, tool count, flag, or benchmark changed.
3. Bump `[workspace.package].version` in `Cargo.toml` and refresh `Cargo.lock`.
4. Add a dated `## [X.Y.Z] - YYYY-MM-DD` section to `CHANGELOG.md` summarizing highlights, new capabilities, and any breaking changes.
5. Commit, push `master`, and push an annotated tag `vX.Y.Z`:
   ```bash
   git tag -a vX.Y.Z -m "dexrs vX.Y.Z"
   git push origin master vX.Y.Z
   ```
