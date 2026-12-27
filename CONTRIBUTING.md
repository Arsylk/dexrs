# Contributing to `dexrs`

Thank you for your interest in contributing to `dexrs`!

## Before You Start

`dexrs` is contract-driven: every crate follows its written specification under `docs/`. Read the relevant contract before changing code:

- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — crate boundaries, acyclic dependency rules, and core goals.
- [`docs/CONVENTIONS.md`](docs/CONVENTIONS.md) — Rust style, error handling, fuel bounds, and lint rules.
- [`docs/TESTING.md`](docs/TESTING.md) — fixtures, differential oracles, and running checks.
- [`docs/VERSIONING.md`](docs/VERSIONING.md) — semantic versioning, schema compatibility, and release checklist.

## Non-Negotiable Engineering Rules

1. **No `unsafe` code** outside the memory-map wrapper in `dexrs-container` (`#![forbid(unsafe_code)]`).
2. **Never panic on untrusted input** — no `unwrap`, `expect`, or unchecked indexing on anything derived from a DEX/APK/ZIP file; use checked arithmetic and fuel bounds.
3. **Minimal dependency allowlist** — library crates use only workspace-approved crates (`memmap2`, `miniz_oxide`, `sha2`, `rayon`).
4. **Strict determinism** — output must be byte-identical at `1` and `16` threads (never iterate a `HashMap`/`HashSet` into emitted output).
5. **Zero-cost optional features** — plugins, `--nav`, `--progress=json`, and `disasm --offsets` must leave default output and performance unchanged when disabled.
6. **MSRV 1.85** — keep compatibility with Rust 1.85 (`clippy` enforces `incompatible_msrv`).
7. **Keep Markdown docs in sync** — every approved feature or behavior change updates `README.md` and the relevant `docs/*.md` contracts in the same change before committing, so documentation never drifts from the code.

## Running Checks

```bash
# Fast crate check during iteration
cargo test -p dexrs-types

# Prerequisites only (jars, JDK, SDK, cargo-nextest), in about a second
scripts/check.sh --preflight

# Full quality gate (preflight, fmt, clippy -D warnings, rustdoc, plugin neutrality, tests;
# needs cargo-nextest and python3; test binaries whose hash and inputs match a recorded
# pass are reused automatically; add --skip-if-unchanged to reuse a passing tree receipt)
scripts/check.sh

# Full gate including real-APK tests
DEXRS_APKS=/path/to/app.apk scripts/check.sh --apk
```

Every bug fix or recovery rule should include both a **positive test** (verifying the fix/rewrite) and a **negative test** (verifying unsound cases are refused cleanly).
