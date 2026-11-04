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
  handlers, exotic MUTF-8), plus `v040`, the only DEX 040 file in the corpus.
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
  every public entry point must return `Ok` or `Err`, never panic. The format
  crate mutates whole files (`dexrs-format/tests/mutation.rs`), the container
  crate whole archives, the CLI whole inputs and checks that everything it
  prints is safe for a terminal (`dexrs/tests/mutation.rs`,
  `dexrs/tests/hostile.rs`). The decoder mutates code items rather than files
  (`dexrs-insn/tests/fixture_mutation.rs`), because a file-level flip rarely
  lands in an instruction stream.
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

## Differential test details

Two independent oracles check the instruction decoder (`dexrs-insn`) and the
code-related parts of the format reader (`dexrs-format`). Both tests live in
`crates/dexrs-insn/tests`, open every input through `dexrs-container` (the
sections of a version 041 container are the logical files of
`dexrs_format::container_sections`, each opened with `Dex::open_at`), and
report every difference with the fixture (and section), class, method,
code-unit offset, the expected line and the actual one. Shared code is in
`tests/common`: the dexdump parser, the refdump printer and the listing
comparison. References are read with `dexrs_testkit::read_ref`, which
inflates `.gz` files itself (every gzip header flag honoured, CRC-32 and
ISIZE checked); `Fixture::dexdump_ref_of` and `Fixture::refdump_ref` find
them plain or gzipped.

### `dexdump -d -f` (`dexdump_diff.rs`)

For every fixture, the reference `fixtures/ref/<name>.dexdump.txt` (`.gz`
for the `external-*` set; `<name>.classes` and `<name>.classes2` for the APK's
entries) is parsed into one section per `Opened` line, and each section is
compared with the matching logical file:

- per class, in `class_defs` order: the descriptor and the access flags;
- per method, direct then virtual in `class_data` order: the class, name,
  prototype and access flags, and whether it has code;
- per code item: `registers`, `ins`, `outs` and `insns size`, the code
  header line (code offset and dotted name), and every instruction line as a
  whole: the file offset, the hex column, the code-unit offset, the mnemonic,
  the width (the distance to the next listed instruction) and the operand
  text, counted separately so that the summary gives a match rate for each;
- the `catches` block (try ranges, typed handlers, then `<any>`), and the
  `positions` and `locals` blocks from the format crate's debug-info decoder,
  line for line.

The operand text is the `Display` of `Insn` with the symbol that dexdump
resolves put in front of the index operand, rendered through the format
crate as dexdump's `indexString` renders it: a string quoted, with `\\`, `\"`,
`\b`, `\t`, `\n`, `\f` and `\r` escaped by name, every other byte below `0x20`
and `0x7f` as three octal digits and all other bytes (MUTF-8 included) as
they are; a type as its descriptor; a field as `Lclass;.name:Ltype;`; a method
as `Lclass;.name:(parameters)return`, followed by `, (parameters)return` for
`invoke-polymorphic`; a prototype as `(parameters)return`. `call_site@` and
`method_handle@` operands have no symbol in dexdump's output either. The test
requires a 100% match on every count; it reads the listings as bytes, since
dexdump writes names and strings as raw MUTF-8.

Not compared: the file header, fields, interfaces, the hidden-API flags, the
trailing `Method handle #` and `Call site #` tables, and annotations, which
`dexdump -d -f` does not print. The references are written by
`scripts/build-fixtures.sh` with the `dexdump` of build-tools 37.0.0.

### The Go reference dumper (`refdump_diff.rs`)

`tools/refdump` is a small Go program over `github.com/arsylk/dexfile`
v0.2.1, a decoder validated against dexdump on a Play Store application. It
prints every instruction of every method with code in a canonical listing that
depends on no decoder's text: one `dex`, `class` and `method` header line per
logical file, class definition and method with code, and one line per
instruction or payload with the code-unit offset, the opcode byte in hex, the
width and the operands as plain integers (registers, then the literal, the
index, the second index and the branch or payload offset), payload contents
included. `tools/refdump/README.md` specifies the format; the test's printer in
`tests/common/refdump.rs` implements it from `dexrs-insn`, and listings are
compared block by block (a header line and its instruction lines), so one
divergent method does not misalign the rest.

- Fixtures: every fixture's listing must equal the committed
  `fixtures/ref/<name>.refdump.txt` (`.gz` for the `external-*` set), one
  listing per fixture covering all of its DEX files.
- Real applications: `apk_refdump_diff`, ignored by default and run by
  `scripts/check.sh --apk`, builds the tool into `tools/refdump/bin` (with
  `GOWORK=off GOFLAGS=-mod=readonly GOPROXY=off`, so it never touches the
  network), runs it on every path in `DEXRS_APKS`, reads its output one DEX file
  at a time and diffs it in memory against the dex-rs listing. It requires zero
  differences and prints the instruction counts and the time spent printing,
  waiting for the tool and comparing. Without a `go` on `PATH` it fails and
  says why; `--skip apk_refdump_diff` leaves it out.

A block counts as a difference when it is missing, extra, out of order, or
under another class or DEX file than in the reference.

### Regenerating the references

`scripts/build-fixtures.sh` rebuilds the fixtures and their dexdump and
baksmali references, and rewrites the refdump listings of the fixtures it built
through `tools/refdump/regen-fixtures.sh [fixture ...]` when a `go` is on
`PATH`; without one it keeps the listings and warns that they may be stale
(`EXTERNAL_REF_GZIP=0` writes the external ones plain). Both are
deterministic: rebuilding unchanged fixtures leaves every reference
byte-identical, and `refdump_diff.rs` fails with the name of any fixture whose
listing is missing.
