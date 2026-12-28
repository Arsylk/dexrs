# dexrs

[![CI](https://github.com/Arsylk/dexrs/actions/workflows/ci.yml/badge.svg)](https://github.com/Arsylk/dexrs/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache--2.0-blue.svg)](LICENSE)
[![Rust 1.85+](https://img.shields.io/badge/Rust-1.85%2B-orange.svg)](https://www.rust-lang.org/)

An Android DEX/APK disassembler, static analysis engine, and Java/Kotlin decompiler written in Rust.

`dexrs` memory-maps DEX 035-041 and multidex APKs directly, lifts methods to SSA IR, recovers Java or Kotlin source, and checks output by re-lowering the generated AST back to SSA. Every crate forbids `unsafe` code except the single `memmap2` wrapper in `dexrs-container`, and the release binary links four external runtime crates (`memmap2`, `miniz_oxide`, `sha2`, `rayon`).

## Install and usage

Build from source with Rust 1.85+ (or grab a binary from [Releases](https://github.com/Arsylk/dexrs/releases)). An optional JDK 17+ on `PATH` lets the `string-decrypt` plugin fold JCE cipher and `BigInteger` calls inside an isolated `java.base` subprocess without ever loading APK bytecode.

```bash
git clone https://github.com/Arsylk/dexrs.git
cd dexrs
cargo build --release --locked -p dexrs --bin dexrs
```

Common commands:

```bash
# Inspect an APK or DEX container
dexrs info app.apk

# Disassemble a class to reassemblable smali with DEX code-unit offsets
dexrs disasm app.apk --class com.example.Auth --offsets

# Decompile a class to Java with string decryption, CFG deobfuscation, smart naming, and inline R.* comments
dexrs decompile app.apk --class com.example.Auth \
  --plugins string-decrypt,cfg-deobf,smart-naming --resolve-resources

# Unpack a stage-2 DEX dropper headlessly (pure Rust, or with --runidbg / --script hooks)
dexrs unpack dropper.apk -o ./unpacked --preset dexguard --runidbg

# Evaluate a decryptor, inline Java probe, or unified VFS+Java+ARM64 JS session
dexrs eval app.apk \
  --method "Lcom/example/Crypto;->dec(Ljava/lang/String;)Ljava/lang/String;" \
  --arg "str:aGVsbG8="

dexrs eval app.apk --java 'return ctx.getPackageName();' --pkg com.target.app
dexrs eval protected.apk --preset dexguard --script solve.js --dump-artifacts ./recovered
dexrs vm classes --filter ConcurrentHashMap --json

# Export an APK to Kotlin (falling back to Java per unit when needed)
dexrs export app.apk -o ./out --target kotlin

# Recover Kotlin from metadata-stripped R8 APKs (off | auto | all)
dexrs export stripped.apk -o ./out --target kotlin --kotlin-stripped=auto

# List built-in plugins and their -P flags
dexrs plugins
```

## Per-Command Defaults (`~/.config/dexrs/default.toml`)

Define default CLI arguments per subcommand in `~/.config/dexrs/default.toml` (respecting `$XDG_CONFIG_HOME/dexrs/default.toml`, or overridden via `$DEXRS_CONFIG`). Precedence is `CLI > --config scenario.toml > ~/.config/dexrs/default.toml`: explicit CLI flags and scenario settings override single-value/mutually-exclusive defaults while repeatable flags (`--preset`, `--mock`, `--vfs`, `-P`, etc.) compose cleanly. Pass `dexrs --no-defaults <cmd> ...` or set `DEXRS_NO_DEFAULTS=1` to bypass.

```toml
# ~/.config/dexrs/default.toml
[decompile]
target = "kotlin"
plugins = ["string-decrypt", "cfg-deobf", "smart-naming"]
resolve-resources = true

[eval]
device = "pixel8pro"
preset = ["dexguard"]
fuel = 50_000_000

[eval.vfs]
"/system/bin/su" = "missing"

[unpack]
flags = ["--preset", "dexguard", "--runidbg", "--run-on-create"]

[vm.classes]
json = true

# What one evaluation may use, for every command. All keys: docs/VM.md, section 10.
[limits]
native_timeout_ms = 60_000
memory_dex_files = 128
```

## What it does

- **Zero-copy DEX and smali.** Reads DEX 035-041 and multidex APKs directly, matches `dexdump -d` instruction decoding, and emits `baksmali`-compatible smali.
- **Java and Kotlin decompilation.** Infers types, structures control flow from the dominance tree, and recovers Java or Kotlin declarations. Under `--target kotlin`, it decodes `kotlin.Metadata`, recognizes R8-obfuscated Kotlin, coroutine, and Compose runtime calls by bytecode shape, elides Compose compiler boilerplate (`--compose-plain` turns this off), and inverts coroutine state machines.
- **Re-lowering verifier.** Re-lowers emitted Java and Kotlin AST back to SSA and checks simulation equivalence against the original IR (`--verify off|report|enforce`, defaulting to `off` for Java and `enforce` for Kotlin). Methods that fail degrade through explicit fallback tiers instead of emitting broken code. A method without a Kotlin form shows its Java form in a comment. Packer-hollowed and ART-rejected bodies get a distinct placeholder comment.
- **Optional plugins.** Compiled behind Cargo features (`--no-default-features` strips them) and inert unless passed with `--plugins`:
  - `string-decrypt` folds constants, `<clinit>` key tables, cipher/digest/zlib helpers, exact Android utilities (`PointF.length`, `TextUtils.indexOf`, hibyte `String`), and `Class.forName`/`Method.invoke` reflection chains under deterministic fuel limits (auto-reading `minSdkVersion` from binary `AndroidManifest.xml` on APKs).
  - `cfg-deobf` eliminates opaque predicates (whole-program `StaticIntRange`, 2-counter parity, MBA `(x & y) + (x | y)`), slices provably dead-junk static/instance field arithmetic (`% 128` DexGuard counters), and unflattens switch-dispatcher state machines with fail-closed IR verification.
  - `smart-naming` renames locals, fields, classes, and trivial accessors from types and class hierarchy.
- **Headless sandboxed VM, malware unpacker, & ARM64 JNI co-emulation.**
  - `dexrs unpack <apk> -o <dir>` auto-discovers `Application` / `appComponentFactory` from binary `AndroidManifest.xml`, runs `attachBaseContext` / `onCreate` / `instantiateClassLoader` inside `dexrs-vm` (with optional `--runidbg` ARM64 co-emulation and `--script <hooks.js>`), models the empirical Android Packer SDK & `ClassRegistry` (`dexrs vm classes [--json]`), and atomically dumps recovered stage-2 DEX/JAR artifacts plus `unpack-report.json`. Streams, `java.util.zip`, `Cipher`/`Mac`, collections and NIO buffers are faithful pure-Rust models, so most packers unpack without the JVM helper (`--no-jdk-helper`).
  - `dexrs eval` (plus MCP `eval_method` / `eval_session_{open,call,close}` and LSP `dexrs/eval` / `dexrs/evalSession*`) supports composable `--preset` bundles (`clean-device`, `root-clean`, `telemetry-noop`, `net-offline`, `all-permissions`, `dexguard`), dotted & wildcard `--mock` (`io.sentry.**=noop`), `--vfs`, `--pkg`, inline `--java` probes, declarative `--config <scenario.toml>`, non-mutating `--overlay` (`.dex`/`.java` with `Ldexrs/Vm;`), `--wire`, `--mock-http`, `--capture-call`, offline C2/DNS/Socket/`Runtime.exec` capture (`captured_events`), unified single-file JS sessions (`--script <solve.js>` with live `dex.reloadStage2()`), and two-process bidirectional DEX ↔ ARM64 `.so` co-emulation via `--runidbg` sharing a confined `0700` `/dev/shm` `tmpfs` VFS + SIMD guest-heap DEX scanner.
- **LSP and MCP servers.** `dexrs lsp`, `dexrs mcp` (**32 MCP tools**, including persistent multi-turn sandbox eval sessions), and `dexrs serve` share an on-demand engine that indexes symbols, strings, xrefs, call graphs, binary `AndroidManifest.xml`, and `resources.arsc` upfront (with inline `R.*` annotations), then decompiles classes lazily into a disk cache. Renames, comments, and package filters persist in `<input>.dexrs-project.json`.
- **Cooperative guest threads.** Java workers and ARM64 pthreads can wake each other through JNI. Java called from native code can wait for other Java threads, and a deadlock report covers both sides. This branch needs a matching runidbg build with bridge API 4 for native execution. See [thread scheduling and limitations](docs/VM.md).
- **Deterministic output.** Passes use fuel budgets rather than wall-clock timeouts. Exports are byte-identical from 1 to 16 threads, and `export --nav` emits `nav.jsonl` cross-references with zero overhead when off.

## LSP and MCP

Point `dexrs lsp` at an APK, DEX, or unpacked directory to browse classes without exporting upfront:

```bash
dexrs lsp --input app.apk --target kotlin
```

Minimal Neovim 0.11+ setup:

```lua
vim.lsp.config("dexrs", {
  cmd = { "dexrs", "lsp", "--input", "/path/to/app.apk", "--target", "kotlin" },
  filetypes = { "java", "kotlin" },
  init_options = { dexrsReload = true },
})
vim.lsp.enable("dexrs")
```

For Neovim, there is also [dexrs.nvim](https://github.com/Arsylk/dexrs.nvim).

MCP config for Claude Code, OpenCode, or Claude Desktop (stdio):

```json
{
  "mcpServers": {
    "dexrs": {
      "command": "dexrs",
      "args": ["mcp"]
    }
  }
}
```

For Streamable HTTP, run `dexrs mcp --http 127.0.0.1:8787` and connect to `http://127.0.0.1:8787/mcp`.

Standalone `dexrs lsp` and `dexrs mcp` processes on the same APK stay in sync through `<input>.dexrs-project.json`, with the LSP reloading open buffers automatically. To share one in-memory daemon instead, run `dexrs serve`:

```bash
dexrs serve \
  --lsp-socket /run/user/$UID/dexrs/lsp.sock \
  --mcp-socket /run/user/$UID/dexrs/mcp.sock \
  --http 127.0.0.1:8787
```

Connect clients with `dexrs lsp --connect <lsp.sock>` or `dexrs mcp --connect <mcp.sock>` (these proxy flags take no `--input` or `--target`; open projects dynamically via `dexrs/openProject` or `open_project`).

## Examples

See [`examples/`](examples/README.md) for full before-and-after decompilation showcases across real obfuscated APKs/DEXs (identified by SHA-256 only; no malware binaries or sample links are hosted):

- [**AliCrackme_1 (`BigInteger` + reflection)**](examples/alicrackme-reflection-bigint.md): `string-decrypt,smart-naming` collapses 5,578 lines of byte-array XOR, `BigInteger` decoding, and chained reflection to 61 lines of recompilable Java.
- [**Jiagu DEX Loader (`String.format` + AES reflection)**](examples/jiagu-aes-reflection-loader.md): `string-decrypt,cfg-deobf` recovers 59 strings in `d.j1`, exposing `"AES/CBC/PKCS5Padding"` and key `"h042000000000000"`.
- [**Alien (`byte[]` XOR loops)**](examples/alien-xor-loop.md): auto-reads `minSdkVersion` from `AndroidManifest.xml` and collapses a 45-line multi-loop decryptor to `return "cuvudshdhdfhdfh";`.
- [**Vultur (`char[]` arrays)**](examples/vultur-char-arrays.md): folds `fill-array-data` `char[]` strings and drops dead calls across 167 methods.
- [**Anubis / NP Manager (CFG flattening + `dexrs eval`)**](examples/anubis-np-manager-cfg.md): prunes decoy-write opaque predicates, partially unflattens the switch dispatcher, and decrypts live payloads via `dexrs eval`.
- [**DexGuard / Heavy Obfuscation**](examples/dexguard-heavy-obfuscation.md): slices dead-junk `% 128` counters (`-93.6%` to `-100%`), folds `PointF.length` / `TextUtils.indexOf` reflection tables, and eliminates `103 -> 0` enum and `100%` of irreducible CFG fallbacks on `heavy-obfuscate11.dex`.
- [**Headless Malware Unpacking (`dexrs unpack`)**](examples/headless-apk-unpacker.md): one-command pure-Rust unpack of an RC4 + ZIP stage-2 dropper (`e985cac8fa7d`), plus offline C2/process capture and `--overlay`/`--wire` recipes.
- [**DEX ↔ ARM64 `.so` Co-Emulation (`--runidbg`)**](examples/dex-arm64-runidbg-coemulation.md): bidirectional JNI co-emulation with `base.apk` VFS mounting, live ART `DexFile` access, and SIMD guest-heap DEX recovery.
- [**Kotlin & Coroutines**](examples/kotlin-and-coroutines.md): recovered Kotlin classes, properties, `suspend` functions, and `iterator` builders under `--target kotlin`.

## Numbers

Tested against `dexdump`, `baksmali`, `javap`, `javac`, `kotlinc 2.4.21`, JVM execution oracles, and real APKs:

| Check | Result |
|---|---|
| Disassembly parity | 100% match with `dexdump -d` across 7.0M real-APK instructions; 100% `baksmali`/`smali` round-trip |
| Re-lowering verifier | 100% tier-1 pass on Java (`1,733/1,733`) and Kotlin (`332/332` d8, `360/360` R8, `23/23` Compose) fixtures; `1.75%` tier-1 rejection on 454k-method `mobywatel` (`-49.9%` since v0.4); `1,905/1,905` mutation kills (`0` surviving) |
| Kotlin recompilation | `95.2%` d8 (`414/435`) and `94.1%` R8 (`413/439`) fixture methods recompile with `kotlinc 2.4.21`; 0 execution diffs |
| Coroutine inversion | `88/90` fixture machines; `8,475/11,187` (`75.8%`) on a 151 MB R8 Kotlin APK (`90.5%` Kotlin units, 0 raw state machines in `.kt`) |
| Heavy-obfuscation DEX suite | `0` `structure: irreducible` across all 5 `heavy-obfuscate*.dex` samples; `heavy-obfuscate11.dex`: `0` enum & tier-3 type fallbacks (`103 -> 0`), `% 128` counters `-100%` |
| 321-APK corpus | `0.079%` Java fallback (`5,071 / 6.39M` methods), `0.409%` Kotlin fallback (`25,652 / 6.27M`), 0 crashes or timeouts |
| Batch export speed | 151 MB / 112,887-class APK exported to Kotlin in ~52 s (`~81 s` verified) on 8 threads; 0 byte diffs between 1 and 16 threads |
| Interactive server (112,887 classes) | Cold open `1.70 s`, `workspace/symbol` `5.51 ms`, `get_xrefs` `0.51 ms`, cold decompile median `2.81 ms`, live rename `44.7 ms` |

## Limitations

- **No GUI.** Use the CLI, connect an LSP editor (such as [dexrs.nvim](https://github.com/Arsylk/dexrs.nvim)), or pair it with an MCP client.
- **Headless function/packer emulation only (no full Android OS/UI or `libart.so` internals).** `dexrs unpack` and `dexrs eval` (with optional `--runidbg`) handle pure-Java/Kotlin droppers, reflection loaders, and ARM64 JNI libraries headlessly, but native packers that hook `libart.so` C++ internals (e.g. Dobby/ART runtime method-body extraction shells) still require a live device memory dump first.
- **No APK repackaging or ODEX/VDEX/CDEX.** Binary `AndroidManifest.xml`, binary XML files, and `resources.arsc` lookups are built in, while full APK resource reconstruction and smali re-patching are not.
- **Conservative Kotlin recovery.** On heavily R8-obfuscated APKs, around a quarter of complex coroutine machines and inlined Compose calls fall back to Java rather than emitting unverified Kotlin. APKs stripped with `-dontkeepkotlinmetadata` require `--kotlin-stripped=auto`.

## Architecture

`dexrs` is a 23-crate acyclic Rust workspace:

```text
APK / DEX (mmap)
  -> dexrs-container -> dexrs-format -> dexrs-insn -> dexrs-smali
                           |
                           v
                      dexrs-model (symbols, hierarchy, xrefs) + dexrs-classfile
                           |
                           v
                      dexrs-lift -> dexrs-ir (verified SSA)
                                       |
             [optional] dexrs-vm + dexrs-deobf (string-decrypt / cfg-deobf / eval)
                                       |
                                       v
                      dexrs-types -> dexrs-structure -> dexrs-ast
                                                           |
                  dexrs-idioms + dexrs-kotlin + [optional] dexrs-naming
                                                           |
                                                           v
                      dexrs-verify (re-lower & simulate) -> Java / Kotlin + .map + nav.jsonl
```

Design specs, stage history, and testing docs live under `docs/`:

- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md), [`docs/VM.md`](docs/VM.md), [`docs/KOTLIN.md`](docs/KOTLIN.md), [`docs/VERIFY.md`](docs/VERIFY.md), [`docs/DAEMON.md`](docs/DAEMON.md)
- [`docs/ROADMAP.md`](docs/ROADMAP.md) (stage status and gate records)
- [`docs/PROCESS.md`](docs/PROCESS.md) and [`docs/process/`](docs/process/README.md) (how the codebase was built and reviewed)

## Development

```bash
scripts/check.sh              # preflight, fmt, clippy -D warnings, docs, neutrality, tests
scripts/check.sh --preflight  # verify JDK, Android SDK, jars, nextest
scripts/check.sh --apk        # run real-APK tests (set DEXRS_APKS=a.apk:b.apk)
scripts/build-fixtures.sh     # rebuild fixtures reproducibly
```

See [`docs/TESTING.md`](docs/TESTING.md), [`docs/VERSIONING.md`](docs/VERSIONING.md), and [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Acknowledgements

Thanks to [skylot](https://github.com/skylot) and the [jadx](https://github.com/skylot/jadx) community. `smart-naming` and `string-decrypt` started as jadx plugins, and much of our Dalvik, d8, and R8 handling builds on jadx's work.

## License

Apache License, Version 2.0. See [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).
