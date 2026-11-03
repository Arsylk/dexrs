# Testing

Correctness is the first goal, so tests are part of every phase, not a later
phase. Four kinds exist and all four are required for a crate to be done.

## 1. Unit tests

Next to the code, `#[cfg(test)] mod tests`. Hand-built byte sequences for
every structure (good, truncated, out of range, bad LEB128, bad MUTF-8), every
opcode format, every encoded value type, every debug-info opcode.

## 2. Fixture tests

`fixtures/src/{java,kotlin,smali}/...` holds sources. `scripts/build-fixtures.sh`
compiles them into `fixtures/dex/<name>.dex` and records reference output in
`fixtures/ref/<name>.dexdump.txt` (`dexdump -d -f`) and
`fixtures/ref/<name>.baksmali/` (one `.smali` per class). Built DEX files and
reference output are committed so tests run without the toolchain.

Fixture sets:

- `java/`: one directory per language feature, mirroring the integration
  sample directories of jadx (arith, arrays, conditions, enums, generics,
  inner, invoke, java8, loops, switches, synchronize, trycatch, types, ...).
  Compiled with `javac -g -parameters --release 17` then `d8 --debug`, and
  again with `d8 --release` into `<name>.release.dex`.
- `kotlin/`: idioms the Kotlin passes must recover (properties, data classes,
  lambdas, when, safe calls, string templates, coroutines, sealed classes,
  companions, extension functions, inline classes, default arguments,
  Compose-free). Compiled with `kotlinc` then `d8 --debug` and, separately,
  R8 release with a keep-all-but-optimise config into `<name>.r8.dex`.
- `smali/`: hand-written edge cases (unreachable code, odd register use, all
  payload forms, every opcode at least once, deep try nesting, shared
  handlers, exotic MUTF-8).
- `external/`: the Go `dexfile` fixture set copied in with its dexdump oracles
  (DEX 035, 037, 038, 039, 041, container041, release, tiny, multidex.apk).

`dexrs-testkit` enumerates fixtures so every crate iterates the same set.

Reference conventions, fixed by `scripts/build-fixtures.sh` and described in
full in `fixtures/README.md`:

- References of the `external-*` set are gzip-compressed (`gzip -n -9`, so
  rebuilds are byte-identical): `<name>.dexdump.txt.gz` and
  `<name>.baksmali/**/*.smali.gz`. Plain, they would be about 70 MB.
  `dexrs-testkit` inflates them; every other reference is plain text.
- The entries of `external-multidex.apk` are referenced as
  `external-multidex.classes` and `external-multidex.classes2`.
- `dexdump -d -f` prints no annotations. Annotation behaviour is checked
  against the `baksmali` references.
- `baksmali` 3.0.10 disassembles only the first section of
  `external-container041.dex`. The `dexdump` reference covers every section.
- Build-retention annotations and `VALUE_NULL` annotation elements exist
  only in `smali-misc`, because d8 drops build-retention annotations and Java
  cannot express a null annotation element.

## 3. Differential and round-trip tests

- Decoder vs `dexdump -d`: opcode name, operands, and offsets per instruction.
- Disassembler round trip: `dexrs disasm` -> `smali` -> `baksmali` equals
  `baksmali` of the original.
- Model vs the Go `dex-mcp` engine: counts and sets.
- Kotlin metadata vs a JSON oracle from `kotlin-metadata-jvm`.
- Decompiler: recompile with `javac` / `kotlinc`; later, Phase 4 re-lowering.

## 4. Robustness tests

- Mutation: for every fixture, 1,000 single-bit flips and 100 truncations,
  every public entry point must return `Ok` or `Err`, never panic.
- Real applications: when `DEXRS_APKS=/path/a.apk:/path/b.apk` is set, the
  `apk` integration tests parse, decode, lift and (later) decompile every
  class, assert no error from the format layer, and print timings. CI on this
  machine sets it to the two local applications.

## Running

```
scripts/check.sh            # fmt --check, clippy -D warnings, test, doc
scripts/check.sh --apk      # also the env-gated real-APK tests
scripts/build-fixtures.sh   # regenerate fixtures and references
```
