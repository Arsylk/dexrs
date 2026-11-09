# Roadmap

Phases are strictly sequential. A phase is done when every acceptance item is
green in `scripts/check.sh` and the work is committed. Items marked (apk) run
only when `DEXRS_APKS` points at real applications; they are part of the
acceptance criteria all the same.

## Phase 0: foundation

- Workspace, crate skeletons, lints, formatting, `scripts/check.sh`.
- `docs/ARCHITECTURE.md`, `docs/TESTING.md`, `docs/CONVENTIONS.md`.
- Fixture pipeline: `scripts/build-fixtures.sh` compiles Java (javac + d8),
  Kotlin (kotlinc + d8, debug and R8 release) and smali (smali assembler)
  sources under `fixtures/src/` into `fixtures/dex/`, and records `dexdump -d`
  and `baksmali` reference output under `fixtures/ref/`.

## Phase 1: format and instruction set

Crates: `dexrs-format`, `dexrs-insn`, `dexrs-container`, `dexrs-testkit`,
`dexrs` (CLI with `info` and `dump`).

Acceptance:
- `Dex::verify()` passes on every fixture DEX, every DEX in the Go `dexfile`
  fixture set (035, 037, 038, 039, 041, container041, release, tiny, multidex)
  and (apk) every DEX of both real APKs.
- Instruction decoder agrees with `dexdump -d` on opcode, operands and offsets
  for every instruction of every fixture, and (apk) with the Go reference
  dumper on 100% of the 7 M instructions of the real APKs.
- MUTF-8 and LEB128 round-trip property tests.
- Mutation tests: truncating or bit-flipping every fixture at 1,000 positions
  never panics.
- `dexrs dump` prints header, map, tables, class data, code, debug info and
  annotations for a fixture, and `dexrs info` reports an APK in under 100 ms
  for the 9 MB fixture application.

## Phase 2: disassembler, program model, SSA lift, Kotlin metadata

Crates: `dexrs-smali`, `dexrs-model`, `dexrs-ir`, `dexrs-lift`,
`dexrs-kotlin` (decoder only).

Acceptance:
- Smali round trip: for every fixture, `dexrs disasm` output assembles with
  `smali` and `baksmali` of the result equals `baksmali` of the original.
- Model: class/method/field/string counts, subclass and implementer sets and
  reverse-reference counts match the Go `dex-mcp` engine on the fixtures and
  (apk) on both real APKs.
- Lift: `ir::verify()` passes on every method of every fixture and (apk) of
  both real APKs; dominator tree and SSA invariants checked; no method takes
  more than 50 ms to lift.
- Kotlin metadata: decoded structures equal a JSON oracle produced with
  `kotlin-metadata-jvm` for every Kotlin fixture class.

## Phase 3: types, structure, Java output

Crates: `dexrs-classfile`, `dexrs-types`, `dexrs-ast`, `dexrs-structure`,
`dexrs-idioms`, `dexrs-decompile`, and the Phase 3 extensions of
`dexrs-model`, `dexrs-ir`, `dexrs-lift` and `dexrs-smali`
(`docs/DECOMPILE.md` §4). Assets and tools: the class set of `android.jar` in
`assets/framework/`, `tools/javacheck`, an R8 build of every Java fixture
(`java-<set>.r8.dex`). CLI: `classset`, `decompile`, `export`. The contract
is `docs/DECOMPILE.md`; `docs/TYPES.md` and `docs/STRUCTURE.md` hold for
their crates.

Acceptance (`docs/DECOMPILE.md` §13). The recompilation, execution,
declaration, reference-profile and determinism thresholds apply to each Java
variant (d8 debug, d8 release, R8) separately:
- Class files: the declarations reader agrees with `javap` on every class of
  `android.jar` and `java.base`.
- Types: on the d8 `--debug` builds of the Java and Kotlin fixtures
  (`java-<set>.dex`, `kotlin-<set>.dex`), with local bindings withheld,
  determined values agree 100% and inferred values at least 95%
  (`docs/TYPES.md` §6).
- Recompilation: at least 80% of the denominator recompiles at tier 1 or 2
  under the §13.2 protocol, and at least 50% in every set.
- Execution equivalence: no difference at all, with at least 75% of the
  methods the domain can call executed on the recompiled side (§13.3).
- Declarations: no difference on classes that compile (§13.4).
- Reference profile: at least 95% of recompiled methods equal (§13.5).
- Determinism: exports with 1 and 16 threads are byte-identical (§13.7).
- Real applications (apk): no panic; at least 90% of methods with code at
  tier 1 or 2; the 151 MB application exports in under 60 s on 16 threads;
  the 9 MB application's javac results reported (§13.8). The per-method
  budget (no method over 200 ms) is measured and reported but moved to Phase 5
  (decided 2026-11-09): it is performance work on very large units, and the
  export-time budget already bounds the whole.

## Phase 4: Kotlin

Crates: `dexrs-kotlin` passes, Kotlin printer, `dexrs-verify`.

Acceptance:
- Kotlin fixture corpus (debug and R8 release): decompile to Kotlin, recompile
  with `kotlinc`; report the pass rate. Target: 70%.
- Verifier accepts every method that the pipeline marks as expression tier on
  the fixture corpora; rejection rate reported for (apk).

## Phase 5: daemon and performance

- Persistent cache, LSP and MCP transports on one daemon, benchmarks
  (`cargo bench`) against the budgets in `docs/ARCHITECTURE.md`.
- The per-method budget of `docs/DECOMPILE.md` §13.8 (no method over 200 ms,
  own time plus its share of its unit's work), deferred from Phase 3.

## Plugins (planned; a standing design constraint now)

Two jadx plugins of this repository's owner are to be ported as dexrs plugins:
`jadx-smart-var-naming` (variable, field and class names from a known-types table and the class
hierarchy; verified accessors renamed `getX`/`setX`) and `jadx-string-decrypt` (a bounded static
evaluator that rebuilds static key tables, folds opaque constant expressions and pure helper calls,
decrypts strings through emulated JDK calls including `Cipher`/`MessageDigest`/`Mac`/Base64, removes
reflective indirection and dead feeder code, and runs user-registered replacement pipelines).
Plugins are compile-time crates behind cargo features registering into hook points; runtime
pipelines go through an out-of-process JSON protocol (Phase 5's transports). Every change to the
pipeline keeps room for these hooks, and none may hard-wire what they need to replace:
- **Naming**: local and parameter names (§7 of `docs/DECOMPILE.md`) and the alias table (§2) take
  names from a provider, so a plugin can propose base names; a deobfuscation rename of short
  obfuscated names (`a`, `b`) goes through the alias table, deterministic and unique as today.
- **Deobfuscation stage**: an optional step between lift and infer that turns a `MethodIr` into a
  cleaned copy (constants folded, opaque branches removed); the original IR stays for the listing
  tier, every step stays pure, deterministic and fuel-bounded.
- **Passes**: the idiom registries accept passes from outside `dexrs-idioms` (reflection
  de-indirection, cleanup), under the same type-check guard and fuel.
- **Evaluation**: whole-program facts the evaluator needs (static fields written only in `<clinit>`,
  call graph, constant tables) come from `dexrs-model` and the plan, not from re-scans.
