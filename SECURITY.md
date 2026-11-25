# Security Policy

## Threat Model & Safety Guarantees

`dexrs` is designed to analyze **untrusted, obfuscated, and intentionally malformed** Android DEX and APK files:

- **Memory safety**: `#![forbid(unsafe_code)]` across library crates (only `memmap2` in `dexrs-container`).
- **Denial-of-service resistance**: every analysis, structuring, idiom, verification, and deobfuscation stage is bounded by deterministic `Fuel` budgets and depth limits; malformed inputs return structured errors with byte offsets rather than panicking.
- **No arbitrary code execution**: `dexrs` never loads or executes application bytecode on the host JVM. When the optional `string-decrypt` plugin's JDK helper (`tools/jdkhelper`) is enabled, it executes only a strict whitelist of pure standard-library operations (e.g. `Cipher` in decrypt/unwrap mode, `MessageDigest`, `Mac`, `BigInteger`) in an isolated child process; pass `--no-jdk-helper` to disable even that.

## Reporting a Vulnerability

If you discover a crash/panic on malformed input, unbounded memory/CPU blowup (fuel bypass), path traversal during `dexrs export`, or a sandbox/whitelist escape in `tools/jdkhelper`, please report it privately via **GitHub Security Advisories** on this repository rather than opening a public issue.

Please include:
- A minimal reproducing DEX/APK/smali input (or hex snippet) and the exact `dexrs` CLI invocation.
- The observed behavior (panic backtrace, OOM, path escape, etc.) and expected behavior.
