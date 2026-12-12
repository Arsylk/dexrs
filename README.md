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

# Decompile a class to Java with string decryption, CFG deobfuscation, and smart naming
dexrs decompile app.apk --class com.example.Auth \
  --plugins string-decrypt,cfg-deobf,smart-naming

# Evaluate a decryptor or helper method directly in the sandboxed VM
dexrs eval app.apk \
  --method "Lcom/example/Crypto;->dec(Ljava/lang/String;)Ljava/lang/String;" \
  --arg "str:aGVsbG8="

# Export an APK to Kotlin (falling back to Java per unit when needed)
dexrs export app.apk -o ./out --target kotlin

# Recover Kotlin from metadata-stripped R8 APKs (off | auto | all)
dexrs export stripped.apk -o ./out --target kotlin --kotlin-stripped=auto

# List built-in plugins and their -P flags
dexrs plugins
```

## What it does

- **Zero-copy DEX and smali.** Reads DEX 035-041 and multidex APKs directly, matches `dexdump -d` instruction decoding, and emits `baksmali`-compatible smali.
- **Java and Kotlin decompilation.** Infers types, structures control flow from the dominance tree, and recovers Java or Kotlin declarations. Under `--target kotlin`, it decodes `kotlin.Metadata`, recognizes R8-obfuscated Kotlin, coroutine, and Compose runtime calls by bytecode shape, elides Compose compiler boilerplate (`--compose-plain` turns this off), and inverts coroutine state machines.
- **Re-lowering verifier.** Re-lowers emitted Java and Kotlin AST back to SSA and checks simulation equivalence against the original IR (`--verify off|report|enforce`, defaulting to `off` for Java and `enforce` for Kotlin). Methods that fail degrade through explicit fallback tiers instead of emitting broken code. Packer-hollowed and ART-rejected bodies get a distinct placeholder comment.
- **Optional plugins.** Compiled behind Cargo features (`--no-default-features` strips them) and inert unless passed with `--plugins`:
  - `string-decrypt` folds constants, `<clinit>` key tables, cipher/digest helpers, and `Class.forName`/`Method.invoke` reflection chains under deterministic fuel limits (auto-reading `minSdkVersion` from binary `AndroidManifest.xml` on APKs).
  - `cfg-deobf` eliminates opaque predicates (including whole-program `StaticIntRange` analysis across decoy static writes) and unflattens switch-dispatcher state machines with fail-closed IR verification.
  - `smart-naming` renames locals, fields, classes, and trivial accessors from types and class hierarchy.
- **Sandboxed VM evaluator.** `dexrs eval` (plus MCP `eval_method` and LSP `dexrs/eval`) runs any target DEX method interactively inside `dexrs-vm` with fuel limits, on-demand `<clinit>`, mockable framework calls, and zero host execution of target bytecode.
- **LSP and MCP servers.** `dexrs lsp`, `dexrs mcp`, and `dexrs serve` share an on-demand engine that indexes symbols, strings, xrefs, call graphs, binary `AndroidManifest.xml`, and `resources.arsc` upfront, then decompiles classes lazily into a disk cache. Renames, comments, and package filters persist in `<input>.dexrs-project.json`.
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
- [**Kotlin & Coroutines**](examples/kotlin-and-coroutines.md): recovered Kotlin classes, properties, `suspend` functions, and `iterator` builders under `--target kotlin`.

## Numbers

Tested against `dexdump`, `baksmali`, `javap`, `javac`, `kotlinc 2.4.21`, JVM execution oracles, and real APKs:

| Check | Result |
|---|---|
| Disassembly parity | 100% match with `dexdump -d` across 7.0M real-APK instructions; 100% `baksmali`/`smali` round-trip |
| Re-lowering verifier | 100% tier-1 pass on Java (`1,733/1,733`) and Kotlin (`332/332` d8, `360/360` R8, `23/23` Compose) fixtures; 100% mutation kills |
| Kotlin recompilation | `95.2%` d8 (`414/435`) and `94.1%` R8 (`413/439`) fixture methods recompile with `kotlinc 2.4.21`; 0 execution diffs |
| Coroutine inversion | `88/90` fixture machines; `8,475/11,187` (`75.8%`) on a 151 MB R8 Kotlin APK (`90.5%` Kotlin units, 0 raw state machines in `.kt`) |
| 321-APK corpus | `0.079%` Java fallback (`5,071 / 6.39M` methods), `0.409%` Kotlin fallback (`25,652 / 6.27M`), 0 crashes or timeouts |
| Batch export speed | 151 MB / 112,887-class APK exported to Kotlin in ~52 s (`~86 s` verified) on 8 threads; 0 byte diffs between 1 and 16 threads |
| Interactive server (112,887 classes) | Cold open `1.70 s`, `workspace/symbol` `5.51 ms`, `get_xrefs` `0.51 ms`, cold decompile median `2.81 ms`, live rename `44.7 ms` |

## Limitations

- **No GUI.** Use the CLI, connect an LSP editor, or pair it with an MCP client.
- **Static analysis only.** `dexrs` does not unpack encrypted or method-extracting shells at runtime. Dump the DEX from memory first and pass the dump in.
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
