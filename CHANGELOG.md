# Changelog

All notable changes to `dexrs` are documented in this file.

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
