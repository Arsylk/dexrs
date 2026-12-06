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

- `java/`: one directory per language feature (annotations, arith, arrays,
  conditions, debuginfo, enums, generics, inner, interfaces, invoke,
  invokedynamic, loops, statics, strings, switches, synchronize, trycatch,
  types), plus two sets added in Phase 3 for constructs the others lack:
  `java17` (records, sealed hierarchies, switch expressions with `yield`,
  pattern-matching `instanceof`, text blocks and `assert`, each reachable from
  static methods with primitive or `String` parameters) and `records34`
  (records that stay records in the DEX). Compiled with `javac -g -parameters
  --release 17 -encoding UTF-8 -Xlint:none` plus the set's `javac.flags`
  (every `.java` file of the set except those under `harness/`, which holds
  drivers of the execution oracle), then three times, each into its own file:
  `d8 --debug` into `java-<set>.dex`, `d8 --release` into
  `java-<set>.release.dex`, and R8 into `java-<set>.r8.dex` with exactly the
  command of `docs/DECOMPILE.md` §13.1 (`--release --min-api <api>
  --no-minification --lib <android.jar>`, the set's `d8.flags`, and
  `fixtures/src/java/r8-default.cfg`: `-keep class ** { *; }`,
  `-dontobfuscate`, `-keepattributes *`). Two per-set files shape the new
  sets. `java17/d8.flags` passes `--force-passthrough-assertions` to all three
  builds, because d8 and R8 delete javac's assertion code when they write DEX,
  leaving only the `$assertionsDisabled` field. `records34/jvm.flags` (options
  for the JVM of d8 and R8, given to the SDK's d8 launcher as `-J` arguments)
  sets the internal property `com.android.tools.r8.emitRecordAnnotationsInDex`,
  and `records34/api` is 34. Without the property, d8 9.2.4 and R8 9.5.28
  desugar records at every API level: below 35 into
  `com.android.tools.r8.RecordTag` subclasses, which is what `java17` holds at
  API 26, and from 35 into `java.lang.Record` subclasses with generated
  `equals`, `hashCode` and `toString` and no `dalvik.annotation.Record`. With
  it, all three `records34` builds keep the `java.lang.Record` superclass, the
  `dalvik.annotation.Record` annotation and the `ObjectMethods` call sites.
- `deobf/` (plugin phase): the Java sources of `jadx-string-decrypt`'s test
  samples (`overhaul`, `opaque`, `seedpool`, `scratch`, `stringfog`,
  `crypto`), each with an oracle-only `stubs/` directory that is compiled for
  running the originals and never dexed (`opaque` also has `stubs-low/` and
  `stubs-high/`, layered over `stubs/`, for the assumption mode), and three
  sets written for dexrs (`docs/DEOBF.md` §13.1), which use only the JDK and
  have no stubs: `trust` (§4.1's fifth assumption from both sides, and the
  package `ri` of plugin run P4c's rules), `forward` (forwarding wrappers,
  §9) and `appkey` (appended-key decryptors, §11.2). A set's `synthetic`
  file lists binary class names that the build marks `ACC_SYNTHETIC` in
  their class files before dexing (javac cannot write the flag; the oracles
  run the classes as javac wrote them). Built like the Java sets (d8
  `--debug`, d8 `--release`, R8 keep-all) at `--min-api 21`, with a
  `manifest.tsv` of expected folds (`docs/DEOBF.md` §13).
- `kotlin/`: 20 sets (11 original: `basics`, `classes`, `collections`,
  `control`, `coroutines`, `delegation`, `functions`, `generics`, `lambdas`,
  `special`, `strings`; 9 added in Phase 4 stage K0: `compose`, `concat18`,
  `coroutinesx`, `jvmdefault`, `jvmdisable`, `legacy` at `-language-version 2.0
  -api-version 2.0` -> metadata version `2.0.0` because kotlinc 2.4.21 rejects
  1.9, `multifile`, `objects`, `runtime`). Compiled with `kotlinc` (with each
  set's `kotlinc.flags`, `plugins` and `classpath`) into four DEX variants per
  set (80 Kotlin DEX files total, `docs/KOTLIN.md` §10.1): `kotlin-<set>.dex`
  (`d8 --debug`), `kotlin-<set>.r8.dex` (R8 keep-all, `-dontobfuscate`,
  `-keepkotlinmetadata`), `kotlin-<set>.r8o.dex` (R8 obfuscating with stdlib
  and set libraries as program input, per-set `keep.cfg`, `-keepkotlinmetadata`,
  recording `fixtures/ref/kotlin-<set>.r8o.mapping.txt` and class-file archive
  `fixtures/dex/kotlin-<set>.r8o.jar` via `-applymapping`), and
  `kotlin-<set>.r8s.dex` (same without metadata). Each set records its jar
  coordinates and SHA-256 digests in `fixtures/ref/kotlin-<set>.classpath`.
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
- Build-retention annotations exist only in `smali-misc`, because d8 drops
  them. Java cannot express a null annotation element, so `VALUE_NULL`
  annotation elements exist only in `smali-misc` and in the
  `dalvik.annotation.Record` annotations of the `java-records34` builds, whose
  `componentSignatures` hold `null` for a component without a generic
  signature.
- The sealed hierarchies of `java17` reach its DEX files without their lists
  of permitted subclasses: at API 26 d8 and R8 write no
  `dalvik.annotation.PermittedSubclasses`, which they do from API 34 (the
  sealed interface of `records34`).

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
  lands in an instruction stream; the lifter does the same
  (`dexrs-lift/tests/mutation.rs`).
- Real applications: when `DEXRS_APKS=/path/a.apk:/path/b.apk` is set, the
  `apk` integration tests parse, decode, lift and (later) decompile every
  class, assert no error from the format layer, and print timings. CI on this
  machine sets it to the two local applications.
- Obfuscated samples: `DEXRS_DEOBF_SAMPLES` names a directory outside the
  repository holding `AliCrackme_1.apk`, `com.mistral.jon.classes.dex`,
  `CrackMe_OLLVM.apk` and `gemalto.heavy-obfuscate6.dex` (`docs/DEOBF.md`
  §13.1, §13.4). The tests that read it are `#[ignore]` and skip, saying why,
  when it is unset or not a directory; `scripts/check.sh --apk` sets it, to
  `/opt/github/dex-rs-samples` unless it is already set. The deobfuscation
  tests that export through the `dexrs` binary read `DEXRS_EXPORT_THREADS`
  (the `--threads` of every export; unset, the binary's default).

## Running

```
scripts/check.sh                     # preflight, fmt --check, clippy -D warnings, doc, neutrality, tests
scripts/check.sh --apk               # also the env-gated real-application tests
scripts/check.sh --preflight [--apk] # only the prerequisites, in about a second, no build
scripts/check.sh --no-cache          # run every test; reuse no recorded pass
scripts/check.sh --skip-if-unchanged # reuse a passing receipt when the git tree is unchanged
scripts/build-fixtures.sh            # regenerate fixtures and references
```

`check.sh` needs cargo-nextest (at least the version `.config/nextest.toml`
requires, 0.9.152) and `python3`; there is no `cargo test` fallback. The parts
that are easier in Python (the preflight, the test-result cache, the receipt)
are in `scripts/check_helper.py`, run with `python3 -I`, standard library only.
The steps run in this order, the fast ones first so that they stop a run
before the tests do:

1. preflight (below);
2. `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D
   warnings`, `cargo doc --workspace --no-deps` with `RUSTDOCFLAGS="-D warnings"`;
3. plugin neutrality (`docs/PLUGINS.md` §7; two `cargo build --release`
   binaries, also `scripts/check.sh --neutrality` on its own);
4. `test (dev)`, then `test (release: oracles & deobf)` (below);
5. with `--apk`, `apk tests`.

### Preflight

`check.sh --preflight` (and the start of every full run, before any build)
checks, in about a second, everything the tests need from outside the
repository and prints one line per missing item, then exits 1:

- cargo-nextest, at the version `.config/nextest.toml` requires;
- every coordinate of `fixtures/src/*/*/classpath` is recorded in its
  `fixtures/ref/<lang>-<set>.classpath`, and every coordinate recorded there
  resolves the way `dexrs_testkit::ktcheck::resolve_kotlin_coord` resolves it
  (`KOTLIN_STDLIB`, `JADX_LIB`, `GRADLE_CACHE`, `fixtures/build/lib`) to a
  file with the recorded SHA-256 (for an `@aar` not yet extracted, its
  `classes.jar`);
- the Compose runtime `.aar` and compiler plugin ktcheck's self-test needs
  (`tools/ktcheck` `SelfTest.findComposeRuntime`, `KTCHECK_COMPOSE_RUNTIME`,
  `KTCHECK_COMPOSE_PLUGIN`);
- the jadx distribution's jars the tests take from `JADX_LIB` (smali 3.0.10,
  guava, kotlin-metadata-jvm, kotlin-stdlib, kotlinx-coroutines, antlr,
  stringtemplate, jcommander), R8 (`R8_JAR`, else `r8-9.5.28.jar` there), `d8`
  on `PATH` with its `d8.jar`, the SDK's `android-37.0/android.jar`;
- the JDK of the oracles (`JAVACHECK_JAVA_HOME`, else `java`, `javac`,
  `javap` on `PATH`): JDK 25, the one the references were made with, with
  `lib/ct.sym`; kotlinc's `lib/kotlin-compiler.jar`; `go`; `unzip`;
- with `--apk`, every file of `DEXRS_APKS` and the four samples in
  `DEXRS_DEOBF_SAMPLES` (both defaulted as the apk step defaults them).

It warns, without failing, when no JDK 21 is installed (no `check.sh` test
uses one; `tools/javacheck/README.md` checks behaviour on it), when less than
20 GiB is free under the target directory and when less than 8 GiB of memory
is available.

### Test-result cache

Each nextest step lists its tests first (`cargo nextest list --message-format
json`, which builds them), then runs only the test binaries it cannot reuse,
and records the outcome from nextest's JUnit report
(`$CARGO_TARGET_DIR/nextest/<profile>/junit.xml`, `.config/nextest.toml`).
The cache is `$CARGO_TARGET_DIR/test-cache/<step>.json`, one record per test
binary: the SHA-256 of the binary file, the hash of the step's run-time
inputs, the hash of the names of the tests the step selects in it, and
whether every one of them passed. On the next run of the step, a binary whose
three hashes match a passing record is left out of the run (`-E '<filter> &
not (binary_id(=...) | ...)'`) and its tests count as passed; the step's
`== cache (<step>): reusing R of B binaries ...` line says how many and why
the others run (never recorded or failed, binary changed, inputs changed, test
selection changed, not cacheable), and names the inputs that changed. A
binary's SHA-256 covers every crate it links and every file compiled into it
(`include_str!`, `#[path]` modules), so a change to one test file reruns that
binary, and a change to a core crate reruns most of them. `--no-cache` runs
everything and records the results again. File digests are remembered by
size, modification time and inode in `test-cache/filehash.json`, so a rerun
hashes only what changed (the first run hashes the 25 GB of test binaries in
about 7 s).

The inputs hash covers what the tests read at run time that is not compiled
in (an audit of the test code for `std::fs` reads, `read_dir` walks,
`Command::new` tools and `env::var` names):

- repository files, by SHA-256, tracked and untracked but not ignored:
  `fixtures/`, `tools/` (the Java and Go tools the tests build), `assets/`,
  everything under `crates/` but the Rust sources outside `tests/data/`, the
  `Cargo.toml` files and Markdown outside `tests/`, plus `.config/nextest.toml`
  and `scripts/build-fixtures.sh`. `docs/`, the README files, `.github/` and
  `check.sh` itself are not read by any test;
- files outside the repository, by size and modification time:
  `fixtures/build/lib`, every file of `JADX_LIB`, the Gradle cache directories
  of every recorded coordinate and of the Compose runtime and
  `collection-jvm`, the `android.jar` candidates, the JDK's `ct.sym` and
  `release` file, the R8 jar, `d8.jar`, kotlinc's compiler jar,
  `build.txt`, `kotlin-stdlib.jar` and Compose plugin, the applications of
  `DEXRS_APKS` and the two default ones, the files of `DEXRS_DEOBF_SAMPLES`,
  `target-shared/{k1-base,p4c-base}/dexrs`, and any file an environment
  variable below names;
- tools: the resolved `java`, `javac`, `javap`, `kotlinc`, `go`, `unzip`,
  `dexdump`, `go version`, `rustc -vV`, `cargo nextest --version`;
- the environment: `DEXRS_*`, `JADX_LIB`, `GRADLE_CACHE`, `KOTLIN*`,
  `KTCHECK_*`, `JAVACHECK_*`, `JAVA_HOME`, `JAVA`, the JVM option variables,
  `SMALI_*`, `R8_JAR`, `KMDUMP_CP`, `VERIFY_*`, `UPDATE_GOLDEN`,
  `ANDROID_HOME`, `ANDROID_SDK_ROOT`, `HOME`, `GO*`;
- the step: its cargo and nextest profiles and `RAYON_NUM_THREADS`;
- for the tests of the `dexrs` package, the SHA-256 of the `dexrs` binary of
  the same profile, which they run through `CARGO_BIN_EXE_dexrs` (every
  package's non-test binaries, from the list).

Left out on purpose: `target-shared/` (the oracle results and class sets
there are caches named after their own inputs), the tools' build directories
(`tools/*/build`, `tools/*/bin`, named after their sources and JDK, or rebuilt
by `go build`), `PATH` (the tools it resolves are hashed instead), `TMPDIR`,
and `RUST_TEST_THREADS` / `NEXTEST_TEST_THREADS` (they cap parallelism and
server pools; the timing tests run alone either way). Never reused:
`dexrs::nav_cli`, which builds and runs the Go indexer of
`/opt/github/dexrs.nvim`, another repository's working tree (`NOT_CACHED` in
`scripts/check_helper.py`). Doctests always run (about 5 s).

### Tree-fingerprint receipt (`--skip-if-unchanged`)

At the start of a full run, `check.sh` computes a deterministic SHA-256 fingerprint over
`git rev-parse HEAD`, `git diff --binary HEAD`, and the sorted paths and SHA-256 digests of all
untracked non-ignored files (`git ls-files --others --exclude-standard`). When the run exits 0
and the fingerprint at completion still matches the start (the tree was not edited mid-run),
`check.sh` writes a JSON receipt to `--receipt <path>` (default:
`${CARGO_TARGET_DIR:-target}/check-receipt.json`) holding `tree_hash`, `apk`, `exit`,
`elapsed_s`, `timestamp`, and the `== result (...)` lines. Passing `--skip-if-unchanged` checks
that receipt first and exits 0 immediately (replaying the cached result lines) when
`tree_hash` matches, `exit == 0`, and `apk == 1` whenever `--apk` was requested.

### Test runner

The test steps:

- `test (dev)` runs `cargo nextest run --workspace -E "not ($HEAVY_ORACLES)"` at
  the `dev` profile (`opt-level = 0`, keeping every unit test, every stack-depth overflow test
  such as `dexrs-deobf::budget`, and all non-oracle `dexrs-deobf` tests in debug) followed by
  `cargo test --doc --workspace`.
- `test (release: oracles & deobf)` runs `cargo nextest run --cargo-profile release-test
  -p dexrs -p dexrs-deobf ... -E "($HEAVY_ORACLES) | package(dexrs-deobf)"` (the 11 packages
  holding those binaries) followed by `cargo test --doc --profile release-test -p dexrs-deobf`.
  Heavy whole-corpus integration oracle, fuzz, and scale binaries (`HEAVY_ORACLES` in
  `scripts/check.sh`) run once at `opt-level = 3`, while all other `dexrs-deobf` tests run in
  both `dev` and `release-test` (checking evaluator arithmetic under the optimiser).
- The apk step is `cargo nextest run --workspace --profile apk --cargo-profile
  release-test --run-ignored only -E 'test(apk)'`, the ignored tests whose
  names contain `apk` (no doctest is ignored).

`HEAVY_ORACLES` is the one place the dev/release split is written down, and it
cannot drift silently either way: the release step stops before running
anything when an entry names no test binary of the build, and the dev step
fails when one of its tests runs longer than `DEXRS_DEV_TEST_BUDGET_S`
(default 300 s; the longest dev test, a javacheck self-test, takes about
72 s, while a heavy oracle at `opt-level = 0` takes many minutes), naming
the binary to move. A reused binary is checked against the longest test time
of its record.

Concurrency, in `.config/nextest.toml` and `scripts/check.sh`:

- At most 8 tests at once by default. nextest reads `NEXTEST_TEST_THREADS` (or
  `-j`), not `RUST_TEST_THREADS`; `check.sh` exports
  `NEXTEST_TEST_THREADS=$RUST_TEST_THREADS` when only the latter is set, so
  `RUST_TEST_THREADS=4 scripts/check.sh` runs at most 4 tests at once.
  `check.sh` takes no `-j`; set the variable instead.
- `DEXRS_DEV_TEST_THREADS=<n>` (or `auto`: one per 2 GiB of available memory,
  at most half the CPUs, never fewer than `NEXTEST_TEST_THREADS`) raises the
  test threads of the dev step only. The `jvm` group stays at 3, so the extra
  threads go to the Rust-only tests. Unset, the dev step runs like the others.
- To avoid nested rayon thread oversubscription across parallel nextest slots, `check.sh`
  defaults `RAYON_NUM_THREADS` to `2` during `test (dev)` and `test (release: oracles & deobf)`,
  and to `4` during `apk tests` (which caps `max-threads = 2`). Callers can override
  `RAYON_NUM_THREADS` explicitly; tests that build explicit `rayon::ThreadPoolBuilder` pools
  (such as the 1-vs-16-thread determinism oracles) are unaffected.
- At most 3 at once from the binaries whose tests start long-lived or several
  JVMs (the `jvm` group: the oracle protocols and every binary that calls
  javacheck or ktcheck, the JDK helper's tests, smali's round trip). Each such test may
  hold a javacheck server of 150 to about 500 MB (507 MB seen), exec's child
  JVM of up to 512 MB (2 GB when it re-runs a failure), and
  `DEXRS_ORACLE_JOBS` calls at once in the oracles. Tests that run javac or
  javap once for a fixture are not in the group.
- The four longest tests of the release step (`dexrs-naming::oracle`,
  `dexrs::deobf_oracle`, `dexrs-deobf::oracle`, `dexrs-decompile::exec`) start
  first (`priority = 100`), so that the longest is not the tail of the step.
- The apk step runs in nextest's `apk` profile: at most 2 apk tests at once,
  whatever `NEXTEST_TEST_THREADS` says. Each loads, decompiles and exports
  whole APKs with its own thread pools, and some compile a whole export with
  javac.
- Scale and budget tests (names with `linear`, ending in `_within_budget`, and
  `apk_model_budgets`) run alone (`threads-required = "num-test-threads"`) to keep wall-clock
  telemetry and `VmHWM` peak memory clean. On Linux, `anon_scale`,
  `apk_embedded_set_loads_and_joins_within_budget`, and `apk_model_budgets` gate on
  load-independent CPU time via `dexrs_testkit::CpuTimer` (`/proc/thread-self/schedstat` for
  nanosecond single-thread CPU time, `/proc/self/stat` for whole-process CPU time across rayon
  workers; falling back to wall time on non-Linux) while keeping hard memory budgets
  (`VmRSS`/`VmHWM`) unchanged. Setting `DEXRS_STRICT_WALL_CLOCK=1` additionally enforces the
  wall-clock bounds.
- A test still running after 5 minutes is reported (`SLOW`), and one still
  running after 2 hours is killed with its process group (its javacheck
  servers and their child JVMs) and fails (`TIMEOUT`). The longest test seen
  took 1,530 s.

Other differences from `cargo test`:

- nextest runs every test in a process of its own. The per-process setup
  (`javacheck()` checks its build and runs `javacheck version`, the class sets
  load, each test starts its own javacheck servers) is paid per test instead of
  per binary. The oracle results under `target-shared/oracle` are shared on
  disk either way; two oracle binaries that start at once may both compute a
  set and variant, and the first to finish keeps its result.
- `crates/dexrs/tests/jdkhelper_client.rs` has its own harness: it lists its
  tests for `--list` as libtest does, none for `--list --ignored`, reads
  libtest's `--exact`, `--skip` and `--ignored`, and ignores the values of
  `--format`, `--test-threads` and `--color`. Under nextest (which sets
  `NEXTEST`), a name that matches none of its tests fails the run instead of
  passing with nothing run; under `cargo test` a filter meant for another
  binary matches nothing there, and that passes, as in libtest.

Measured on 3423d77 with these changes (2026-12-06), warm `target-gate`,
`CARGO_BUILD_JOBS=6`, `RUST_TEST_THREADS=3`, another agent's exports running
alongside:

- `check.sh --apk`, empty test-result cache: 2,727 s (the last gate before
  them, K4pf, 2,988 s). Preflight 0.1 s; dev 2,892 passed, 0 failed, 58
  skipped (nextest 636 s); release 503 passed, 0 failed, 10 skipped (nextest
  1,022 s, against 1,224 s before the four longest tests started first); apk
  54 passed, 0 failed (nextest 968 s). The same pass/fail sets as K4pf.
- The same command again at once: 62 s. Every binary reused but
  `dexrs::nav_cli` (5 tests, 3 s); the rest is the cached fmt, clippy and doc
  steps and neutrality's exports.
- With a comment added to `crates/dexrs-decompile/tests/kotlin_pipeline.rs`:
  76 s. One binary rebuilt and run in the release step (12 tests, 12.5 s);
  the dev step does not select it.
- With `GRADLE_CACHE` pointing at an empty directory: stopped by the
  preflight in 0.2 s, exit 1, before any build (the missing Compose runtime
  `.aar` cost K4pf's first gate run 13 minutes).

Earlier measurement, before nextest was required:

On 084afe7 plus these changes (2026-11-18), `check.sh --apk` cold (no
target dir, no `target-shared`), 8 build jobs, `RUST_TEST_THREADS=4`, `nice -n
10`, load average about 6 at the start and 14 to 30 during the debug step:
3,598 s in all, 23,024 s of CPU. fmt 4 s, clippy 27 s, debug tests 2,404 s
(build 110 s, nextest 2,289 s: 2,526 passed, 47 skipped; 13 doctests), release
`dexrs-deobf` 426 s (build 57 s, 365 passed, 8 skipped), doc 8 s, neutrality
87 s, apk tests 642 s (build 132 s, 40 passed). The same commit without the
changes took 15,693 s and stopped in the apk step (cargo test, one-shot
javacheck, release builds with LTO), at a load average of 35 to 105, so the
two runs differ in load as well as in code. The longest single tests bound
the debug step: `dexrs-deobf`'s `oracle` 468 s, `dexrs-naming`'s `oracle`
421 s, `dexrs-deobf`'s `neutrality` 404 s.

#### Output

Every test step of `check.sh` ends with one line:

```
== result (<step>): <P> passed, <F> failed, <S> skipped; <runner>, exit <N>; reused <R> of <B> binaries (<T> tests) from the cache
```

`<step>` is `test (dev)`, `test (release: oracles & deobf)` or `apk tests`.
`<P>` counts the tests that passed in this run, the reused ones (`<T>`) and
the doctests; `<F>` the failed, exec-failed and timed-out tests (nextest's
JUnit report) and failed doctests; `<S>` the tests of the listed binaries
outside the step's selection (ignored tests and, in the apk step, every test
outside the filter), as nextest's own `skipped` counts them, plus ignored
doctests. The receipt keeps these lines. With `--no-cache` the tail reads
`cache not used (--no-cache)`. When the build fails, the line reads `no test
counts reported (the build or the runner failed)`. A failing step stops
`check.sh` after its result line with the runner's exit status: **100 from
nextest**, 101 for a build failure, 3 for a dev test over its time budget. The
script prints `== ok` only when every step passed.

Under nextest, a passing test prints one `PASS [ time] (i/n) <binary> <test>`
line and its output only when it fails (then between `--- STDOUT:` and
`--- STDERR:` markers, and again in the list after the Summary line). There
are no per-binary `test result:` lines except the doctests'. To record a run,
keep the `== result` lines and, for a failure, the `FAIL` / `TIMEOUT` lines
and the output nextest prints after them.

#### Debugging under nextest

- Run one test again: `cargo nextest run -p <crate> --test <binary> <name>`
  (`--cargo-profile release-test` for the release steps, `--run-ignored only`
  for an ignored test). `cargo test -p <crate> --test <binary> <name>` runs the
  same test under libtest.
- `--no-capture` shows a passing test's `println!` and `eprintln!` output,
  `javacheck_or_skip`'s and `jdkhelper_or_skip`'s `skipping ...` lines among
  them, which nextest otherwise keeps per test and shows only for a failure.
- `cargo nextest list -p <crate>` lists what would run; `cargo nextest
  show-config test-groups` shows which tests are in the `jvm` group.

### javacheck processes

The javacheck calls of a test binary go to long-lived `javacheck serve`
processes (see "Test support in `dexrs-testkit`" below);
`DEXRS_JAVACHECK_ONESHOT=1` starts one JVM per call instead, as before. On
2026-11-17 (on afca234), one binary at a time, one-shot against server, back
to back
(wall time, CPU of the JVMs the binary started):

| test binary | one-shot | server |
|---|---|---|
| `dexrs-deobf` `tests/oracle.rs` | 466 s, 848 s | 381 s, 515 s |
| `dexrs-decompile` `tests/exec.rs` | 323 s, 824 s | 294 s, 399 s |
| `dexrs-decompile` `tests/recompile.rs` | 152 s, 533 s | 35 s, 101 s |
| `dexrs-testkit` `tests/javacheck.rs` | 172 s, 509 s | 131 s, 480 s |

The oracle runs set `DEXRS_ORACLE_FRESH`, so that neither reads the other's
results. What remains is javac's own work and the child JVMs of `exec` and
`probe`. `tests/javacheck.rs` changes least: its exec tests are child-JVM
bound, and its equivalence test runs every request in both modes.

### Profiles

- `cargo test` builds with the default test profile (opt-level 0, debug
  assertions and overflow checks on). An opt-level 1 test profile was measured
  (afca234, full debug run at 2 threads: the binaries' own CPU 9,348 s ->
  1,320 s, wall 9,726 s -> 5,508 s, for about four times the compile CPU) and
  not kept: many debug tests guard against a regression through the machine
  rather than an explicit count, and opt-level 1 makes them weaker. Tests run
  on 2 MiB (and smaller) stacks so that a walk recursing once per statement
  overflows (`dexrs-idioms` `tidy_flow`, `tidy5`, `tidy_try`, `labels`,
  `tidy_charlit`;
  `dexrs-structure`, `dexrs-types`, `dexrs-format`, `dexrs-classfile`,
  `dexrs-kotlin`, `dexrs-lift`, `dexrs-ir`, `dexrs-ast`), and opt-level 1
  shrinks the frames 4 to 17 times (median 3.8 times over `dexrs-idioms`), so
  such a walk would fit. Wall-clock bounds sized for opt-level 0
  (`dexrs-decompile`'s `hostile` 600 s in a debug build, `dexrs`'s `info` 10
  s, `dexrs-model`'s `hostile` 10 to 60 s, `dexrs-smali`'s `SCALE_BOUND`,
  `dexrs-json`'s and `dexrs-plugin`'s 60 s, `dexrs-types`' `bounded_work`,
  `dexrs-idioms`' `anon_scale` 60 s and 30 s)
  time code of every crate the pipeline runs, so exempting single crates
  would not keep them: every workspace crate is under one of these tests.
  Keeping a faster test profile needs those tests to assert depths and
  amounts of work instead of overflows and seconds.
  (At opt-level 1 `eval::arith::canon_f64`'s select is also folded away and
  `Math.sqrt(-1.0)` folds to `0xfff8000000000000`: P2's fix still depends on
  the optimiser.)
- Optimising only the dependencies (`[profile.test.package."*"] opt-level =
  3`) changes nothing measurable: the time is in the workspace's own crates
  (`dexrs-deobf`'s `mutation` 2,431 s of CPU against 2,348 s,
  `dexrs-format`'s 1,132 s against 1,163 s). It is not set.
- `[profile.dev]` sets `debug = "line-tables-only"` (inherited by `[profile.test]`, leaving
  `opt-level = 0`, debug assertions, and overflow checks intact). Full `file:line` backtraces
  remain available while cutting `target-*` disk usage substantially and speeding up linking.
- `cargo test --release` uses the `release` profile (thin LTO, codegen-units
  4, `debug = 1`), not `bench`. `check.sh`'s release test steps (the heavy whole-corpus
  oracles + `dexrs-deobf` and the apk tests) use `--profile release-test` instead
  (`[profile.release-test]` in `Cargo.toml`: `inherits = "release"`, `lto =
  false`, `codegen-units = 16`, `debug = "line-tables-only"`; output in
  `target/release-test/`). Opt-level 3
  stays, with debug assertions and overflow checks off, so tests still tell a
  release build by `cfg!(debug_assertions)` and the evaluator's arithmetic is
  still checked optimised (P2's NaN canonicalisation); the check no longer
  covers what LTO alone changes. A clean `cargo test -p dexrs-deobf --no-run`
  at 2 jobs takes 18 min (1,894 s of CPU) in `release` and 5.4 min (525 s) in
  `release-test`. The neutrality check keeps `cargo build --release`: it
  checks the shipped binary. The release-only budgets (the embedded
  class set's 50 ms, `apk_model_budgets`) run on code built without LTO,
  which can only make them stricter.
- Because `test (release: oracles & deobf)` includes `-p dexrs` (default features enabled),
  its unified feature set matches `apk tests` (`--workspace`), reusing all `dexrs-deobf`
  release-test targets without compiling them twice while skipping unrelated non-oracle crates'
  test binaries on non-`--apk` runs.
- Under nextest the debug build of the test binaries runs at most
  `CARGO_BUILD_JOBS` rustc processes at once as before; the largest
  (`dexrs_idioms`) peaks at about 1.1 GB.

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

## Model and Kotlin metadata oracles

Two more tools give Phase 2 its oracles, each with its output format written
down exactly in its README and its references committed under `fixtures/ref`,
one file per fixture file (for `external-multidex.apk` one covering both of its
DEX files), gzipped with `gzip -n -9` for the `external-*` set like every other
reference of that set. `dexrs_testkit::read_ref` reads them plain or gzipped,
and `dexrs_testkit::find_ref(stem, suffix)` finds them.

- `tools/refmodel` (Go, over the `dex-mcp` engine at `/opt/github/dex-mcp` and
  `github.com/arsylk/dexfile` v0.2.1) writes `<name>.refmodel.txt`: one `class`
  line per class definition with its superclass and interfaces, in load order,
  then one `xref` line per method, field, string and type that instructions
  reference, with the number of referencing instructions in the whole artifact,
  in byte order (`LC_ALL=C sort`; `field` before `method`, `string` and
  `type`). Subclass and implementer sets are the class lines read backwards.
  `dexrs-model` prints the same listing from its program model and compares it
  with these on the fixtures, and with the tool run at test time on the real
  applications when a `go` is on `PATH`. The tool's own `go test` requires
  every count to equal the number of instructions that the fixture's
  `dexdump -d -f` reference prints with that symbol's index, and its class
  lines to name the classes of the fixture's refdump listing in order.
- `tools/kmdump` (one Java source file, built with `javac` against the
  smali-dexlib2 3.0.10, guava, `kotlin-metadata-jvm` 2.4.21 and `kotlin-stdlib`
  jars of the jadx distribution) writes `<name>.kotlin-metadata.json`: for
  every class that carries a `kotlin.Metadata` annotation, the annotation's
  elements as dexlib2 reads them and what `KotlinClassMetadata.readStrict` (or,
  flagged, `readLenient`) decodes from them, as one JSON object keyed by class
  descriptor: kind, metadata version, flags, type parameters, supertypes,
  constructors, functions, properties and type aliases with their JVM
  signatures, nested classes, companion, sealed subclasses, enum entries,
  lambdas, and every type as a Kotlin type string. Fixtures without Kotlin
  classes get `{}`; the 80 `kotlin-*` fixtures (60 with metadata; all 20 `.r8s`
  variants hold `{}`) hold 577 classes (49 at `mv 2.0.0` in `legacy`, 528 at
  `mv 2.4.0`), all read strictly. `dexrs-kotlin` decodes the same annotations
  with its own protobuf reader and compares its structures with these. `KmDump --self-test` checks
  the escaping, the layout, the type strings, the flag lists, the selection of
  archive entries, the walk over a container's logical files, the error
  entries of metadata that cannot be written out or overflows the stack, and a
  class written with `kotlin-metadata-jvm` and read back through an
  annotation.

`scripts/build-fixtures.sh` rewrites both files for the fixtures it builds,
after the refdump listings. It runs `tools/refmodel/regen-fixtures.sh
[fixture ...]` when the `go` on `PATH` can load the tool's packages offline,
including the dex-mcp checkout that its `go.mod` names, and
`tools/kmdump/regen-fixtures.sh [fixture ...]` when `JADX_LIB` holds one jar of
each kind the tool needs or `KMDUMP_CP` names the classpath. Without the
toolchain of a tool it keeps that tool's files, also through the wipe of a full
rebuild, and warns that they may be stale. When one tool fails, the other still
runs, and the script fails after both. Both scripts check their tool
before writing anything (`go vet` and `go test`; `javac -Xlint:all -Werror` and
`--self-test`), and `EXTERNAL_REF_GZIP=0` writes the external files plain. The
script's verification pass requires both files for every fixture file, the
class lines of each refmodel listing to name the classes of its refdump listing
in order, and classes in the Kotlin metadata of every `kotlin-*` fixture. Both
tools are deterministic: rebuilding unchanged fixtures leaves both sets of
files byte-identical.

## Phase 3 oracles

The decompiler's oracles (`docs/DECOMPILE.md` §13) need a JDK. Two pieces exist
before the decompiler: `tools/javacheck`, which runs javac and the execution
harness, and the `dexrs-testkit` helpers the Rust drivers use to reach it.

The drivers are `dexrs-decompile`'s tests (`recompile.rs`, `exec.rs`,
`declarations.rs`, `profile.rs`, `determinism.rs`, and `apk.rs` for the real
applications), over the protocol of `tests/common/oracle.rs`. They read:
`DEXRS_ORACLE_ASSERT` (set: assert the acceptance thresholds; unset: print the
numbers and pass); `DEXRS_ORACLE_SETS=a,b` (only those sets);
`DEXRS_ORACLE_JOBS` (sets run at once, default 4); `DEXRS_ORACLE_FRESH` (set:
recompute in the test's scratch directory instead of reusing the results kept
under `target-shared/oracle/<key>`); and `DEXRS_ORACLE_TIDY=0`, which turns
`DecompileOptions::tidy` off for every export and plan of the oracles (no tidy
passes and no tidy printing, `docs/DECOMPILE.md` §8.1; unset or any other
value keeps them on). The tidy setting is part of the cache key, so a run with
it and one without compare the oracles over the same inputs, as the readability
acceptance of `docs/ROADMAP.md` asks; `apk.rs` reads it for hink's javac files
with errors.

### `tools/javacheck`

A few Java source files (`tools/javacheck/src/javacheck/`) over `java.base`
and `jdk.compiler` only, built by `tools/javacheck/build.sh` with the `javac`
on `PATH` (`--release 17 -Xlint:all -Werror`) into `tools/javacheck/build`,
which git ignores. Every command reads one JSON document and writes one;
`tools/javacheck/README.md` specifies them field by field:

- `parse`: round 0 of §13.2, `JavacTask.parse` of a source set, the syntax
  errors of each unit.
- `compile`: one javac round with exactly the §13.2 options (`--release 17
  -proc:none -encoding UTF-8 -parameters -implicit:none -Xmaxerrs 1000000
  -Xmaxwarns 0 -XDshould-stop.ifError=FLOW`, the set's `javac.flags`, `-cp`,
  `-d`), every diagnostic with its code, kind, source, UTF-16 start, end and
  position, line, column (javac's, tabs expanded, and in UTF-16 units) and
  message, and the classes written.
- `exec`: all of §13.3. javacheck starts the child JVM with the stated
  flags and makes three fresh loaders per subject. It enumerates the subjects,
  matches them in R and builds their domain; the Rust side passes each
  method's integer, char and string constants and its generic signature.
  Tuples are the full product up to 512, else a deterministic IPOG all-pairs
  cover, within a tuple budget per subject (2048 by default: past it every
  domain is cut to a common prefix, base values first). Each call records the
  result or exception, the state of arguments, receiver and statics, and
  standard output and error, as loader-neutral projections. Components that
  differ between O1 and O2 are left out. The domain holds only what the
  original can receive: a sealed interface (sealed in the original, whatever
  R declares) gets no `Proxy`, which the JDK refuses to build. A receiver or
  argument that cannot be built (`build-failed`, thrown by the set's own
  constructors or static initialisers) is an outcome compared like any other,
  on the original side as on R; only an original that times out, exhausts the
  VM or dies is original-diverges. A timeout or `VirtualMachineError`
  restarts the child; a recompiled-side failure is re-run with ten times the
  deadline and four times the memory until one persists, and a subject's
  fourth such failure abandons its remaining tuples, so a recompiled method
  that never returns costs seconds, not hours; an optional `budget_ms` ends
  the whole run with the rest marked `unrun`. `fallback-reached` (the
  fallback thrown by the call, while the projection runs R's code, or through
  a static initialiser, on every later access too), `fallback-tainted` (a set
  the Rust side passes) and removed units are excluded. Every subject,
  callable or not, is looked up in R. The result has the per-set counts, the
  §13.3 coverage counts (`coverage_executed` over `coverage_callable`:
  methods, constructors and class initialisation where the DEX has a
  `<clinit>`), and every difference, with one diff line per differing leaf of
  the projections.
- `version` and `self-test` (the parts that need neither javac nor a child:
  JSON, tuples and their pair coverage, domains, projection, sanitising,
  signatures, diffs).

### Test support in `dexrs-testkit`

- `jdk()`: the `java` and `javac` on `PATH`, or under
  `$JAVACHECK_JAVA_HOME/bin`, with the version; `Err` with the reason when
  there is none or it is older than 17.
- `javacheck()`: builds the tool once per test process into
  `tools/javacheck/build/rust-<hash of the sources, the script and the JDK>`
  (each process builds into a directory of its own and renames it into
  place, so concurrent test binaries share one build) and returns its command
  line (`command_line()`, `command()`), the JDK and what `javacheck version`
  printed; `run(command, &JsonValue)` runs one command, and
  `run_with_timeout(command, &JsonValue, Duration)` kills it after the
  timeout so that a test fails instead of hanging. `parse`, `compile`,
  `exec` and `probe` go to a pool of `javacheck serve` processes
  (`tools/javacheck/README.md`, "serve"): one long-lived JVM per call in
  progress (test threads times `DEXRS_ORACLE_JOBS` in the oracles), started on
  first use, so a test binary pays for JVM startup and javac's warm-up once
  per server instead of once per call. `exec` and `probe` still start their
  child JVMs per request. A server that times out is killed, and one that
  dies, answers anything but a status line or ends with an internal error
  (exit status 3, javac's own `StackOverflowError` or `OutOfMemoryError`
  included) is dropped; the call fails with the error a one-shot run that
  ended that way gives, and the next call starts a fresh server. The pool
  keeps at most as many idle servers as there are test threads
  (`RUST_TEST_THREADS`, else the available parallelism) and stops a server
  idle for 30 s, so a binary whose later tests call no javacheck does not
  hold the memory. A server holds 150 to about 500 MB while it runs (507 MB
  seen), at the JVM's default maximum heap, as the one-shot process does, so
  an input that fits one fits the other. A server reads its requests on
  standard input and ends when it closes, so none outlives its test binary.
  Request files (`<tmp>/javacheck-<pid>-<seq>.json`, `.out`, `.err`) are
  removed after each call; those a killed test process left are removed by
  the next process that starts javacheck, once they are ten minutes old.
  `DEXRS_JAVACHECK_ONESHOT=1` runs every call as its own `java ...
  javacheck.Main <command> <input>` process, as before. `run_text(mode,
  command, &JsonValue, timeout)` runs in a given `JavacheckMode` and returns
  the JSON text as printed; `server_stats()` counts the requests servers
  answered and the servers started, dropped and retired;
  `with_own_pool()` and `with_own_pool_limits(cap, idle)` give a tool with a
  pool and counts of its own, and `server_pids()` the pool's servers, for
  tests that count or kill servers while other tests of the process use
  javacheck. `javacheck_or_skip(test)`
  prints `skipping <test>: <reason>` and returns `None` when there is no JDK
  17; a JDK that fails to build the tool fails the test.
- `compile_java_fixture(jdk, set, out)` compiles a Java set's original classes
  with the fixture command (`javac -g -parameters --release 17 -encoding UTF-8
  -Xlint:none` plus `javac.flags`, every `.java` file outside `harness/`);
  `java_fixture_sets`, `java_fixture_sources`, `java_fixture_harness_sources`,
  `java_fixture_javac_args` and `fixture_set_flags` (any per-set file, read as
  the build script's `set_flags` reads it) give the pieces.
- `android_jar()` and `jdk_ct_sym()` find the inputs of the platform-matched
  class set (`docs/DECOMPILE.md` §3), and `class_sets_dir()` is
  `target-shared/classsets`. With the `classset` feature,
  `platform_class_set()` builds the set once per test process through the
  CLI's `classset` command (uncompressed; `ClassSet::from_bytes` reads it)
  into `platform-r17-android-37.0-<hash>.dxcs`, the hash covering the inputs'
  identity and a compile-time fingerprint of the sources that decide its
  bytes, so concurrent processes share it; sets of other hashes are removed
  only after a day. `platform_class_set_or_skip(test)` skips without a JDK,
  without `ct.sym` release 17 or without the SDK's `android.jar`.
- `JsonValue` reads and writes the tools' JSON, strings as UTF-16 units so
  that lone surrogates survive (in the plugin phase it moves to the new leaf
  crate `dexrs-json`, which `dexrs-testkit` and `dexrs-plugin` re-export,
  `docs/PLUGINS.md` §2); `ScratchDir` is a temporary directory removed
  on drop (kept when `DEXRS_KEEP_SCRATCH` is set); `copy_tree` copies one.

### Self-tests (`crates/dexrs-testkit/tests/javacheck.rs`)

Every test skips with its reason when no JDK 17 is present.

- `javacheck_self_test_passes`: 238 checks (the plugin phase's `jvm_options`
  rule, probe refusals, value conversions, in-process probes, classification
  and declared nondeterminism among them), and the exit statuses of a usage
  and an input error.
- `parse_reports_syntax_errors_with_utf16_positions`: a syntax error after a
  character outside the BMP is reported at its UTF-16 offset, line and
  column, in the right unit.
- `compile_reports_flow_and_attribution_errors_together`: one source with an
  attribution error (`cant.resolve.location`) and four flow errors
  (`var.might.not.have.been.initialized`, `missing.ret.stmt`,
  `unreachable.stmt`, `unreported.exception.need.to.catch.or.throw`) in
  separate methods gets all five under FLOW, and no class file; a clean source
  writes its classes; the flags follow the twelve fixed options; an option
  javac rejects is an input error.
- `exec_on_identical_copies_of_every_java_fixture_finds_no_difference`: the
  original classes of all 20 Java sets, compiled with the fixture command, run
  against a copy of themselves in one `exec` (one variant), with the
  constants and signatures of each method read from `java-<set>.dex`. No
  difference in any set. Measured on JDK 25 under load average 40: 744
  subjects, 676 the domain can call (576 of 644 methods and constructors,
  89%; the rest are abstract methods, instance methods of interfaces and
  abstract classes, enum and abstract-class constructors, and four methods
  with a `Number`, `Exception`, `StringBuilder` or set-class array parameter),
  675 with an executed call; 15,694 calls, 15,656 executed, 87
  nondeterministic (`Statics.NOW` is `System.nanoTime()`), 38
  original-diverges (loops over `Integer.MAX_VALUE`, `Synchronize.waitNotify`
  waiting forever), 39 restarts and 1 re-run; about 95 s of `exec` and 15 s
  of javac. §13.3's coverage: 592 of 593 (the 576 callable methods and
  constructors and the 17 class initialisations with a DEX `<clinit>`); no
  subject reaches the tuple budget. Under load average 30 a later run took
  198 s of `exec` and 42 s of javac, with 39 original-diverges and no re-run.
  On the corpus of Phase 3, after sealed interfaces lost their proxies
  (converge-1, load average about 38): 772 subjects, 704 callable, 703 with
  an executed call, 600 of 668 methods and constructors callable, §13.3
  coverage 616 of 617; 15,971 calls, 15,933 executed, 87 nondeterministic,
  38 original-diverges (per set as in the first run);
  227 s of `exec` and 30 s of javac. The test prints the table per set.
- `exec_reports_a_mutated_copy_and_nothing_else`: `Arith.intBinary` changed
  to add 1 when `a` is 7 gives exactly the 6 differences where `a` is 7 and
  `b` is not 0, each with the diff `outcome.returned: int:x | int:y`.
- `exec_covers_restarts_reruns_exclusions_and_every_component`: a scratch set
  with a method missing in R, a `dex-rs:` fallback in R, a tainted method, a
  removed unit (not called, its original class serving R's callers), a
  `System.nanoTime()` result (nondeterministic, no difference), an original
  that never returns for one argument (original-diverges, then a restart), a
  recompiled method that never returns for one argument (re-run, then one
  difference), one that never returns for any argument (one re-run, four
  differences, three tuples abandoned, two re-runs and six restarts in the
  whole run), a returned lambda whose body falls back in R, member classes
  whose static initialisers fall back in R directly or through another class
  (fallback-reached on every tuple, no difference), a `StringBuilder` result
  differing after `@`, two `int` parameters with 50 constants each cut to
  24 x 24 tuples by a tuple budget of 600, and differences in standard output,
  a static field and an array argument, plus a driver, a class defined only in
  R and the coverage counts. Every count is checked.
- `exec_reports_unloadable_classes_missing_members_and_keeps_its_time_bounds`:
  a class whose superclass is missing is a class error while the rest of its
  set runs; an abstract method and a `Map`-taking method that R lacks are
  `missing` with one difference each although the domain cannot call them;
  `budget_ms` 1 leaves every subject `unrun` with `budget_exhausted`; and
  `run_with_timeout` kills a run that takes longer than its timeout.
- `server_and_one_shot_answer_alike`, on a pool of its own: every request
  below runs one-shot and through a server, and the two answers must be the
  same bytes once the value of each `elapsed_ms` member is blanked (and the
  server's output directory read as the one-shot one's): `parse` and
  `compile` of every Java fixture set (with its `javac.flags`; each mode
  compiles into a directory of its own, and the class files must be the same
  bytes) and `parse` of a unit with a syntax error, four threads at a time;
  one `exec` of every set, the fixture-command classes against those
  `compile` wrote, at the default deadline, the two modes at once; and a
  `probe` of five records on the `arith`, `statics` and `strings` classes
  (equal, different, a static element, a string call, a refusal and a record
  that cannot run). The test checks that servers answered those requests. A
  compile with an option javac rejects and an `exec` input without `sets`
  fail with the same error text in both modes (`exit status: 1`), a 200 ms
  timeout reads `did not finish within 0.2 s` in both, the server it killed
  is counted as dropped, and the next request is answered; on Linux, `kill
  -9` of the pool's busy server fails its call with `signal: 9` and the next
  request is answered. About 80 s.
- `javac_ending_abnormally_is_an_internal_error_in_both_modes`: a source
  nested 100,000 parentheses deep overflows javac's parser, which catches the
  `StackOverflowError` and fails without reporting an error. `compile` and
  `parse` of it fail with `exit status: 3` in both modes, and a server warmed
  by good compiles is retired after it and replaced.
- `the_server_pool_keeps_at_most_its_cap_and_stops_idle_servers`: with a cap
  of 1 and a 2 s idle limit, three calls at once leave one idle server, which
  stops 2 s later; the next call starts a new one.
- `exec_offers_the_original_only_what_it_can_receive`: java17's `Shapes`
  against the same source without its sealing (what dex-rs prints from a
  min-api 26 DEX), and a scratch set whose original seals a one-method
  interface `S` that R does not, with a method taking `S` and a returned
  lambda whose method takes `S`. `describe(S)` and `Shapes.describe(Shape)`
  get the domain `{null}` and no difference; the lambda is applied to the
  original's domain of `S` on every side; nothing diverges.
- `exec_compares_what_the_original_cannot_build`: constructors that refuse a
  second instance per loader (`Fragile`, `Registry`) against copies whose
  guard is gone. Of `Pair.both(Fragile, Fragile)`'s four tuples the two the
  original cannot build are executed and are differences (`build-failed`
  against `returned`); with identical copies all four are executed without
  one. `Use.use(Registry, int)`'s 14 tuples give exactly the 6 differences of
  tuples 8 to 13, and as many with the sides swapped (the guard added in R);
  no call is original-diverges in any of the four sets.

## Plugin phase oracles

`docs/DEOBF.md` §13 is the contract; `docs/PLUGINS.md` §7 lists the plugin
tests. The pieces:

- **`tools/jdkhelper`**: the JVM helper of `docs/DEOBF.md` §3.4, Java over
  `java.base` only, built by its `build.sh` like `tools/javacheck` and by
  `dexrs-testkit` into a directory named by the hash of its sources and the
  JDK. `self-test` checks the framing, every whitelist refusal (`Cipher.init`
  outside decrypt and unwrap modes, `SecureRandom`, a transformation outside
  Android's table for the requested API range, a non-public member, the
  `hashCode` of `BigInteger`), the regex subset and read budget, the size
  caps, the Unicode stability lists per method and the round trip of lone
  surrogates: 956 checks with the `self-test` command (the handshake runs a
  quick form without the checks that build 2^22-element values). The Unicode
  checks run twice, as the running JDK answers them and as a JDK the lists do
  not know answers them (every table method refused), so that a newer JDK
  still passes the handshake. `crates/dexrs/tests/jdkhelper.rs` runs the
  self-test, the client over the real helper, the client caps, the binary's
  availability decision (`--jdk`, `--no-jdk-helper`, the identity in
  `report.json`) and `jdkhelper_regex_agrees_with_icu`, which runs
  `tools/jdkhelper/gen/icu_regex_check.sh` on 20,000 cases against ICU4C and
  skips without a C compiler or ICU4C's development files. The client in
  `dexrs` is tested against a fake helper (`crates/dexrs/tests/jdkhelper_client.rs`,
  `harness = false`, no JDK needed), a child that crashes, hangs, sends a
  malformed frame or an oversized length, or fails the handshake: restarts,
  the three retries, the fatal failure and the answer every later request
  gets, the cache, the frame limit both ways, and the JVM option variables
  removed from the child's environment.
- **`javacheck probe`**: a new command. It reads the `root` and `value` of
  each fold record (`docs/DEOBF.md` §12.2), which the test writes from the
  plan's records (`stage_records`, `docs/PLUGINS.md` §3.3), and, for each,
  invokes the call, reads the static field element or reads the singleton's
  field in a fresh loader over the original classes, after
  `Class.forName(name, true, loader)`, and reports the projection of
  `docs/DECOMPILE.md` §13.3 next to the folded value; an `unknown` argument
  is passed as `null` or zero; the test writes no record whose root is
  `Other`, has an opaque receiver, has an `unknown` argument with
  `receiver: true`, or is a call to a `void` method other than a constructor
  (an out-param fold's writer), and `probe` refuses such a record with its
  reason. Each record runs twice in fresh loaders; a probe whose two runs
  differ is a failure, not an exclusion (`docs/DEOBF.md` §13.3). `exec` and
  `probe` accept system properties for the child (`jvm_options`, each one
  argument `-D<property>[=<value>]` outside the `java.`, `jdk.` and `sun.`
  namespaces, `sun.jnu.encoding` excepted; no VM option), which the
  deobfuscation tests use for `-Dfile.encoding=UTF-8 -Dsun.jnu.encoding=UTF-8`
  and the two locales (`en_US`, `tr_TR`). They also accept `stubs`, a list of
  class directories or JARs appended to every loader the child makes: O1, O2
  and R for `exec`, the probe's fresh loader for `probe`, and the
  reflection-only loader. Stub classes are never subjects and never counted.
  `exec` also takes, per set, a `nondeterministic` list of subjects whose
  results depend on a varying source (the deobfuscation sets' clock subjects,
  `docs/DEOBF.md` §13.1): they run on every side and none of their components
  is compared. Its output gains a `jvm_options` key, the options alone
  (`child_flags` lists the fixed flags followed by them). Without these keys
  `exec` runs as in Phase 3. `tools/javacheck/README.md` specifies `probe`'s
  input and output, and these keys, field by field.
- **Manifest** (`fixtures/src/deobf/manifest.tsv`; `fixtures/src/deobf/README.md`
  gives its columns): one row per assertion of the plugin's six fixture
  tests, those that disable the plugin or change an option included, and the
  rows of the sets written for dexrs (143 rows), with
  the columns `id set class method kind text helper r8-folded facts stage
  mode source plugin reason`. `id` is `<set>-<nn>`; kind `folds-to`, `keeps`
  or `does-not-contain`; method `*` for a row the plugin asserted on a whole
  class; text a literal, or `re:` and a pattern of the subset `DeobfPattern`
  implements, matched outside comments. `helper` marks rows that need the JVM
  helper. `r8-folded` is `no`, or `yes:<invoke>` when R8 removed that invoke
  from the site on its own, which the test checks on the d8 and R8 variants.
  `facts` lists the §3.6 rows the fold rests on. `stage` is, for a
  `folds-to` row, the first ROADMAP stage whose scope holds every feature
  the fold uses, and for a `keeps` or `does-not-contain` row the first stage
  at which the row must hold, written `3`, `4a`, `P4` or `P5` (stage 4b as the
  plugin run that builds the row; the parser refuses a bare `4b`) with the
  DEOBF sections it uses, such as `P5 §10.6`, so that a review can check it;
  `3 -` marks a row dexrs's printer satisfies without the stage. `mode` is
  the options the row runs with: `default`, `device-ranges`,
  `appended-key-cipher`, `disabled` (the plugin not enabled) or
  `<option>=<value>` (one option changed, such as
  `fold-helper-calls=false` or `inline-forwarders=false`); every mode that enables the plugin also sets
  `-P string-decrypt.min-sdk=21` (`docs/DEOBF.md` §13.1). `source` is the
  plugin's assertion (`<Test>.java:<line>`), or `<set>/<file>:<line>` for
  the sets written for dexrs; `plugin` and `reason` give, for
  a row that differs from the plugin's expectations, the plugin's text and
  why (`docs/DEOBF.md` §13.2). A negative site whose plugin assertion names
  only a call dexrs keeps for its stores also has a row pinning the read the
  fold would replace.
- **Stub sets**: `stubs/` (AOSP behaviour) and, for the assumption mode,
  `stubs-low/` and `stubs-high/`, which hold only the range getters, each
  returning one end of its row of the stage's table, and are layered over
  `stubs/` (`DeobfCompiled::stubs` gives the range directory first, so its
  classes shadow the AOSP ones; `docs/DEOBF.md` §11.1, §13.4). One run gives
  the same stub set to the original and the recompiled side.
- **Test files.** `dexrs-deobf`: `tests/eval.rs` (the evaluator of
  `docs/DEOBF.md` §5 over smali-assembled methods; needs `java` and the jadx
  distribution's smali jar, or `SMALI_LIB`) and `tests/jdk_diff.rs` (the
  Rust JDK table of §3.2 against the JVM on generated inputs under `en_US`
  and `tr_TR`: every fold equals the JVM's result, and every call refused as
  throwing throws there); `tests/manifest.rs` (every manifest row that needs
  no helper, on every variant, the P5 rows in their modes, `default`,
  `device-ranges` and `inline-forwarders=false`; and the plugin's chained
  wrapper of the `forward` set, inlined in d8 `--debug` only, pinned per
  variant); `tests/oracle.rs` (probes and execution
  equivalence of `docs/DEOBF.md` §13.2 with the helper off, under both
  locales, the trust set with `trust-statics` on and off); `neutrality.rs`
  and `mutation.rs` (§13.2); `helper.rs` and `helper_fix.rs` (the
  evaluator's helper calls against the JDK, the real helper and a fake one);
  `apk.rs` (`DEXRS_APKS` and `DEXRS_DEOBF_SAMPLES`, no helper) and
  `helper_samples.rs`, both env-gated; and, from plugin run P4c,
  `deindirect_init.rs` (§8.2 (3) on the trust set's `ri.Use`),
  `crackme_rules.rs` (the rules the crackme needed, each with its negative,
  on `ri.Shapes` and smali), `budget.rs` (the per-method budget of §1.5, and
  hostile sizes and shapes cleaned on a 2 MiB stack) and `fuel_memo.rs`
  (§3.3's charge of a call Rust hands to the helper); and, from plugin run
  P5, `junk.rs` and `singleton.rs` (§4.8 and §10.6 over smali under
  `tests/data/junk/` and `tests/data/singleton/`, their negatives and hostile
  sizes), `facts_p5.rs` (`DEXRS_APKS`- and `DEXRS_DEOBF_SAMPLES`-gated: the
  kinds, singletons and the folds resting on them), `ranges.rs` (§11.1's
  table and range rules, §10.1's writer evaluation and §10.2's ports, over
  `tests/data/ranges/`), `helper_appended.rs` (§11.2 through the real
  helper), `stage5.rs` (§9, §10.1, §11 and the pipeline resolver in the
  stage, the five rewrites' stage rows, each with its negatives and hostile
  sizes), `stubs.rs` (the §13.4 stubs-low and stubs-high oracle: the table
  check and the `device-ranges` export's probes and execution under each
  set), `pipeline_oracle.rs` (the pipeline tests of `docs/PLUGINS.md` §7 on
  the `appkey` set) and `samples.rs` (`apk_deobf_p5_facts`, env-gated: the
  §4.8 and §10.6 facts on the six corpora with `trust-statics` on and off,
  which `report.json` does not hold, and `p5_facts_on_the_fixtures`).
  `dexrs-ir`: `tests/extern_fields.rs` (the extern field table's verify and
  print rules). `dexrs-naming`:
  `tests/oracle.rs` (the naming tests of `docs/PLUGINS.md` §7),
  `proposals.rs`, `determinism.rs` and `apk.rs` (run by `scripts/check.sh
  --apk`). `dexrs-decompile`: `tests/naming_hooks.rs` (the naming hooks' call
  sites with test-only providers). `dexrs-idioms`: `tests/tidy_try.rs` (the
  try passes of `docs/DECOMPILE.md` §8.1 on hand-built bodies, and the whole
  pipeline over `tests/data/tidy_try/tidy_try.dex`, smali modelled on the
  crackme's `Check`, exported with tidy on and off, both recompiled and run
  against each other by `javacheck exec`; the DEX files are committed and
  `build.sh` there reassembles them with the jadx distribution's smali
  3.0.10) and `tests/tidy5.rs` (the passes of plugin run P5, integral facts,
  unused pure expressions, redundant casts and the widened boxing, with
  legalise's bare `throw null` and its conditional over two boxes, each with
  its negatives, hostile sizes and a fuel sweep, over hand-built bodies and
  the committed `tests/data/tidy5/` DEX files `tidy5.dex`, `tidy5_hand.dex`
  and `tidy5_boxes.dex`, assembled the same way; exports with tidy on and
  off are recompiled and run); and, from readability run R1,
  `tests/tidy_charlit.rs` (the char literals row of `docs/DECOMPILE.md`
  §8.1: per context a positive and the negatives its condition excludes on
  hand-built bodies over the host class of `tests/data/tidy_charlit/hand`,
  among them a `return` in a lambda, an enum constant's argument, an
  argument whose rewrite would select another overload and a call whose
  overload set is incomplete (`build.sh` leaves the superclass `cl.Gone` out
  of `tidy_charlit_hand.dex`); hostile bodies on a 2 MiB stack within 40 fuel
  units per node; that the pass is the last of `TIDY_ORDER`; and the whole
  pipeline over `tidy_charlit.dex` (d8 release) and `tidy_charlit.debug.dex`
  (d8 debug), built from `tests/data/tidy_charlit/src` by `build.sh` there,
  with tidy on and off, recompiled and run against the original, whose
  `cl.Chars.main` classifies a char of every escape class),
  `tests/tidy_charlit_escapes.rs` (each of the 65,536 char literals as §7
  spells it, compiled by javac into a class that compares it with its
  value, and run), `tests/anon.rs` (the anonymous-classes and inner-classes
  rows of §8: the positives of the lifts L1 to L6 in `tests/data/anon/src`,
  compiled by `build.sh` there to `anon.dex` (d8 debug), `anon.release.dex`
  (d8 release) and `anon.r8.dex` (R8 keeping every class and member), each
  printed inline with tidy on and off; the negatives in
  `tests/data/anon/smali`, assembled to `anon_neg.dex`, each a local class
  whose comment gives its reason (those of L1 and L4 and the R8-renamed
  `BaseContinuationImpl` shape among them; L3's negative is inlined with its
  capture kept a variable), beside L7's positive; the
  output of both programs recompiled and run, printing what the program
  prints) and
  `tests/anon_scale.rs` (8,000 anonymous classes held in variables of their
  own types, and 32,000 chain reads of a class created 32,000 times,
  assembled with smali at test time, each decompiled within a time bound
  that linear work meets and the quadratic work it replaced did not).
  `dexrs`: `tests/jdkhelper.rs` and
  `tests/jdkhelper_client.rs` (above); the helper-backed oracles,
  `tests/deobf_oracle.rs` (every manifest row, helper and
  `appended-key-cipher` rows included, probes and execution equivalence with
  the helper on, all on the `dexrs` binary's export as users run it, the
  in-process export whose records are probed checked equal to it, and
  `appended_key_mode_is_reported`: the one standard-error line for an
  unavailable cipher), and, env-gated by `DEXRS_DEOBF_SAMPLES`,
  `tests/deobf_samples.rs` (the samples' acceptance of `docs/ROADMAP.md`, run
  P4), `tests/deobf_crackme.rs` (`docs/DEOBF.md` §13.4, and the five rewrites
  of plugin run P5 on `k2015.a1.Check`) and `tests/deobf_p5_counts.rs`
  (`apk_deobf_p5_counts`: on the six corpora, with and without the plugin,
  tidy on and off, and in the two assumption modes, the counts of the P5
  rules from `report.json` and of the five rewrites from the text, each
  export repeated with a base build, `DEXRS_BASE_CLI` or else
  `target-shared/p4c-base/dexrs`, side by side, asserting that the
  `if (false) {` guards are no more than the base's; `DEXRS_P5_SITES` names
  a directory into which it copies the base and new files of the sites it
  lists, and `DEXRS_P5_CORPORA` and `DEXRS_P5_CONFIGS`, comma-separated
  words, keep only the corpora whose file name contains one and the configs
  so named), sharing `tests/deobf_common/`. `dexrs-testkit`'s `deobf` module: the fixture
  build, the manifest's parsing and its `r8-folded` marks, `probe` and the
  `exec` keys above, and `exec` on identical copies of every deobf set under
  both locales.
- **Without a JDK** the probe, execution and helper rows skip with their
  reason, as every Phase 3 oracle does, and the crackme test reports its
  counts without asserting (`docs/DEOBF.md` §13.4); the other manifest rows,
  neutrality and determinism run everywhere.

## Phase 4 oracles

`docs/KOTLIN.md` §10 is the contract. The tooling mirrors Phase 3's
`tools/javacheck`:

- **`tools/ktcheck`**: Java wrapper built by `tools/ktcheck/build.sh` against
  `/usr/share/kotlin/lib/kotlin-compiler.jar` (never
  `kotlin-compiler-embeddable`, so the bundled `compose-compiler-plugin.jar`
  loads in process). Commands: `version`, `parse` (`KotlinLightParser` with
  UTF-16 offsets and `factory = "SYNTAX"`), `compile` (`K2JVMCompiler.exec`
  with `-no-stdlib -no-reflect -Xrender-internal-diagnostic-names`, passing
  flags/`-Xplugin`/`-Xstring-concat`, staging `.class` output cleanly so failed
  compiles never pollute `-d`), `self-test` (52 checks, including two
  `@Composable` rounds with `compose-compiler-plugin.jar`), and `serve` (the
  same line-JSON protocol as `tools/javacheck`).
- **`dexrs-testkit`'s `ktcheck` module**: `kotlin_toolchain()` discovers the
  compiler jar and Compose plugin; `ktcheck()` / `ktcheck_or_skip(test)` build
  and pool up to `RUST_TEST_THREADS` long-lived `ktcheck serve` JVMs (30 s idle
  retirement, automatic drop and restart on timeout or exit status 3;
  `DEXRS_KTCHECK_ONESHOT=1` forces one-shot mode via `KtcheckMode`). Helpers
  `kotlin_fixture_sets`, `kotlin_fixture_sources`, `kotlin_fixture_kotlinc_flags`,
  `kotlin_fixture_plugins`, `kotlin_fixture_classpath_entries`,
  `kotlin_fixture_classpath` (verifying recorded SHA-256 digests) and
  `compile_kotlin_fixture` feed the Kotlin oracles.
- **Test harnesses**:
  - `dexrs-kotlin`: `tests/oracle_diff.rs` (577 Kotlin metadata classes across
    192 fixtures vs `kmdump` JSON), `tests/runtime_map.rs` (runtime map checked
    against R8 ProGuard mappings on all 20 `.r8o` variants and 0 candidates on
    all 20 `.r8s` variants), `tests/plan.rs`, `tests/apk_plan.rs` (`#[ignore]`,
    real-APK runtime map and census), `tests/check.rs` and
    `tests/check_kotlinc.rs` (kotlinc 2.4.21 + `javap -c` ground-truth tests of
    `check_kotlin` and legalise), plus Wave 2 pass suites (`tests/k2a.rs`,
    `tests/k2a_fixes.rs`, `tests/k2b_expressions.rs`, `tests/k3_lambdas.rs`,
    `tests/k3_compose.rs`, and `#[ignore]` `tests/k3_apk.rs`).
  - `dexrs-ast`: `tests/kotlin.rs` (every §5.1–§5.6 printer rule, all 37 mapped
    JDK builtins verified with `javap -c`, nested `/*` escaping, and Compose
    forms compiled with `compose-compiler-plugin.jar`).
  - `dexrs-decompile`: `tests/kotlin_pipeline.rs` (Java-unchanged & `--verify
    report` neutrality, COMMON fold records, 80-variant Kotlin export
    determinism, `Pass::targets`, smart-naming under Kotlin, `VerifyMode`),
    `tests/kotlin_recompile.rs` (kotlinc recompile oracle over `ktcheck serve` +
    `javacheck` on d8, `.r8`, and `compose --compose-plain`; respects
    `DEXRS_ORACLE_SETS`, `DEXRS_KOTLIN_VARIANTS` and `DEXRS_ORACLE_FRESH`),
    `tests/kotlin_exec.rs` (automated Kotlin execution-equivalence oracle over
    `ktcheck serve` + `javacheck exec`, comparing original and decompiled
    Kotlin methods side by side across the default 7 d8 sets — `basics`,
    `classes`, `concat18`, `control`, `legacy`, `objects`, `strings` — or
    `DEXRS_ORACLE_SETS=all` / `DEXRS_KOTLIN_VARIANTS=d8,r8`), and
    `tests/kotlin_apk.rs` (`#[ignore]`, real-APK `--target kotlin` exports and
    determinism on hink and mobywatel).
  - `dexrs-verify`: `tests/java_fixtures.rs` (V1 Java re-lowering verifier in
    `--verify report` mode across all Java d8 debug, d8 release, and R8
    fixtures and Kotlin d8/R8 fixtures under `--target java`, `--verify
    off`/`report`/`enforce` output-invariance checks, plus `#[ignore]`
    `apk_hink_java_verify_report` and `apk_mobywatel_java_verify_report`), and
    `tests/mutation.rs` (V1 mutation-sensitivity suite applying 8 semantic AST
    mutation operators across tier-1 Java d8 debug methods — 1,278
    non-equivalent mutants — and asserting 0 surviving mutants).
  - `scripts/check.sh --neutrality` checks plugin neutrality on all 192
    fixtures for `--target java` and on all 80 `kotlin-*.dex` fixtures for
    `--target kotlin`.
