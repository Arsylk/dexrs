<div align="center">

# dexrs

**From-scratch Android DEX/APK disassembler, program-analysis engine, and Java/Kotlin decompiler in safe Rust.**

*Zero-copy Dalvik parsing · Single SSA IR · Zero-overhead plugin architecture (`string-decrypt`, `smart-naming`) · Re-lowering equivalence verifier*

[![Rust 1.85+](https://img.shields.io/badge/Rust-1.85%2B-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![CI](https://github.com/Arsylk/dexrs/actions/workflows/ci.yml/badge.svg)](https://github.com/Arsylk/dexrs/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache--2.0-blue.svg)](LICENSE)
[![Unsafe: Forbidden](https://img.shields.io/badge/unsafe-forbid-brightgreen.svg)](docs/CONVENTIONS.md)
[![Crates: 21](https://img.shields.io/badge/workspace-21%20crates-informational.svg)](docs/ARCHITECTURE.md)

[Quickstart](#-quickstart) · [Highlights](#-why-dexrs) · [Plugins in Action](#-plugins-in-action-string-decrypt--smart-naming) · [Architecture](#-architecture) · [Roadmap](#-roadmap) · [Acknowledgements](#-acknowledgements)

</div>

---

`dexrs` lifts Android Dalvik bytecode (`DEX 035–041`, multidex APKs) into a single verified SSA intermediate representation, recovers types, control flow, and Java/Kotlin idioms, and prints recompilable source code — backed by an integrated symbol/cross-reference program model and a re-lowering semantic verifier.

> **Find `dexrs` useful for Android reverse engineering, malware analysis, or compiler research?**
> A ⭐ on GitHub helps others discover the project and supports Phase 5 work on the persistent cache daemon, LSP/MCP transports, and performance tuning.

---

## ✨ Why `dexrs`?

- **Memory-safe & hostile-input hardened** — `#![forbid(unsafe_code)]` across library crates (only `memmap2` in `dexrs-container`), only **4 external runtime dependencies** (`memmap2`, `miniz_oxide`, `sha2`, `rayon`), bounded fuel on every stage, and zero panics on truncated or mutated DEX/APK inputs.
- **Deterministic & fast at production scale** — Exports a **112,887-class / 7.0M-instruction** production Kotlin APK (`151 MB`, 10 DEX files) in **~52 s** on 16 threads (`--verify off`), **byte-identical at 1 vs 16 threads**.
- **Extensible, zero-cost plugin architecture (`dexrs-plugin`)** — Ships with two first-party plugins wired through optional Cargo features (`--no-default-features` compiles them out cleanly) and strictly neutral (byte-identical output) when disabled:
  - **`string-decrypt` plugin (`dexrs-deobf`)** — Fuel-bounded constant & key-table evaluator, emulated JDK/JCE decryption (`Cipher`, `Mac`, `MessageDigest`, `Base64`, `BigInteger`), and reflective call/field de-indirection.
  - **`smart-naming` plugin (`dexrs-naming`)** — Hierarchy-aware variable, field, class, and accessor naming via pluggable name providers.
- **First-class Kotlin recovery (`--target kotlin`)** — Decodes `kotlin.Metadata`, resolves R8-obfuscated Kotlin runtime roles by structure (not name), recovers properties, `data class` / `object` / `companion` / `by` delegation, default arguments, `when`, string templates, lambdas, Jetpack Compose boilerplate, and coroutines: suspend state machines are inverted back to `suspend fun` and suspend lambdas (loops and `try` included, plus `suspendCoroutine`, `suspendCancellableCoroutine` and `suspendCoroutineUninterceptedOrReturn`), and four R8 transformations are inverted (merged continuations, outlines, enum unboxing, inlined accessors).
- **Semantic verification (`--verify <off|report|enforce>`)** — Re-lowers emitted Java and Kotlin AST back to SSA independently and checks simulation-based equivalence against the original IR (`off` by default for Java, `enforce` by default for Kotlin; `100%` tier-1 acceptance across Java and Kotlin d8/R8/Compose fixtures, `1,261/1,261` Java + `625/625` Kotlin mutation-test kill rate, 16/16 negative coroutine & Compose soundness checks). Never silently drops semantics: unrecoverable methods degrade through explicit fallback tiers (`expr → stmt → IR listing → smali`).
- **Editor-ready without slowing down the decompiler** — Opt-in `--nav` exports exact UTF-16 identifier cross-references, per-method tiers, rename provenance, and fold records (`nav.jsonl`), paired with `disasm --offsets` and `--progress=json` (zero overhead when off).

---

## 🚀 Quickstart

### Build from source

Requires **Rust 1.85+**. (Optional: JDK 17+ on `PATH` enables `string-decrypt`'s isolated JCE/JDK helper process.)

```bash
git clone https://github.com/Arsylk/dexrs.git
cd dexrs
cargo build --release -p dexrs --bin dexrs
```

The compiled binary is at `target/release/dexrs`.

### Common commands

```bash
# Inspect an APK or DEX container
dexrs info app.apk

# Disassemble a class to reassemblable smali (optionally with DEX code-unit offsets)
dexrs disasm app.apk --class com.example.Auth --offsets

# Decompile one class to Java with the string-decrypt and smart-naming plugins enabled
dexrs decompile app.apk --class com.example.Auth \
  --plugins string-decrypt,smart-naming \
  -P string-decrypt.min-sdk=21

# Export an entire APK to Kotlin (with Java fallback where needed) + navigation index
dexrs export app.apk -o ./out --target kotlin --nav --progress=json

# List compiled-in plugins and every -P option
dexrs plugins
```

---

## 🔬 Plugins in Action (`string-decrypt` + `smart-naming`)

On `AliCrackme_1.apk` (`k2015.a1.Check`) — protected with XOR string tables, `BigInteger` division decoding, and chained reflection (`Class.forName` / `getMethod` / `getField` / `invoke`) — enabling the `string-decrypt` and `smart-naming` plugins collapses **5,578 lines** of obfuscated bytecode down to **61 lines** of clean, recompilable Java:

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
<summary><strong>See before (5,578 lines without plugins) &amp; Kotlin / coroutine output samples</strong></summary>

Without `--plugins string-decrypt,smart-naming`, the same class contains obfuscated `BigInteger` byte arrays and reflective `Class.forName` / `Method.invoke` / `Field.get` chains:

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

Under `--target kotlin`, `dexrs` reconstructs Kotlin declarations (`fx.kotlin.basics.Account`) and inverts `ContinuationImpl` / `RestrictedSuspendLambda` coroutine state machines back into `suspend fun` and sequence builders (`fx.kotlin.coroutines.CoroutinesKt`):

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

---

## 📊 Verified Engineering Metrics

Every milestone is gated by differential oracles (`dexdump`, `baksmali`, `javap`, `javac`, `kotlinc`, JVM execution equivalence, and real production APKs):

| Dimension | Measured Result |
|---|---|
| **Instruction & format parity** | `100%` agreement with `dexdump -d` across fixtures & `7.0M` real-APK instructions; `100%` `baksmali` / `smali` round-trip |
| **Type inference oracle** | `100%` determined agreement across Java & Kotlin debug corpora; `0` panics on hostile/mutated DEX |
| **Java & Kotlin re-lowering verifier (`V1`, `V2`)** | **`100.0%`** tier-1 acceptance on all Java fixtures (`1,733/1,733`: d8 debug, d8 release, R8) and all Kotlin fixtures (`333/333` d8, `360/360` R8, `23/23` Compose with `20` `AcceptedCanonical`); **`1,886/1,886` (`100%`)** mutation kills; **16/16** negative coroutine/Compose checks |
| **Kotlin coroutine inversion (`K4` + fallback reduction)** | **`88/90` (`97.8%`)** of fixture state machines inverted (`coroutines` / `coroutinesx`, d8 & `.r8`, none excluded); production APK: **`5,291/11,187` (`47.29%`)** machines rewritten (`15.07%` at K4), `0` raw state machines printed in `20,710` `.kt` files |
| **Kotlin recompile (`kotlinc` 2.4.21)** | **`76.3%`** (`360/472`) d8 and **`76.1%`** (`359/472`) R8 of Kotlin methods across 20 fixture sets recompile (`29.4%` / `24.2%` before the fallback-reduction stage) |
| **Packer corpus fallback rate (`E1`, 321 APKs)** | Plain Java: **`0.079%`** (`5,071 / 6,394,438`, max packer group `0.190%`, down from `0.509%`); `--target kotlin`: **`0.409%`** (`25,652 / 6,273,678`, down from `1.561%` + 3 timeouts); `5,343` proven packer-hollowed / verifier-rejected bodies counted apart; `0` failures/timeouts |
| **Execution equivalence** | **`0`** behavioral divergences across Java & Kotlin execution oracles (`6,483` Kotlin calls + full Java domain) |
| **Determinism & neutrality** | **`0` diffs** at `1` vs `16` threads (`192` fixtures + 2 production APKs); **`0` diffs** with plugin crates compiled in vs out |
| **Scale & speed** | `151 MB` / `112,887`-class production APK exported in **~52 s** (16 threads, Java & Kotlin `--verify off`; Kotlin default `--verify enforce` also completes with `0` errors); `--nav` overhead `< 10%` |
| **Control-flow readability (`R2`, 6 corpora)** | Across ~540k methods: `else-if` chains **+39.4%**, `for` loops **+21.3%**, `for-each` **+10.0%**, nested `if` → `&&` **-98.7%**, multi-catch **-94.4%**, inverted guards **-93.7%**, return sinking **-56.6%**, loop labels **-56.9%**, total labels **-30.6%**, **0** tier regressions, `--no-tidy` byte-identical |
| **AliCrackme `Check` deobf** | **5,578 lines → 61 lines**, recompiles cleanly under `javac` |

---

## 🏗 Architecture

`dexrs` is structured as an acyclic **21-crate Rust workspace** where each crate has a single responsibility and a written design contract under [`docs/`](docs/ARCHITECTURE.md):

```
APK / DEX (mmap)
  └─▶ dexrs-container ──▶ dexrs-format ──▶ dexrs-insn ──▶ dexrs-smali
                              │
                              ▼
                         dexrs-model (symbols, hierarchy, xrefs) + dexrs-classfile
                              │
                              ▼
                         dexrs-lift ──▶ dexrs-ir (verified SSA)
                                            │
                       [optional] dexrs-deobf (constant / cipher / reflection IR stage)
                                            │
                                            ▼
                         dexrs-types ──▶ dexrs-structure ──▶ dexrs-ast
                                                                │
                       dexrs-idioms + dexrs-kotlin + [optional] dexrs-naming
                                                                │
                                                                ▼
                         dexrs-verify (re-lower & simulate) ──▶ Java / Kotlin + .map + nav.jsonl
```

<details>
<summary><strong>Workspace crates &amp; design contracts</strong></summary>

| Layer | Crates | Contract |
|---|---|---|
| **Format & disassembly** | `dexrs-insn`, `dexrs-format`, `dexrs-container`, `dexrs-smali`, `dexrs-classfile`, `dexrs-json` | [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) |
| **Model & SSA IR** | `dexrs-model`, `dexrs-ir`, `dexrs-lift` | [`docs/MODEL.md`](docs/MODEL.md), [`docs/IR.md`](docs/IR.md) |
| **Decompilation pipeline** | `dexrs-types`, `dexrs-structure`, `dexrs-ast`, `dexrs-idioms`, `dexrs-decompile` | [`docs/TYPES.md`](docs/TYPES.md), [`docs/STRUCTURE.md`](docs/STRUCTURE.md), [`docs/DECOMPILE.md`](docs/DECOMPILE.md) |
| **Kotlin & verifier** | `dexrs-kotlin`, `dexrs-verify` | [`docs/KOTLIN.md`](docs/KOTLIN.md), [`docs/VERIFY.md`](docs/VERIFY.md) |
| **Plugins & CLI** | `dexrs-plugin`, `dexrs-naming`, `dexrs-deobf`, `dexrs`, `dexrs-testkit` | [`docs/PLUGINS.md`](docs/PLUGINS.md), [`docs/DEOBF.md`](docs/DEOBF.md) |

</details>

---

## 🗺 Roadmap

| Phase | Scope | Status |
|---|---|---|
| **Phase 0–2** | Zero-copy DEX 035–041, instruction decoder, `baksmali`-exact smali, program model & xrefs, verified SSA lifter, `kotlin.Metadata` protobuf decoder | ✅ Complete |
| **Phase 3** | Framework class sets (`android.jar`), type inference, control-flow structuring, idiom & readability passes, deterministic Java export + oracles | ✅ Complete |
| **Plugins & R1** | Compile-time plugin API, `smart-naming`, `string-decrypt` (static evaluator + isolated JDK helper + reflection de-indirection), char literals & exact anonymous-class inlining | ✅ Complete |
| **Navigation (`N1`)** | Opt-in zero-cost `export --nav` (`nav.jsonl` v1), `export --progress=json` (plus interactive stderr progress / `--no-progress`), `disasm --offsets` | ✅ Complete |
| **Error-rate & readability (`E1`, `R2`)** | Packer-hollowed & verifier-rejected placeholders (`tiers.hollowed`), Java/Kotlin fallback reduction (`0.509% → 0.079%` Java, `1.561% → 0.409%` Kotlin over 321 APKs, 0 timeouts), and exact control-flow readability passes (`multi-catch`, `jump to return`, `nested conditions`, `return sinking`, `else-if` formation, inverted guards, declaration narrowing & widened `for` init) | ✅ Complete |
| **Phase 4 (Kotlin & Verify)** | `K0–K1` fixtures/foundation, `K2a` declarations, `K2b` expressions, `K3` lambdas & Compose, `V1` Java verifier, `K4` coroutine inversion & 4 R8 inversions, fallback reduction (9 Kotlin AST forms, R8-renamed kotlinx builders; recompile 76.3% d8 / 76.1% R8, production APK coroutines 47.29%), `V2` Kotlin verifier (100% d8/R8/Compose tier-1, 16/16 negative checks, 625/625 Kotlin mutation kills), `K5` gate | ✅ Complete |
| **Phase 5** | Persistent cache daemon, on-demand LSP & MCP transports, persistent user renames/comments, per-method perf tuning | 📋 Planned |

Full stage-by-stage acceptance criteria live in [`docs/ROADMAP.md`](docs/ROADMAP.md).

---

## 🧪 Development & Testing

```bash
scripts/check.sh              # preflight, fmt, clippy -D warnings, docs, plugin neutrality, tests (passes reused per test binary)
scripts/check.sh --preflight  # only the prerequisites (jars, JDK, SDK, nextest), in about a second
scripts/check.sh --apk        # plus real-application tests (set DEXRS_APKS=a.apk:b.apk)
scripts/build-fixtures.sh     # rebuild Java/Kotlin/smali/deobf fixtures reproducibly
```

See [`docs/TESTING.md`](docs/TESTING.md) and [`CONTRIBUTING.md`](CONTRIBUTING.md) for oracle details and engineering conventions.

---

## 🙏 Acknowledgements

A deep and heartfelt thank-you to **[skylot](https://github.com/skylot)**, the author of **[jadx](https://github.com/skylot/jadx)**, and the entire jadx community.

`jadx` has been the cornerstone of open-source Android, DEX, and Java reverse engineering for over a decade — setting the bar for decompiler quality, usability, and real-world resilience against Android toolchains and obfuscators. `dexrs`'s `smart-naming` and `string-decrypt` plugins originated from custom jadx plugins, and much of our understanding of Dalvik/d8/R8 corner cases owes a direct debt to skylot's extraordinary work and open-source stewardship.

---

## 📄 License

Licensed under the **Apache License, Version 2.0** — see [`LICENSE`](LICENSE) for details.
