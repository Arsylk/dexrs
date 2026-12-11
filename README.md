# dexrs

[![CI](https://github.com/Arsylk/dexrs/actions/workflows/ci.yml/badge.svg)](https://github.com/Arsylk/dexrs/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache--2.0-blue.svg)](LICENSE)
[![Rust 1.85+](https://img.shields.io/badge/Rust-1.85%2B-orange.svg)](https://www.rust-lang.org/)

An Android DEX and APK disassembler, static analysis engine, and Java/Kotlin decompiler written in Rust.

`dexrs` parses DEX 035-041 and multidex APKs without copying bytecode buffers, lifts methods into a verified SSA intermediate representation, recovers Java and Kotlin source code, and checks output equivalence by re-lowering the emitted AST back to SSA. All library crates use `#![forbid(unsafe_code)]` (the single `unsafe` call in the workspace wraps `memmap2` in `dexrs-container`), and the binary links only four external runtime crates (`memmap2`, `miniz_oxide`, `sha2`, `rayon`).

## Features

- **DEX parsing and disassembly**: zero-copy reader for DEX 035-041 and multidex APKs, instruction decoding matching `dexdump -d`, and reassemblable `baksmali`-compatible smali output with optional code-unit offset tags (`disasm --offsets`).
- **Java and Kotlin decompilation (`--target java|kotlin`)**: constraint-based type inference, dominance-tree structuring, and idiom recovery. Under `--target kotlin`, decodes `kotlin.Metadata`, identifies R8-obfuscated Kotlin, coroutine, and Compose runtime members by bytecode shape rather than name, recovers `data class`, `object`, `companion`, properties, delegates, default arguments, `when`, templates, lambdas, and Jetpack Compose boilerplate (`--compose-plain` disables elision), and inverts coroutine state machines (`ContinuationImpl`, `SuspendLambda`, `RestrictedSuspendLambda`, loops, `try/catch`, `suspendCoroutine`, `suspendCancellableCoroutine`, `suspendCoroutineUninterceptedOrReturn`) plus four R8 transformations (merged continuations, outlines, enum unboxing, inlined accessors).
- **Re-lowering semantic verification (`--verify off|report|enforce`)**: re-lowers emitted Java and Kotlin AST independently back to SSA, canonicalises both sides, and checks simulation-based equivalence against the original IR (`off` by default for Java, `enforce` by default for Kotlin). Methods that fail verification or cannot be recovered cleanly degrade through explicit fallback tiers (`expr -> stmt -> IR listing -> smali`). Proven packer-hollowed or ART-verifier-rejected bodies are marked separately with `/* dex-rs: body removed by the packer */`.
- **Optional zero-cost plugins**: compiled in behind Cargo features (`--no-default-features` removes them) and byte-identical to a core-only build when not enabled on the command line:
  - `string-decrypt` (`dexrs-deobf`): pure IR-to-IR stage that gathers `<clinit>` key tables, folds constants and decryption calls under a fuel budget and `-P string-decrypt.min-sdk=<N>` semantics guard, de-indirects `Class.forName` / `getMethod` / `getField` / `invoke` reflection chains, and delegates JCE/`BigInteger` folding to an isolated `java.base` subprocess that never loads APK bytecode.
  - `smart-naming` (`dexrs-naming`): hierarchy-aware naming for locals, fields, classes, and verified accessors.
- **On-demand LSP 3.17 and MCP `2025-03-26` server (`dexrs lsp`, `dexrs mcp`, `dexrs serve`)**: optional feature-gated crate (`server`, stripped cleanly by `--no-default-features`) sharing a multi-project engine, two-level readiness (instant Level-1 symbol/string/xref/call-graph/smali index + lazy on-demand decompilation), content-addressed `.dxu`/`.dxs` disk cache, and lockfile-merged `.dexrs-project.json` persistent renames and comments synced live across editors and AI agents.
- **Deterministic execution and editor navigation**: every analysis pass uses deterministic fuel budgets instead of wall-clock timeouts (zero panics on fuzzed/truncated DEX inputs, byte-identical exports at 1 vs 16 threads). `export --nav` writes `nav.jsonl` with exact UTF-16 identifier cross-references, per-method tiers, rename provenance, and fold records at zero cost when off.

## Build and usage

Requires **Rust 1.85+**. Installing **JDK 17+** on `PATH` is optional and enables `string-decrypt`'s isolated `java.base` helper for `Cipher`, `Mac`, `BigInteger`, and non-SHA-2 digests (without a JDK, those calls are skipped).

```bash
git clone https://github.com/Arsylk/dexrs.git
cd dexrs
cargo build --release -p dexrs --bin dexrs
```

The binary is built at `target/release/dexrs`.

```bash
# Inspect an APK or DEX container
./target/release/dexrs info app.apk

# Disassemble one class to reassemblable smali with DEX code-unit offsets
./target/release/dexrs disasm app.apk --class com.example.Auth --offsets

# Decompile one class to Java with string-decrypt and smart-naming enabled
./target/release/dexrs decompile app.apk --class com.example.Auth \
  --plugins string-decrypt,smart-naming \
  -P string-decrypt.min-sdk=21

# Export an APK to Kotlin (falling back to Java where exact recovery is not proven) + nav index
./target/release/dexrs export app.apk -o ./out --target kotlin --nav --progress=json

# Export a metadata-stripped R8 Kotlin APK using structural Kotlin recovery (off|auto|all)
./target/release/dexrs export stripped.apk -o ./out --target kotlin --kotlin-stripped=auto

# List compiled-in plugins and all -P options
./target/release/dexrs plugins

# Start the LSP 3.17 server over stdio (direct APK/DEX/unpacked dir, or --export <dir> --input <apk>)
./target/release/dexrs lsp --input app.apk --target kotlin

# Start the MCP 2025-03-26 server over stdio (or Streamable HTTP at http://127.0.0.1:8787/mcp)
./target/release/dexrs mcp --input app.apk --target kotlin

# Run one shared multi-client daemon for both Neovim (LSP) and AI agents (MCP)
./target/release/dexrs serve --lsp-socket /run/user/$UID/dexrs/lsp.sock --mcp-socket /run/user/$UID/dexrs/mcp.sock --http 127.0.0.1:8787
```

### Editor (Neovim 0.11+) and MCP client setup

For **zero-export on-demand analysis**, point `dexrs lsp` at an APK/DEX and trigger `workspace/symbol` (e.g. `:lua vim.lsp.buf.workspace_symbol("")` or your Snacks/Telescope symbol picker) to open any class — `dexrs` lazily decompiles and materializes it under `~/.cache/dexrs/v1/projects/<project_id>/src/`. Materialized files are read-only views; renames (`textDocument/rename`) and notes (`dexrs/setComment`) persist to `<input>.dexrs-project.json` beside the APK.

```lua
-- Neovim 0.11+: attach dexrs LSP directly to an APK/DEX (or unpacked APK dir)
vim.lsp.config("dexrs", {
  cmd = { "dexrs", "lsp", "--input", "/path/to/app.apk", "--target", "kotlin" },
  filetypes = { "java", "kotlin" },
  init_options = { dexrsReload = true }, -- atomic disk reload + dexrs/buffersReloaded
})
vim.lsp.enable("dexrs")
-- To open the first class before any .java/.kt buffer exists, call vim.lsp.start(...) or use dexrs.nvim.
```

Claude Code / OpenCode / Claude Desktop MCP config (stdio — valid JSON, ready to paste):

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

For Streamable HTTP (`dexrs mcp --http 127.0.0.1:8787`), connect your MCP client to `http://127.0.0.1:8787/mcp`.

**Live editor + AI agent sync:** Standalone `dexrs lsp` and `dexrs mcp` targeting the same APK automatically share `<input>.dexrs-project.json` (LSP polls for external edits every 1 s and reloads open buffers live). To share one in-memory `ProjectManager` instead, run `dexrs serve` and connect with `dexrs lsp --connect <lsp.sock>` and `dexrs mcp --connect <mcp.sock>` (note: `--connect` is a pure proxy and takes no `--input`/`--target` flags — open projects dynamically via MCP `open_project` or LSP `dexrs/openProject`).

## Examples

### Deobfuscation (`string-decrypt` + `smart-naming`)

On `AliCrackme_1.apk` (`k2015.a1.Check`), XOR-mutated byte arrays, `BigInteger` division string decoding, and chained reflection collapse from **5,578 lines** down to **61 lines** of recompilable Java:

```java
/*
 * dex-rs deobf: 32 folds; strings: "9527", "4680", "1290"
 */
public static boolean check(String str1) {
    MathContext mathContext = MathContext.DECIMAL64;
    long j1 = (long) Integer.parseInt(str1);
    BigDecimal bigDecimal1 = BigDecimal.valueOf(0L, 0);
    BigDecimal bigDecimal2 = BigDecimal.valueOf(4L, 0);
    if (System.out == null) {
        return "9527".equals(str1);
    }
    int i = 1;
    String str2 = str1;
    String str3 = null;
    long j2 = j1;
    BigDecimal bigDecimal3 = bigDecimal1;
    while (i < 1001) {
        str3 = str2.toString();
        BigDecimal bigDecimal4 = bigDecimal3.add(bigDecimal2.divide(BigDecimal.valueOf((long) i, 0), mathContext), mathContext);
        BigDecimal bigDecimal5 = bigDecimal4.add(bigDecimal2.divide(BigDecimal.valueOf((long) -(i + 2), 0), mathContext), mathContext);
        j2 += (long) i;
        i += 4;
        bigDecimal3 = bigDecimal5;
    }
    str2.hashCode();
    long j3 = bigDecimal3.scaleByPowerOfTen((int) (7L + (1L + j2) * j2 * (2L + j2) % 6L)).longValue();
    return j3 % 1000000L + 124750L == j2;
}
```

<details>
<summary>Before (without plugins) and Kotlin / coroutine output</summary>

Without `--plugins string-decrypt,smart-naming`, the same class expands to 5,578 lines of `BigInteger` decoding and reflection:

```java
byte[] arr = new byte[]{0x21, (byte) 0xA1, 0x74, (byte) 0xFE, 0x5E, ...};
arr[1] -= arr[12];
BigInteger bigInteger = new BigInteger(arr);
Class<?> cls = Class.forName(new String(
    bigInteger.divide(BigInteger.valueOf((long) (arr[11] + 60))).toByteArray(), "UTF-8"));
Method method = cls.getMethod(..., null);
method.setAccessible(true);
char[] arr3 = (char[]) method.invoke(str, new Object[0]);
```

Under `--target kotlin`, `dexrs` reconstructs Kotlin declarations (`fx.kotlin.basics.Account`) and inverts `ContinuationImpl` and `RestrictedSuspendLambda` state machines back into `suspend fun` and sequence builders (`fx.kotlin.coroutines.CoroutinesKt`):

```kotlin
package fx.kotlin.basics

import kotlin.text.StringsKt

class Account(val id: Int, initial: Long) {
    var balance: Long = initial
        private set
    val isEmpty: Boolean
        get() {
            return if (this.balance != 0L) false else true
        }

    private var label: String? = "acct"

    fun deposit(amount: Long): Long {
        this.balance += amount
        return this.balance
    }
}
```

```kotlin
suspend fun applySuspend(x: Int, f: suspend (Int) -> Int): Int {
    var i = (f.invoke(x) as Number?)!!.toInt()
    return i + (f.invoke(x + 1) as Number?)!!.toInt()
}

suspend fun await(): Int {
    return suspendCoroutine<Int> { continuation2 ->
        parked = continuation2
    }
}

fun countdown(from: Int): Iterator<Int> {
    return iterator({
        var i = from
        while (i > 0) {
            yield(i)
            i--
        }
    })
}
```

</details>

## Benchmarks and verification

Every stage is tested against differential oracles (`dexdump`, `baksmali`, `javap`, `javac`, `kotlinc 2.4.21`, JVM execution equivalence, and real production APKs):

| Area | Measured result |
|---|---|
| Instruction and disassembly parity | 100% agreement with `dexdump -d` across fixtures and 7.0M real-APK instructions; 100% `baksmali`/`smali` round-trip |
| Java and Kotlin re-lowering verifier (`V1`, `V2`) | 100.0% tier-1 acceptance on Java fixtures (`1,733/1,733`: d8 debug, d8 release, R8) and Kotlin fixtures (`332/332` d8, `360/360` R8, `23/23` Compose with `20` canonical); 100% AST mutation kills (`1,261` Java, `641` Kotlin); `16/16` negative coroutine and Compose soundness checks |
| Kotlin coroutine inversion (`K4`, Waves 4–6) | `88/90` (97.8%) fixture state machines inverted; `8,475/11,187` (**75.8%**, `suspend_lambda` 82.6%, `continuation` 57.0%) inverted on a 151 MB R8-obfuscated production Kotlin APK (`90.5%` candidate units Kotlin, `0` raw state machines in `.kt` files); `46.4%` on InPost, `31.8%` on Deliveroo |
| Kotlin recompilation and execution (`K0-K5`, Wave 6) | **`90.4%`** (`397/439`) d8 and **`90.0%`** (`395/439`) R8 Kotlin fixture methods recompile under `kotlinc 2.4.21` (all 20 sets ≥ 40%); 0 behavioral differences across Java and Kotlin execution oracles |
| Packer and obfuscation corpus (`E1`, 321 APKs) | Plain Java fallback rate `0.079%` (`5,071 / 6,394,438`, max packer group `0.190%`); `--target kotlin` fallback rate `0.409%` (`25,652 / 6,273,678`); `5,343` hollowed/verifier-rejected bodies counted separately; 0 crashes or timeouts |
| Control-flow readability (`R2`, ~540k methods) | `else-if` chains `+39.4%`, `for` loops `+21.3%`, `for-each` `+10.0%`, nested `if` to `&&` `-98.7%`, multi-catch `-94.4%`, inverted guards `-93.7%`, loop labels `-56.9%`, 0 tier regressions, `--no-tidy` byte-identical |
| Scale, speed, and determinism (`N1`, Wave 5) | 151 MB / 112,887-class / 10-DEX production APK exported to Kotlin (`--verify enforce`) in ~68 s on 6 threads (**-44.8%** vs v0.2.0; 2-thread `--verify report` export `352 s → 134 s`, **2.63× faster**); 0 byte diffs between 1 and 16 threads across 192 fixtures and 2 production APKs; 0 byte diffs with plugins compiled in vs out |
| On-demand server, LSP, and MCP (`D1-D6`, `arsc`) | On the 144.7 MiB / 112,887-class / 539,184-method production APK: Level-1 cold open `1.70 s`, `workspace/symbol` across 650k symbols `5.51 ms`, `list_packages` `2.38 ms`, `get_xrefs` `0.51 ms`, cold single-unit decompile median `2.81 ms`, warm RAM lookup `0.018 ms`, warm `.dxu` disk cache `0.11 ms`, live `rename_symbol` `44.74 ms`, lazy `resources.arsc` (`17,011` entries) |

## Limitations

- **CLI, LSP, and MCP only**: no standalone GUI. Connect any LSP 3.17 editor (Neovim, VS Code, Helix, Zed) directly via `dexrs lsp`, or use `export --nav` (`nav.jsonl`).
- **Static analysis only**: `dexrs` does not dynamically unpack encrypted or method-extracting shells. Pair it with a runtime DEX dumper and pass the recovered DEX files in.
- **Out of scope**: APK repackaging, smali re-patching, ODEX/VDEX/CDEX formats, and full APK resource XML reconstruction (binary `AndroidManifest.xml`, generic binary XML files, and `resources.arsc` ID → `@type/name`/value resolution are decoded directly with zero dependencies).
- **Conservative Kotlin fallbacks**: on heavily R8-obfuscated production APKs, ~24% of complex coroutine machines (and inlined Compose `Layout` calls) either fall back to Java at the unit level or degrade to a per-method fallback tier rather than emitting unverified Kotlin. Metadata-stripped R8 Kotlin APKs (`-dontkeepkotlinmetadata`) require opt-in `--kotlin-stripped=auto` (default `off`).

## Architecture

`dexrs` is organized as an acyclic 22-crate Rust workspace. Each layer has a written specification under [`docs/`](docs/ARCHITECTURE.md):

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
                  [optional] dexrs-deobf (constant / cipher / reflection IR stage)
                                       |
                                       v
                      dexrs-types -> dexrs-structure -> dexrs-ast
                                                           |
                  dexrs-idioms + dexrs-kotlin + [optional] dexrs-naming
                                                           |
                                                           v
                      dexrs-verify (re-lower & simulate) -> Java / Kotlin + .map + nav.jsonl
```

<details>
<summary>Workspace crates and design contracts</summary>

| Layer | Crates | Contract |
|---|---|---|
| Format and disassembly | `dexrs-insn`, `dexrs-format`, `dexrs-container`, `dexrs-smali`, `dexrs-classfile`, `dexrs-json` | [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) |
| Model and SSA IR | `dexrs-model`, `dexrs-ir`, `dexrs-lift` | [`docs/MODEL.md`](docs/MODEL.md), [`docs/IR.md`](docs/IR.md) |
| Decompilation pipeline | `dexrs-types`, `dexrs-structure`, `dexrs-ast`, `dexrs-idioms`, `dexrs-decompile` | [`docs/TYPES.md`](docs/TYPES.md), [`docs/STRUCTURE.md`](docs/STRUCTURE.md), [`docs/DECOMPILE.md`](docs/DECOMPILE.md) |
| Kotlin and verifier | `dexrs-kotlin`, `dexrs-verify` | [`docs/KOTLIN.md`](docs/KOTLIN.md), [`docs/VERIFY.md`](docs/VERIFY.md) |
| Plugins, server, and CLI | `dexrs-plugin`, `dexrs-naming`, `dexrs-deobf`, `dexrs-server`, `dexrs`, `dexrs-testkit` | [`docs/PLUGINS.md`](docs/PLUGINS.md), [`docs/DEOBF.md`](docs/DEOBF.md), [`docs/DAEMON.md`](docs/DAEMON.md) |

</details>

## Roadmap

| Phase / Stage | Scope | Status |
|---|---|---|
| Phase 0-2 | Zero-copy DEX 035-041, instruction decoder, `baksmali`-exact smali, program model and xrefs, verified SSA lifter, `kotlin.Metadata` protobuf decoder | Complete |
| Phase 3 | Embedded `android.jar` class set, type inference, control-flow structuring, idiom and readability passes, deterministic Java export and oracles | Complete |
| Plugins (`P1-P5`, `R1`) | Compile-time plugin API, `smart-naming`, `string-decrypt` (static evaluator, isolated `java.base` helper, reflection de-indirection), char literals, exact anonymous-class inlining | Complete |
| Navigation (`N1`) | Opt-in zero-cost `export --nav` (`nav.jsonl` v1), `export --progress=json`, `disasm --offsets` | Complete |
| Error-rate and readability (`E1`, `R2`) | Packer-hollowed and verifier-rejected placeholders (`tiers.hollowed`), Java/Kotlin fallback reduction across 321 APKs, exact control-flow readability passes | Complete |
| Phase 4 (`K0-K5`, `V1-V2`) | Kotlin corpus, R8 structural runtime map, declarations, expressions, lambdas and Compose, coroutine inversion and 4 R8 inversions, Java and Kotlin re-lowering verifier, phase gate | Complete |
| Phase 5 (`D0-D4`, `D5` interactive perf, `D6`) | Multi-project on-demand engine and content-addressed `.dxu`/`.dxs` disk cache (`dexrs-server`), zero-dep binary `AndroidManifest.xml`, generic binary XML (AXML), and `resources.arsc` decoders, Thompson NFA package regex filters/presets and `regex` string search, persistent `.dexrs-project.json` renames/comments/filters with live background watcher, ProGuard/Tiny v2/JOBF mapping import/export, constant/call/call-path queries, full LSP 3.17 server (`dexrs lsp`, 29 `dexrs/*` extensions), MCP `2025-03-26` server (`dexrs mcp`, stdio + loopback Streamable HTTP, 28 tools), shared daemon (`dexrs serve`); remaining: `cargo bench` harness and worst-case 200 ms per-method tail profiling | Landed (`D0-D4`, `D5` perf, `D6`, `arsc`); `cargo bench` / tail profiling next |

Full stage-by-stage acceptance criteria and gate records live in [`docs/ROADMAP.md`](docs/ROADMAP.md). For how the multi-agent development process, blind review loop, and oracle gates worked in practice (including what succeeded and what failed), see [`docs/PROCESS.md`](docs/PROCESS.md) and [`docs/process/`](docs/process/README.md).

## Development and testing

```bash
scripts/check.sh              # preflight, fmt, clippy -D warnings, docs, plugin neutrality, tests
scripts/check.sh --preflight  # check prerequisites only (JDK, SDK, jars, nextest)
scripts/check.sh --apk        # include real-application tests (set DEXRS_APKS=a.apk:b.apk)
scripts/build-fixtures.sh     # rebuild Java/Kotlin/smali/deobf fixtures reproducibly
```

See [`docs/TESTING.md`](docs/TESTING.md), [`docs/VERSIONING.md`](docs/VERSIONING.md), and [`CONTRIBUTING.md`](CONTRIBUTING.md) for oracle details, versioning/release rules, and coding conventions.

## Acknowledgements

Thanks to [skylot](https://github.com/skylot) and the [jadx](https://github.com/skylot/jadx) community. `smart-naming` and `string-decrypt` originated as custom jadx plugins, and much of our understanding of Dalvik, d8, and R8 edge cases builds directly on jadx's work.

## License

Licensed under the Apache License, Version 2.0. See [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).
