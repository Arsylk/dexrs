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

Crates: `dexrs-types`, `dexrs-structure`, `dexrs-ast`, `dexrs-decompile`,
CLI `decompile` and `export`.

Acceptance:
- Java fixture corpus: decompile, then recompile with `javac`; report the pass
  rate per sample directory. Target for the phase: 80% of samples recompile.
- No panics on (apk) both real APKs; every method ends in a tier and the tier
  distribution is reported.
- Full export of the 151 MB APK in under 60 s on 16 threads (Phase 5 brings
  this to the budget in the architecture).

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
