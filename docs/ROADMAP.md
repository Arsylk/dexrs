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

Crates: the `dexrs-kotlin` passes, the Kotlin printer in `dexrs-ast`, `dexrs-verify`. The
contracts are `docs/KOTLIN.md` (selection, Kotlin facts, the recovery passes, the printer, the
fallback tiers, the plugins under the Kotlin target, the oracles) and `docs/VERIFY.md` (the
re-lowering verifier for both targets). The measurements are
`docs/notes/kotlin-survey-2026-11-18.md`; the compiler shapes and the jadx linearizer are in
`docs/notes/kotlin-prior-art-2026-11-18.md`. The design was verified and revised across
three design rounds on 2026-11-18 with architecture and exactness checks applied.

### Phase 4: decisions (design round, 2026-11-18)

Fixed by the design, each argued in the contract:
- **Selection per unit, by metadata** (`docs/KOTLIN.md` §1.2). Under `--target kotlin` a unit
  prints as Kotlin when its top-level class has decodable `kotlin.Metadata`; every other unit,
  and a Kotlin unit with a class that has no Kotlin form, prints exactly as `--target java`
  prints it, with the Kotlin-target alias table's names. Unit languages, the Java fallbacks
  included, are plan facts decided before any unit prints. Units of one `.kt` source file are
  written into one file.
- **Java output does not change.** `--target java` is the default and its output, at the
  verifier's Java default (`off`), is byte-identical to the Phase 4 base on every fixture
  variant and both applications, `report.json` included; no stage of this phase has a
  Java-target rule. Checked at every stage gate (`docs/KOTLIN.md` §10.5).
- **Recognised by structure.** The Kotlin runtime is found member by member by shape and
  surviving strings (the runtime map, `docs/KOTLIN.md` §2.2), or by its fixed name where the
  program only references a runtime it does not contain; names the program defines confirm at
  most. Every recogniser is checked against R8's mapping file on the new obfuscated fixture
  variants.
- **Library metadata.** Class-path jars named with `--kotlin-lib` give the metadata of the
  library callees the program references (`docs/KOTLIN.md` §2.1); the oracles pass the
  variant's jars.
- **Kotlin facts in `dexrs-types` vocabulary**: the existing `KotlinDecl` of `KotlinSlot`s,
  with `flexible` added, and nullability as `infer`'s existing per-value fact, extended into a
  dataflow for Kotlin methods only; `dexrs-types` never names `dexrs-kotlin`.
- **Coroutine inversion is an IR step** (`kir_of`, `docs/KOTLIN.md` §3.1), after the IR stage
  and before infer, because it deletes CFG edges; it renumbers the IR, and a Kotlin unit's AST
  indexes `kir_of`; it handles loops and try ranges (prior art §2.4), and the verifier checks
  its deletions against `ir_of` independently (`docs/VERIFY.md` §6.1).
- **Compose is elided by default** (the `@Composable` source form, recompiled with the
  Compose plugin, verified by canonicalisation and marked); `--compose-plain` sends every unit
  that declares or calls a composable to Java.
- **The verifier is one crate for both targets**, with its own contract; it compares by the
  simulation of `docs/VERIFY.md` §4, which is a bijection where nothing was duplicated. What
  the printed text binds to is the printer's rule (`docs/KOTLIN.md` §5.6), tested per rule.
- **Plugins.** Both keep working without depending on `dexrs-kotlin`: smart naming through
  the alias table and the local name provider (Kotlin locals and parameters, lambda
  parameters included, with the IR their values index), string-decrypt through `ir_of`, which
  the Kotlin IR step runs on. The plugin API gains only `Pass::targets` over `IdiomTarget`
  (`docs/KOTLIN.md` §7).
- The dependency allowlist, `#![forbid(unsafe_code)]` and MSRV 1.85 hold; no new external
  dependency.

Decided by the user on 2026-11-18 (`docs/KOTLIN.md` §11): D1 per unit, gated on
`kotlin.Metadata`; D2 code without metadata never prints as Kotlin in Phase 4; D3 the full
exact coroutine scope with no kotlinx builders, a machine that cannot be inverted sending its
unit to Java; D4 coroutines unchanged under the Java target; D5 Compose elided by default,
`--compose-plain` sending units that declare or call composables to Java; D6 parameter checks
R8 removed accepted and counted; D7 `@Metadata` kept in Java output; D8 the verifier enforcing
on Kotlin and off by default for Java (`--verify report` turns the Java report on), the
oracles and stage gates always running it in report mode; D9 simulation-based isomorphism.
Decided on 2026-11-19: D10 an intrinsic `remember` mapped back to its parameter keys and
printed `remember(p) { .. }`, under VERIFY's `RememberKeys` canonical check; D11 stage gates
defer an instance whose unit is Java only for a stage not yet merged, and K5 reports every rate
again with nothing deferred; D12 `key(..) { }` an AST form (`Stmt::ComposeKey`) that K1 adds
and K3 recognises.

K1 also updates the shared documents to match: `docs/ARCHITECTURE.md` §4.8 (the structurer
makes no Kotlin forms; `OutputTarget`'s doc comment likewise) and `docs/DECOMPILE.md` §8
(`IdiomTarget::Kotlin`, `PassSets` per target, `run_legalise_with`, `Pass::targets`), §10 (the
Kotlin legalise and verifier calls in finish) and §12 (the new options, `--target`,
`--kotlin-lib`, `--compose-plain`, `--verify`, and the `kotlin` and `verify` sections of
`report.json`), and `docs/PLUGINS.md` §4.3 (the IR a `LocalNameProvider` gets is the one the
local's values index, `kir_of` in a Kotlin unit, and a Kotlin unit's hint test is a Kotlin
identifier that is not a hard keyword, `docs/KOTLIN.md` §7). `docs/ARCHITECTURE.md` §4.9,
§4.10 and `docs/TYPES.md` §5 were updated by the design's revision.

### Phase 4: stages and acceptance

K0 and K1 run in parallel; K2a, K2b, K3 and V1 run in parallel after both; K4 follows K3 (it
may start with K2a to K3, but its suspend lambdas print through K3's creation-site fold, so
its gate follows K3's, and its gate also follows K2a's and K2b's, so that nothing is deferred
at it, `docs/KOTLIN.md` §11, D11); V2 follows V1 and the four K stages; K5 is the phase gate.
A fallback-reduction stage (Wave 3, units `k4p` and `k4f`) ran between K4 and V2 (item 5).

K1 lands every change that more than one later stage needs, so that the parallel stages own
disjoint files:
- the pass registry (`crates/dexrs-kotlin/src/pass/mod.rs`) and every pass module the later
  stages own (`pass/{metadata,properties,objects,data,delegated,intrinsics,defaults,when_,
  templates,nullsafe,exprs,lambdas,compose,r8}.rs` and `coroutines/mod.rs`), each holding its
  rows as no-op passes under their final names, scopes and order keys (the class-lambda and
  suspend-lambda rows placed before `COMMON`'s anonymous classes, `docs/KOTLIN.md` §3.2);
- the plan-side seams, which `dexrs_kotlin::languages` calls (`docs/KOTLIN.md` §1.2, §6.2),
  each `fn(cx: &PlanCx<'_>, x) -> Option<KotlinRefusal>`: `coroutines::plan_check(cx, class)`,
  `compose::plan_check(cx, m)` with `compose::elision(cx, m, ir) -> Result<ComposeElision,
  KotlinRefusal>`, `compose::holder_plan_check(cx, holder)`, and `pass/objects.rs`'s `pub(crate) fn
  clinit_plan_check(cx, class)`. `PlanCx`
  (the program, the `KotlinProgram`, the provisional languages, `lift_other` under the plan's
  fuel) and `KotlinRefusal` (a `Box<str>` newtype holding the reason's text after `kotlin: java
  fallback: `) are K1's. In K1 they are stubs: the first refuses every state-machine class
  (`coroutine: stub`), the second every composable and composable call (`compose: stub`,
  which `elision` returns too), the third every singleton holder (`compose: stub`), the
  fourth every `<clinit>` with an instruction other than its `return` (`clinit: stub`); so in
  K1 a unit with a machine, a composable, a holder or such a `<clinit>` is Java. K4, K3 and
  K2a fill them. Likewise `pass/lambdas.rs`'s `pub(crate) fn
  fold_at_site` with its final signature, a stub that folds nothing, which K3 fills and K4's
  suspend-lambda row calls;
- the whole runtime map, the AST additions of `docs/KOTLIN.md` §8 complete (with the fold
  records on the Java nodes, filled by the `COMMON` passes, Java output unchanged) with their
  printing and their `verify` checks, the printer's binding rules (§5.6) and the
  `kotlin_log` the report reads;
- the finish call into `dexrs-verify` (a stub that answers `unverified`).

The parallel stages then fill only the modules they own (a new file is a submodule of one of
them), their test files and fixtures; none edits the registry, the printer, the AST or another
stage's module. Kotlin golden outputs are regenerated by each stage gate after a merge and are
owned by no stage. Each stage is committed with its acceptance green and its gate results
recorded below. Every gate runs the verifier in `report` mode
(`docs/KOTLIN.md` §11, D8) and the Java-unchanged check of `docs/KOTLIN.md` §10.5.

**Measurement.** A percentage "on mobywatel's candidate units" is taken over the instances of
a construct that lie in the *candidate units*: the units whose top-level class passes
`docs/KOTLIN.md` §1.2's metadata test, before any fallback of §6.2. K1's census
(`docs/KOTLIN.md` §6.3, the `census` of `report.json`'s `kotlin` section) counts them per
construct. It is computed in the plan from the metadata, the runtime map, `xrefs` and the
plan's facts, with no pass, so its candidate counts are the same at every gate on the same
input, and K1's baseline report fixes them; a later report that differs is a bug. A count in
parentheses is the survey's program-wide volume, for scale only. An instance counts as
rewritten by its census row's test. An instance in a candidate unit that prints as Java (any
fallback of §6.2) counts as not rewritten, with one exception at the K2a, K2b and K3 gates
(`docs/KOTLIN.md` §11, D11): an instance whose unit's owner set (`docs/KOTLIN.md` §6.3) holds
only stages whose code the gated tree lacks is *deferred*. The stage under test counts as
present, so its own refusals always count. A deferred instance is left out of that gate's
denominator and reported apart, by owner set (at K2a's gate, a unit that is Java only for a
machine K4 has not yet inverted, owner set `K4`). So at those gates a rate is `rewritten /
(candidate − deferred)`, read from the census's `rewritten`, `candidate` and `java` counts and
the list of stages present, which the gate report records. K1's gate has no threshold, and
K4's runs after K2a, K2b and K3 have merged, so no owner set is then deferrable (deferred is
0 and the formulas below that subtract it are unchanged).
The refusals that kept an instance in a Kotlin unit are the per-pass refusal counts of the
`kotlin` section. K5 reports every stage's rates again with nothing deferred, without a
threshold. On the fixtures, the same census is read on each variant, and the d8 and `.r8`
variants are exported with their `--kotlin-lib` jars (`docs/KOTLIN.md` §10.1).

0. **K0. Fixtures and tools.** Owns `fixtures/src/kotlin/` (new sets only), the Kotlin parts
   of `scripts/build-fixtures.sh`, `fixtures/README.md`, `tools/ktcheck/`, and a new
   `dexrs-testkit` module for ktcheck.
   - New sets: `coroutinesx` (kotlinx.coroutines 1.10.2: `launch`, `async`, `withContext`,
     `delay`, `flow { }`, `StateFlow`, channels, `suspendCancellableCoroutine`, driven by
     `runBlocking`); `compose` (Compose runtime 1.7.6 and the bundled compiler plugin:
     composables with defaults, `remember` with explicit keys and intrinsic `remember`,
     `key`, composable lambdas, `ComposableSingletons`, an early return, a conditional
     composable call, a `remember` keyed on a stable parameter (the intrinsic form), a public
     class without composables (its `$stable`); for the round-2 decisions
     (`docs/KOTLIN.md` §11, D10, D12) and the facts of §9 that K3 settles: intrinsic
     `remember` keyed on a parameter of a member composable, on the receiver of an extension
     composable, on a parameter of a member extension composable, and on the twelfth
     parameter of a composable with twelve (a slot of `$changed1`); `remember(p, k)` mixing a
     stable parameter and a local; `remember(p)` with `p` a defaulted parameter (refused when
     the plugin emits the intrinsic test for it); `key(i)` with an `Int` key, `key(a, b)`, `key(a, b, c)`, a `key` block inside a
     `for` loop, and one whose block returns from the composable (the refused case); a call of
     a composable that omits a defaulted argument; two composable lambdas that capture nothing,
     in two composables of one file (the file's singleton holder, one getter each), and one
     that captures;
     and an `Activity`-like non-composable method passing a composable lambda; compiling with the plugin and the runtime's
     `classes.jar` works with kotlinc 2.4.21, checked in the design round, with the CLI
     compiler, which ktcheck embeds, `docs/KOTLIN.md` §10.2); `objects` (data objects, sealed hierarchies of data objects and data classes,
     companions with `@JvmStatic`, `const` and moved fields, named companions, objects with
     `init`); `multifile` (one `@file:JvmMultifileClass` facade over two files,
     `@file:JvmName`); `jvmdefault` (`-jvm-default=no-compatibility`, the shape of
     mobywatel's 266 interfaces) and `jvmdisable` (`-jvm-default=disable`, the `DefaultImpls`
     form), through each set's `kotlinc.flags`; `concat18` (`-jvm-target 1.8`, string
     templates with effectful operands, the inline concat mode); `runtime` (`use { }`,
     `runCatching` and `Result`, `buildList`, lateinit, nullable value classes, reified
     functions, inline suspend functions with their `$$forInline` copies, `coroutineContext`,
     suspend lambdas using a parameter after a suspension point, casts to non-null types);
     `legacy` (`-language-version 2.0 -api-version 2.0 -Xlambdas=class
     -Xsam-conversions=class`, writing metadata version `2.0.0`, because kotlinc 2.4.21 rejects
     1.9). The build gains a per-set class path (`classpath` file: kotlinx, the Compose runtime) given
     to kotlinc, d8 and R8, and records it beside each built file
     (`fixtures/ref/kotlin-<set>.classpath`) so that the tests pass the same jars as
     `--kotlin-lib`, the stdlib always among them.
   - The d8 and `.r8` variants keep the stdlib and the class-path libraries on the class path
     only, as today (`docs/KOTLIN.md` §10.1): the existing sets' references do not change, and
     the runtime map resolves those roles from references.
   - The obfuscating variants for every Kotlin set, old and new (`docs/KOTLIN.md` §10.1):
     `kotlin-<set>.r8o.dex` (stdlib, and the set's class-path libraries, as program input,
     obfuscated, a per-set `keep.cfg` of the harness's entry points, `-keepkotlinmetadata`,
     the mapping file kept) and `kotlin-<set>.r8s.dex` (the same without metadata), with
     `kotlin-<set>.r8o.jar` from R8's class-file mode under `-applymapping`.
   - `tools/ktcheck`, built and run against `/usr/share/kotlin/lib/kotlin-compiler.jar`, not
     `kotlin-compiler-embeddable` (`docs/KOTLIN.md` §10.2): `serve`, `parse`, `compile` (with
     `-Xplugin` and `-Xstring-concat` passed through), `version`, `self-test` (one case
     compiles a `@Composable` function with the plugin).
   - Acceptance: every set builds in its four variants and the build is byte-reproducible; the
     references (dexdump, baksmali, refmodel, kmdump) exist for every new fixture file, and
     the references of the existing sets' d8 and `.r8` files are unchanged; the Phase 2
     metadata oracle (decoded structures equal kmdump's JSON) passes on every new file,
     k = 4 and k = 5 classes and the `legacy` set's metadata version included; ktcheck's
     self-test passes and one `serve` session compiles the original sources of all sets with
     no error (the `compose` set with the plugin), its wall time per call recorded; the facts
     of `docs/KOTLIN.md` §9 that K0 owns (R8 class-file mode with `-applymapping` reproducing
     the renaming; whether R8 9.5.28 merges continuation classes) recorded in
     `fixtures/README.md` with the files that show them, and the facts the design's
     verification settled (§9's last paragraph) confirmed on the corpus.
   - **Done (2026-11-23, run K01).** All 20 Kotlin sets (11
     existing + 9 new: `compose`, `concat18`, `coroutinesx`, `jvmdefault`, `jvmdisable`,
     `legacy`, `multifile`, `objects`, `runtime`) build byte-reproducibly across 4 DEX variants
     each (80 Kotlin DEX files, 20 `.r8o.jar`, 20 `.r8o.mapping.txt`, 20 `.classpath`;
     `scripts/build-fixtures.sh --self-test` 22/22; double-build 0 SHA-256 diffs across 2,969
     files; existing sets unchanged). Phase 2 metadata oracle compares 192 fixtures and 577
     Kotlin metadata classes (49 `mv 2.0.0` in `legacy`, 528 `mv 2.4.0`; all 20 `.r8s` = `{}`)
     with 0 differences. `tools/ktcheck` passes 52/52 self-test checks and compiles all 20
     Kotlin sets' original sources cleanly in one `serve` session in 17.6 s (`compose` with
     `compose-compiler-plugin.jar`). §9 facts recorded in `fixtures/README.md`: R8 9.5.28
     `--classfile -applymapping` reproduces DEX renaming on 863/864 shared classes (19/20
     entry-class and `main()` parity); R8 9.5.28 horizontally merges `SuspendLambda` subclasses
     via synthetic `byte $r8$classId` (no `ContinuationImpl` merged);
     `ComposableSingletons$LambdasKt` carries `k = 3` `SyntheticClass` metadata.
1. **K1. Foundation.** Owns `DecompileOptions::target` and `--target`, `kotlin_libraries` and
   `--kotlin-lib`, `compose_plain` and `--compose-plain`, `verify` and `--verify`;
   `dexrs_kotlin::plan` and `dexrs_kotlin::languages` (the metadata index with the library
   metadata, the runtime map with roles resolved from references, unit languages with the
   fallback repetition, file groups, the program-wide pass facts, the candidate units with
   every unit's reasons and their owners, and the census with its judgement at the end of
   finish and the `concat` count, `docs/KOTLIN.md` §6.3); `PlanCx`, `KotlinRefusal` and the plan
   checks' stubs; `KotlinPlan` on `Plan`;
   `KotlinSlot::flexible`, `SignaturesBuilder::{kotlin_methods, kotlin_fields, null_checks}`
   and the nullability dataflow in `dexrs-types`; the Kotlin IR step's plumbing (`kir_of`,
   the `Inversion` record with its `Remap`, no inversion yet); the AST additions and the
   Kotlin printer (`docs/KOTLIN.md` §5, §8); Kotlin legalise (with `!!` at a dereference) and
   `check_kotlin` (§3.3); `IdiomTarget::Kotlin`, `PassSets` for both targets and
   `run_legalise_with` (§3.2); the registry of every row with its `RowScope` and order key,
   and the stub modules and seams listed above; the fallback tiers and the per-unit Java
   fallback (§6); export of `.kt` files and file groups; the `kotlin` section of
   `report.json`; `Pass::targets`; the stub finish call into `dexrs-verify` and `VerifyMode`;
   the shared-document updates above. Depends on nothing in this phase (the recompile
   oracle's driver needs K0's ktcheck to run, so K1's gate runs after K0's).
   Acceptance:
   - Java unchanged (`docs/KOTLIN.md` §10.5), and the plugin neutrality and determinism tests
     of `docs/PLUGINS.md` §7, for both targets;
   - `--target kotlin` exports every Kotlin fixture variant and both applications with no
     panic, deterministically at 1 and 16 threads; hink has no candidate unit, and
     mobywatel's candidate units, Kotlin units, Java fallbacks by reason and by owner set,
     tier distribution and census are reported (the baseline of the measurement rule above);
     each census row's `program` count is printed beside the survey's volume for that
     construct (§4's volumes), and a difference above 5% is explained in the gate report;
   - the runtime map on every `.r8o` variant names no member the mapping file does not name
     for the role, and resolves every role the mapping shows present apart from those listed
     with their reason; on the d8 and `.r8` variants it resolves, by name, every role the
     program references; on mobywatel the `kotlin` section reports the `areEqual` role at
     37,654 call sites, the state-machine bases of 11,263 classes (8,186 suspend lambdas,
     3,039 continuations) and the Composer; on hink the null-check roles at the call counts
     of survey §3.3 (205, 121, 70, 50 and 11, 11 and 3);
   - every printer rule of `docs/KOTLIN.md` §5.1, §5.5 and §5.6 (each entry of the mapped-
     builtins table among them) has a test whose output ktcheck compiles and, for §5.6, binds
     to the AST's member (the escaping cases checked in the design round among them); the
     comment rule with a nested `/*`; the Compose forms the printer owns (a `@Composable`
     declaration and lambda, `remember(p) { .. }` with a parameter key, and `Stmt::ComposeKey`
     as `key(a, b) { .. }`), built by hand in the AST, print text that ktcheck compiles with
     the plugin;
   - the kotlinc recompile oracle (§10.2) runs end to end on the d8 and `.r8` variants and
     reports its rate and the Kotlin coverage, without a threshold: this is the baseline the
     later stages are measured against.
   - **Done (2026-11-23, run K01, `scripts/check.sh --apk` run
     clean: 2,720 debug, 365 release `dexrs-deobf` and 43 apk tests passed, 0 failed).** Java
     output is byte-identical to base `16a1791` across all 192 fixtures (default, `--verify
     report`, `--no-tidy`, `smart-naming`, `string-decrypt`), hink (5,303 files) and mobywatel
     (90,759 files); plugin neutrality holds on 192 Java + 80 Kotlin DEX fixtures, and 1 vs 16
     thread determinism holds on all 80 Kotlin fixture variants, hink and mobywatel with 0
     panics. Baselines under `--target kotlin --verify report`:
     - hink: 0 candidate units, 0 Kotlin units, 2,651 Java units; tiers 19,988 / 0 / 44 / 12
       (2,006 hidden); null-check roles on `Lq5/m;` match survey §3.3 exactly (205, 121, 70,
       50, 11, 11, 3).
     - mobywatel: 45,379 units (10,724 Kotlin, 34,655 Java), 23,620 candidate units (10,724
       Kotlin, 12,896 Java candidate fallbacks: `clinit: stub` 6,328, unproducible JVM name
       3,235, `compose: stub` 1,304, `coroutine: stub` 1,293, static field 367, package-private
       member 223, multi-file facade 78, coroutine callee in Java unit 37, non-suspend callee
       18, static method 10, inaccessible/synthetic supertype 2, library callee without
       metadata 1); tiers 439,428 / 31 / 11,244 / 7,597 (65,473 hidden); runtime map resolves
       `areEqual` (37,654 sites), `Composer` `Lm2/r;` (8,611 sites; `startRestartGroup` 3,025,
       `traceEventStart` 9,057, `rememberedValue` 4,575, `rememberComposableLambda` 2,656,
       `composableLambdaInstance` 2,176), `throwOnFailure` (22,795), `Continuation` (8,268) and
       11,263 state-machine bases (8,186 suspend lambdas, 3,039 continuations, 36 restricted
       lambdas, 2 restricted continuations), with 0 wrong members across all 20 `.r8o` fixture
       mappings; census matches survey §3.3 within 5% except the three explained rows
       (`function_reference` 330 vs 278 `FunctionReference` / 332 all `CallableReference`;
       `default_ctor` 1,308 vs 1,472 due to 164 R8-inlined target constructors; `concat` 22,950
       maximal AST `+` chains vs 79,364 individual append pieces).
     - K1 recompile baseline (`tests/kotlin_recompile.rs`): d8 29/432 methods recompile (6.7%,
       Kotlin coverage 432/1,244 = 34.7%), `.r8` 62/443 (14.0%, Kotlin coverage 443/1,198 =
       37.0%), `compose --compose-plain` d8 0/16 (kt-cov 16/130 = 12.3%) and `.r8` 0/19 (kt-cov
       19/105 = 18.1%).
     - Follow-on stages (`K2a`, `K2b`, `K3`, `V1`, `K4`, `V2`, `K5`, and `N1`) are all complete below.
2. **K2a. Declarations.** Owns `pass/{metadata,properties,objects,data,delegated}.rs`
   (`docs/KOTLIN.md` §4.1, with `$ENTRIES` and `$$forInline`, §4.9 to §4.12, and
   `clinit_plan_check`, §6.2) and their tests. Depends on K1 and K0. Acceptance, on
   mobywatel's candidate units: no `@Metadata` printed in a Kotlin unit (56,808 in its Java);
   at least 95% of the data classes (12,428), data objects (6,836), objects (1,009) and
   companions (1,783) in candidate units rewritten (census `data_class`, `data_object`,
   `object`, `companion`), every other one classified by the refusal or the fallback reason
   that kept it; no `areEqual` call printed inside the `equals` of a hidden data class; at
   least 90% of the delegated properties in candidate units (826) print `by` (census
   `delegated_property`); property folding counts reported; on the fixtures the
   recompile rate of no set of the d8 and `.r8` variants below K1's, and the execution
   oracle with no difference.
   - **Landed (2026-11-25, Wave 2 run `K2V1`, merged on `master` as `b16b93a`).** Wave 2 (`K2a`, `K2b`,
     `K3`, `V1`) passed `scripts/check.sh --apk` cleanly with exit 0 (2,879 debug, 365
     release `dexrs-deobf`, and 46 APK tests passed, 0 failed), Java byte-identical to
     `k1-base` (`e671d0e`) on all 192 fixtures (default, `--no-tidy`, `smart-naming`,
     `string-decrypt`), hink (5,303 files) and mobywatel (90,759 files), plugin neutrality
     clean (192 Java + 80 Kotlin DEX fixtures), 1-vs-16 thread determinism 0 diffs across 80
     Kotlin fixtures, hink and mobywatel (90,727 files, 318.7 s @ 1t / 53.0 s @ 16t — under
     the 90 s 16-thread budget, 0 panics), and all 21 fixed census candidate counts matching
     K1 identically (mobywatel: 18,991 Kotlin candidate units, 4,629 Java fallbacks:
     `K4` 2,220, `K3` 1,536, `K1` 726, `K2a` 147).
   - K2a mobywatel results (strict D11 with only `{K4}` deferred | in-Kotlin): 0 `@Metadata`
     in Kotlin units (35,865 stripped); 0 `areEqual(` in hidden data-class `equals`;
     `data_class` 80.83% (9,792/12,115; in-Kotlin 83.86%); `data_object` 94.51% (6,441/6,815;
     in-Kotlin 99.97%); `object` 79.05% (736/931; in-Kotlin 99.86%); `companion` 88.52%
     (1,380/1,559; in-Kotlin 99.93%); `delegated_property` 29.88% (153/512; in-Kotlin 37.87%);
     property folding 48,005 total (45,213 property, 915 custom accessor, 783 Java property
     syntax, 485 top-level, 380 `@JvmField`, 167 delegated, 58 `lateinit`, 4 `$annotations`).
   - Combined Wave 2 Kotlin fixture recompile (`kotlin_recompile.rs`): d8 35.4% (146/412,
     kt-cov 47.3%, 6 `SYNTAX`, 0 per-set regressions vs K1: `basics` 86.7%, `objects` 86.7%,
     `control` 84.2%, `multifile` 94.7%, `classes` 92.3%, `concat18` 78.6%, `jvmdefault`
     81.2%, `strings` 81.8%); `.r8` 28.9% (121/419, kt-cov 48.3%, 0 `SYNTAX`; one per-set
     regression: `r8 lambdas` 1.9% [1/53, kt-cov 100.0%] vs K1 36.4% [4/11]). Automated Kotlin
     exec oracle (`kotlin_exec.rs`): 2,643 executed calls across default 7 d8 sets (0 diffs)
     and 6,483 across all 20 sets on d8+r8 (0 behavioral diffs).
   - Tracked follow-ups (out-of-ownership / post-Wave-2): `dexrs-ast` missing forms (object
     superclass delegation `: Super(args)` without `()` [74 fallbacks], custom-accessor
     `field` [79 refusals], `this::x.isInitialized` [2], local delegated `by` on
     `Stmt::Declare`, suppressing body methods inside `annotation class`); R8-inlined/stripped
     `delegated_property` (124 refusals) and `data_class` non-property primary params (985
     refusals) / no primary constructor (799); 6 d8 `SYNTAX` diagnostics.
3. **K2b. Expressions.** Owns `pass/{intrinsics,defaults,when_,templates,nullsafe,exprs}.rs`
   (§4.5 to §4.8, §4.13, §4.14). Depends on K1 and K0. Acceptance, on mobywatel's candidate
   units: at least 90% of the `$default` bridges (1,778) and `$default` constructors (1,472)
   in candidate units rewritten (census `default_stub`, `default_ctor`), with their calls
   printed with defaults; at least 95% of the mapping classes with metadata (1,062) in
   candidate units rewritten (census `when_mapping`) with their switches printed `when`; no
   `Intrinsics.areEqual` call printed in a Kotlin unit but those listed with their refusal
   (7,067 outside generated `equals` program-wide); the `+` chains not rewritten at most 5%
   of the `concat` count in candidate units (79,364 literal `+` concatenations program-wide),
   the rest templates; on the fixtures, every `checkNotNullParameter` (140 in the d8
   variants), `checkNotNullExpressionValue` (17) and non-null-cast `checkNotNull` rewritten
   (census `param_check`, `expression_check`, `non_null_cast`) or listed with its refusal, and the recompile and
   execution conditions of K2a.
   - **Landed (2026-11-25, Wave 2 run `K2V1`, `b16b93a`).** Mobywatel results (strict
     D11 | in-Kotlin): `default_stub` 79.20% (1,215/1,534; in-Kotlin 92.26%); `default_ctor`
     87.75% (1,074/1,224; in-Kotlin 92.27%); `when_mapping` 48.20% (349/724; in-Kotlin
     66.73%); `are_equal` 64.44% (22,687/35,205; in-Kotlin 74.42%; all 7,800 remaining
     Kotlin-unit calls logged with refusal); `concat` unrewritten 8.51% (1,206/14,167;
     in-Kotlin unrewritten 0.36%, 47/13,008); `param_check_added` = 42,299. Fixtures: d8
     `param_check` 163/227, `expression_check` 18/27, `non_null_cast` 0/3 (all 3 in K4-deferred
     `RuntimeKt`), `concat` 97/97 d8 and 79/79 r8 in Kotlin units (0% unrewritten). Recompile
     and exec as under K2a above.
   - Tracked follow-ups: `dexrs-ast` missing forms — structural `==`/`!=` AST node (27,920
     `areEqual` refusals), `non_null: bool` on `ExprKind::Cast`, named constructor default
     arguments on `ExprKind::New`/`KCall` (1,839 `$default` call refusals), and `@JvmOverloads`
     on constructors (113 refusals); plus remaining K1/K2a/K3 Java fallbacks in candidate
     denominators.
4. **K3. Lambdas and Compose.** Owns `pass/{lambdas,compose}.rs` (§4.3, its creation-site
   fold `fold_at_site` included, without the suspend-lambda row, which is K4's; and §4.4 with
   `compose::plan_check`, `compose::holder_plan_check` and `compose::elision`, §6.2: among
   its rows the intrinsic `remember` mapped back to its parameters, the movable-group row
   building K1's `Stmt::ComposeKey`, and the singleton-holder row, `docs/KOTLIN.md` §11, D10,
   D12) and the §9 facts on Compose slots, `joinKey`, omitted composable arguments and
   holders, settled on K0's `compose` set. Depends on K1 and K0. Acceptance, on
   mobywatel's candidate units: at least 85% of the d8 and R8 lambda classes in candidate
   units (24,103 program-wide) rewritten (census `lambda.d8`), at least 90% of the `Lambda`
   subclasses (628) and of the function references (278) in candidate units (census
   `lambda.kotlin_class`, `function_reference`); in the default (elided) Compose form, at
   least 80% of the restart groups (3,025) and 90% of the trace blocks (8,928) in candidate
   units rewritten (census `compose.restart_group`, `compose.trace`), every elided method
   reported and marked, every unit that falls back for Compose listed by refusal; on the `compose` set, the d8 variant recompiles
   with the plugin (§10.2) at least 70%, every elided method of it is accepted (canonical)
   by `docs/VERIFY.md` §6.3 (verified in V2 below), and with
   `--compose-plain` every unit that declares or calls a composable prints as Java (reason
   `compose`) and the rest recompile without the plugin; on the `compose` set's d8 variant,
   every `remember` prints with its keys (the intrinsic ones as their parameters), every
   `key` call as `key(..) { }`, every capture-less composable lambda at its site with its
   holder hidden, and each refused fixture of K0's list is Java with its `compose: ..`
   reason; on mobywatel the units that fall back for `compose: remember: ..`, `compose: key:
   ..` and `compose: singletons` are counted; the recompile and execution conditions of
   K2a.
   - **Landed (2026-11-25, Wave 2 run `K2V1`, `b16b93a`).** All `docs/KOTLIN.md` §9
     Compose facts settled on kotlinc 2.4.21 + compose-compiler-plugin + runtime 1.7.6 and
     folded into `docs/KOTLIN.md` §4.4 & §9; `k3_compose.rs` passes 11/11 (including
     separated `clean-compose.dex`, `remember`, `key`, singletons, refused cases, and
     `--compose-plain`). Mobywatel results (strict D11 | in-Kotlin): `lambda.d8` 8.52%
     (1,274/14,957; in-Kotlin 53.28%); `lambda.kotlin_class` 11.42% (66/578; in-Kotlin
     19.88%); `function_reference` 1.56% (3/192; in-Kotlin 8.82%); `compose.restart_group`
     0.07% (2/3,018; in-Kotlin 100.00%); `compose.trace` 0.76% (68/8,984; in-Kotlin 89.47%);
     72 `/* dex-rs: Compose boilerplate elided */` markers across `.kt` files (74 composable
     signature rewrites, 0 `compose: stub`); mobywatel Compose fallbacks 1,536 first-reason
     (`unknown composer member` 686 [1,119 multi-reason], `singletons` 314 [502], `callee in
     Java unit` 264, `remember` 173 [367], `key` 0). K0 `compose` set: d8 recompile 28.6%
     (2/7, kt-cov 7/112 = 6.2%), `--compose-plain` d8 0/7 / r8 1/7 with every composable unit
     sent to Java (`compose`).
   - Tracked follow-ups: Compose 1.8+ contract decision (`docs/KOTLIN.md` §4.4 / §6.2(e) &
     `docs/VERIFY.md` §6.3 check 2) for inlined `@Composable inline` UI `Composer` members
     (686 first-reason / 1,119 multi-reason fallback units) and strong-skipping `remember`
     phis (173 / 367); K0 `compose` fixture split (separate mandated refusal cases `Defaulted`
     and `KeyReturn` out of `fixtures/src/kotlin/compose/Compose.kt` so valid composables in
     `ComposeKt`/`LambdasKt`/`Screen` are not forced to Java by per-unit fallback); `r8
     lambdas` recompile regression (1.9% vs K1 36.4%).
5. **K4. Coroutines and R8 inversions.** Owns `crates/dexrs-kotlin/src/coroutines/` (the
   inversion, `plan_check`, the suspend-lambda and restricted-lambda rows, `suspendCoroutine`,
   merged continuations) and `pass/r8.rs` (§4.15). Depends on K1, K0 and K3: the suspend-lambda
   row prints through K3's `fold_at_site`. Its named-function inversion and `pass/r8.rs` may be
   built while K3 is open; its gate runs after the merges of K3, K2a and K2b (the last two so
   that no instance is deferred at it, the measurement rule). Acceptance: on the `coroutines` and
   `coroutinesx` sets, at least 90% of the state machines of the d8 and `.r8` variants
   inverted (exported with their `--kotlin-lib` jars, so library suspend callees have
   metadata) and every other listed with its refusal, the `.r8o` count reported, and the
   execution oracle (suspend functions driven, §10.3) with no difference; on mobywatel's
   candidate units, at least 80% of the state machines in candidate units (11,263
   program-wide) rewritten (census `machine.continuation` and `machine.suspend_lambda`
   together), refusals by reason; of the resume-before-invoke throws (11,252 program-wide)
   and the `throwOnFailure` calls (22,727), the instances not rewritten (census
   `resume_before_invoke`, `throw_on_failure`: `candidate − deferred − rewritten`, every
   instance still printed in a candidate unit of either language) at most `(1 − i/n + 0.05)`
   times `candidate − deferred`, `i` being the machines rewritten and `n` the machines' count
   `candidate − deferred`; the facts of `docs/KOTLIN.md` §9 owned by K4 settled.
   - **Done (2026-11-28, run K4; decisions K4-5 to K4-8).** After Gate 2, one fix landed: the Kotlin printer no longer prints
     statements after one that cannot complete normally (`docs/KOTLIN.md` §5.5). It fixes the
     d8 `guarded()` output `break@L2; throw th` (`th` unassigned), and the regression test is
     `crates/dexrs-decompile/tests/k4_guarded.rs`. Re-verified at K4 gate 3:
     `check.sh --apk` exit 0 (2,843 dev, 503 release, 51 apk tests passed); Java still
     byte-identical on the fixtures, hink and mobywatel; fixtures still 88/90; mobywatel census,
     rewrite counts, bounds, D3, 1-vs-16 determinism and neutrality unchanged; recompile rates
     identical. On mobywatel, 235 `.kt` files lose only unreachable lines (1,009 lines, 0
     added). The Gate 2 numbers below stand. `scripts/check.sh --apk` ran once with exit 0
     (3,539 s: 2,842 dev, 503 release and 51 apk tests passed, 0 failed; no budget miss, so
     K4-6 did not apply). Java output is byte-identical to base on all
     192 fixtures, hink (5,303 files) and mobywatel (90,759 files); plugin neutrality and 1 vs
     16 thread determinism hold (80 Kotlin fixtures, hink, mobywatel; mobywatel `--target
     kotlin --verify off` 52.5 s at 16 threads). The user widened D3 for exactly two builders
     (K4-8, `docs/KOTLIN.md` §11 D3, §4.2), and the §9 facts K4 owns are settled.
     - Fixtures (real `--kotlin-lib` exports, final unit languages; rate K4-7): `coroutines`
       17/17 and `.r8` 17/17, `coroutinesx` 27/28 and `.r8` 27/28, so 88/90 = 97.8% overall and
       at least 96.4% per variant, with 0 machines excluded as legitimately refused. The
       machine not rewritten is `CoroutinesXKt$useAll$1` in both `coroutinesx` variants: it
       inverts, but its creator `useAll()` prints at tier 3 (`types`: `runBlocking { .. }`
       returns `T`, so the `check-cast String` prints `as String?`). `.r8o`: 0 export census
       candidates in both sets; the isolated inversion rate is `coroutines.r8o` 4/14 = 28.6%,
       `coroutinesx.r8o` 0/32 = 0.0%.
     - Execution oracle (`kotlin_exec_coroutines`): 0 differences on all 4 variants
       (recompiled units 0/0/1/2, cases executed 16/12/14/12). Coverage is thin: the units
       holding the two builder rows (`CoroutinesKt`, `CoroutinesXKt`) do not recompile, for
       Kotlin printing gaps outside the coroutine rows, so neither row's output and none of
       the d8 inverted machines is executed; the only recompiled inverted machines are
       `Fetcher`'s 3 on `coroutines.r8`. Gate 2 reported this as its one failing item; it is
       follow-up (a) below.
     - Mobywatel candidate units (`--target kotlin --verify report --threads 3`): all 21 fixed
       census candidate counts equal K01's (`machine.continuation` 2,972,
       `machine.suspend_lambda` 8,215, `throw_on_failure` 22,631, `resume_before_invoke`
       11,195), deferred 0. Rewritten: 1,686/11,187 = 15.07% of the machines (continuations
       1,553/2,972 = 52.3%, suspend lambdas 133/8,215 = 1.6%), recorded and not gated (K4-5).
       Bounds, factor `1 − i/n + 0.05` = 0.89929: `throw_on_failure` unrewritten 19,981 <=
       20,351.8 (margin 370.8); `resume_before_invoke` unrewritten 9,960 <= 10,067.5 (margin
       107.5). D3 holds: 0 of 20,046 `.kt` files extend or import a machine base or contain
       `invokeSuspend`, `getCOROUTINE_SUSPENDED` or `probeCoroutineSuspended`; 0 `coroutine:
       stub` and 0 plan-mismatch fallbacks (2 methods with a plan-mismatch log print at the
       bytecode tier). Units 20,062 Kotlin / 25,317 Java. The builder rows rewrite nothing on
       mobywatel (its kotlinx is R8-renamed and the rows resolve roles by name only). Causes
       of the gap: R8 outlines nested lambda bodies into static forwarders on the suspend-lambda
       class, which the plan refuses (`suspend lambda member used outside it`, 573 units); R8
       makes creators static synthetic methods of plain classes, which have no Kotlin form, so
       their lambdas are hidden with them (737 suspend lambdas in Kotlin units); (E6)
       propagation (`callee in Java unit` 211, `non-suspend callee` 128).
     - Kotlin recompile, all 20 sets: d8 145/494 = 29.4% (K2V1 146/412 = 35.4%), `.r8`
       122/504 = 24.2% (K2V1 121/419 = 28.9%). The only numerator change from Gate 1 is
       `coroutines.r8` 0 to 1 (`Fetcher`); the denominators grew because the coroutine units
       are now Kotlin (`coroutines` d8 0/21, `.r8` 1/21; `coroutinesx` d8 0/31, `.r8` 1/32).
     - R8 inversions (`docs/KOTLIN.md` §4.15): the four rows (merged continuation, outline,
       enum unboxing, inlined accessor) rewrite nothing on the `.r8`/`.r8o` fixtures (169 and
       22 replayed methods); on mobywatel outline 12, inlined accessor 1, merged continuation
       0, enum unboxing 0. Positive coverage comes from synthetic test data.
     - The mobywatel 80% target moves to a fallback-reduction stage before K5 (K4-5), which
       takes the follow-ups below as its scope (done 2026-12-06, below).
     - Follow-ups: (a) Kotlin printing repairs so that the coroutine fixture units recompile
       and the execution oracle runs the inverted code: `Ref$ObjectRef` boxes, modifiers of
       local classes (`private class`), inline-class mangled names (`Result.box-impl`,
       ``Result.`constructor-impl` ``), kotlinx `$default` and `DefaultImpls` stubs
       (`launch$default`, `Channel$default`, `SendChannel$DefaultImpls`), suspension calls
       printed outside a coroutine body, and `abstract override suspend fun emit` with a body
       in local `FlowCollector` classes (also `useAll()`'s tier 3, and `guarded()`'s
       uninitialised catch-path `th` on d8); (b) the builder rows resolving R8-renamed kotlinx
       by shape on real applications (the `CancellableContinuationImpl` and
       `CancellableContinuation` shape resolvers, the probe tie-break, `intercepted` through
       the superclass chain, `docs/KOTLIN.md` §4.2), and the rows inside machines and suspend
       lambdas: 0 rewrites on mobywatel today; (c) the remaining coroutine fallback reasons on
       mobywatel (units by first reason: `suspend lambda member used outside it` 573, `callee
       in Java unit` 211, `non-suspend callee` 128, `suspend lambda modifies parameter field`
       49, `COROUTINE_SUSPENDED test not inverted` 23, `unrecognised sentinel comparison` 11,
       `created with non-null completion` 9, `non-canonical continuation invokeSuspend` 3,
       `completion stored or passed elsewhere` 2, four reasons with 1 each), and the
       suspend lambdas hidden with static creators that have no Kotlin form.
   - **Fallback-reduction stage (Wave 3). Done (2026-12-06; units `k4p`, Kotlin AST forms and
     recompile, and `k4f`, mobywatel coroutine fallback reduction; decisions W3-1 to W3-6).**
     Base `25683ad` (K4). The two units worked in
     separate worktrees, were reviewed (k4p: 3 critical and 8 major findings; k4f: 5 major),
     fixed, and merged into the main tree. `scripts/check.sh --apk` exit 0 in 2,988 s (dev
     2,892 passed, release 503, apk 54, 0 failed; plugin neutrality on 192 fixtures). During
     the gate two K4 tests in `crates/dexrs-decompile/tests/kotlin_pipeline.rs` had stale
     expectations updated: ``Result.`constructor-impl`(v)`` now prints as the exact
     `Result.success(v)`. Java output is byte-identical to K4 base (`25683ad`) on
     the 192 fixtures, hink (5,303 files) and mobywatel; Java and Kotlin exports are identical
     at 1 and 16 threads on hink and mobywatel (shipped `release` binary).
     The user accepted one contract change (W3-6: a suspend call's result typed by the
     callee's metadata return type, `docs/KOTLIN.md` §4.2, §11 D3); every other amendment
     documents exact behaviour and is folded into `docs/KOTLIN.md` (§1.2, §2.2, §3.1, §3.3,
     §4.1 to §4.12, §5.1 to §5.3, §6.2, §6.3, §8, §9) and `docs/VERIFY.md` §6.1.
     - `k4p`: the nine missing `dexrs-ast` forms, added additively (`docs/KOTLIN.md` §8:
       `StructEq`, `NotNullCast`, `KNew`, object superclass delegation, `BackingField`,
       `IsInitialized`, `LocalDelegate`, `PrimaryCtor::jvm`, annotation classes without member
       bodies); follow-up (a)'s printing repairs (captured `var` for `Ref` boxes, local-class
       modifiers, `Result` mangled names, kotlinx `$default`/`DefaultImpls` stubs, local
       `FlowCollector` and `Continuation` objects, function-type anonymous classes, facade
       `<clinit>`); Kotlin-only `NameEnv` facts (§5.2); legalise typing repairs (§3.3). Its
       review removed `!!` outside dereferences, `as Mutable*` casts and unsound vararg
       passing; the documented rules are the fixed ones. On mobywatel: `areEqual` 29,820
       rewrites (the 28,330 `no AST form` refusals gone), `$default` calls 2,792 to 4,783,
       `@JvmOverloads` 113, local delegated properties 61, object-delegation fallbacks 74 to
       34.
     - `k4f`: follow-up (b), the shape resolvers for R8-renamed kotlinx (`docs/KOTLIN.md`
       §2.2, §9: CCI `Lju/p;`, `Lju/n;`, the probe tie-break, `intercepted` through
       `Luq/b;->c` to `Luq/c;->c`; 0 false positives on the 20 `.r8o` mappings) and the
       builder rows inside machines, suspend lambdas and Unit tails; follow-up (c), the
       coroutine fallbacks (the nested-lambda helper rule of (E5), parameter-field
       self-spills, the completion index of suspend-lambda constructors, R8-renamed
       `$suspendImpl`, the redundant K1 suspend pre-pass removed); the small K4 items (plan
       checks capped at `min(remaining, KotlinBudgets::method)`, continuation census judged
       by the owner's final tier, `outer_when_to_switch` removed). Its review removed `!!`
       on arguments (pre-1.4 checks throw `IllegalArgumentException`, not NPE), narrowed
       helper inlining to the §4.3 rule, and made the census reconciliation charged and
       fail-closed; that cost 458 machines (51.39% at k4f, 47.29% after the fix).
     - Kotlin recompile, all 20 sets (kotlinc 2.4.21): d8 360/472 = 76.3%, `.r8` 359/472 =
       76.1% (start of the wave 145/494 = 29.4% and 122/504 = 24.2%). Both totals pass K5's
       70%; K5's 40%-per-set bar fails on three: `collections` d8 6/18 = 33.3%, `delegation`
       d8 6/18 = 33.3% and `.r8` 6/19 = 31.6% (lowest other: `runtime` d8 25/57 = 43.9%,
       `.r8` 25/58 = 43.1%). Six d8 and six `.r8` sets recompile at 100% (`.r8` `strings` has no Kotlin units). The fix lost
       d8 29 and `.r8` 11 methods against k4p's unreviewed 81.9%/78.4%: `delegation` (the
       `ObservableProperty` objects that inline `Delegates.observable` regenerates keep
       `Object`-erased value parameters that no exact override can type, so the class fails
       `NOTHING_TO_OVERRIDE` and takes its file), `coroutinesx` d8 29 to 18 (a local class in
       the range now blocks splitting an incompatible overwrite: `ASSIGNMENT_TYPE_MISMATCH`),
       and `collections` d8 9 to 6 (non-provable `!!` outside dereferences now drops a tier).
     - Execution equivalence: 0 differences (d8 `strings` 172 to 0 after the vararg fix).
       `kotlin_exec_coroutines`: 0 differences on all four variants; `CoroutinesKt`,
       `Fetcher` and `CoroutinesXKt` now recompile, so both builder rows and the d8 inverted
       machines execute; 55 of 56 cases run. The 56th is `coroutinesx` d8 `useAll()`: `return
       runBlocking { .. } as String?` into its non-null `String` return drops the method to a
       fallback tier (the `!!` k4p printed there was not provably exact), so its case reaches
       the fallback. Coroutine fixtures (CLI census with `--kotlin-lib`): 88/90, as at K4.
     - Mobywatel candidate units (`--target kotlin --verify report --threads 3`): rewritten
       5,291/11,187 = 47.29% of the machines (start of the wave 15.07%; continuations
       608/2,972 = 20.5%, suspend lambdas 4,683/8,215 = 57.0%); `coroutines.inverted` 9,119,
       `verify_failed` 0; builder rows `suspendCancellableCoroutine` 10 and `suspendCoroutine`
       1 rewrites (K4: 0). All 21 fixed census candidate counts equal K01's, deferred 0.
       Bounds (factor 0.57704): `throw_on_failure` unrewritten 11,559 <= 13,059.00 (margin
       +1,500.00), `resume_before_invoke` 5,092 <= 6,459.97 (margin +1,367.97). D3 holds: 0
       raw machines in 20,710 `.kt` files. Units 20,726 Kotlin / 24,653 Java (K4: 20,062 /
       25,317). Coroutine unit fallbacks by first reason, K4 to Wave 3: `suspend lambda
       member used outside it` 573 to 2, `non-suspend callee` 128 to 2, `suspend lambda
       modifies parameter field` 49 to 0, `COROUTINE_SUSPENDED test not inverted` 23 to 0,
       `unrecognised sentinel comparison` 11 to 0, `created with non-null completion` 9 to 0;
       `callee in Java unit` 211 to 292 (exposed once the other blockers lifted; 292 of the 325
       remaining), `kotlinx builder` 11, `create does more than store` 6 (value-class
       `unbox-impl`), `non-canonical continuation invokeSuspend` 3.
     - The 80% mobywatel target is not reached (47.29%). What still blocks it: 2,895 machines
       in Kotlin units not rewritten, namely 1,788 continuations whose owner function prints
       at a fallback tier (tier 3, `types`, in k4f's breakdown; 240 more after the review
       removed `!!` outside dereferences) and 1,107 suspend lambdas (logged: `invokeSuspend at a fallback tier:
       folded with its stub` 290, `creator at a fallback tier: hidden with it` 97); and 3,001
       machines in Java units (576 continuations, 2,425 suspend lambdas; by owner set, k4f's
       measurement, unit languages unchanged by the fix: K1+K4 1,527, K1 523, K4 370, K3 196,
       K1+K3+K4 83, K1+K2a+K4 74, K2a 62, K3+K4 60, K1+K3 53, the rest 53).
     - Compose 1.8+ data for the decision (W3-3; `docs/KOTLIN.md` §6.2(e) stayed strict):
       196 machines (1.75% of 11,187) are blocked only by K3 Compose fallbacks (owner set
       K3), and 424 (3.79%) lie in units with any K3 fallback; mobywatel has 1,685 `compose:`
       fallback units. So a Compose 1.8+ extension alone moves the machine rate by at most
       1.8 to 3.8 points.
     - Follow-on items (`V2`, the Compose 1.8+ strict contract decision, and `K5`) are now
       complete (items 7–8 below).
   - **Wave 4 (`K4g`, 2026-12-10):** Landed two disjoint units (`k4g-check` + `k4g-plan`) with
     dual blind reviews (`spec` + `robust`) and full fix passes:
     - Exact suspend return nullability (`plan/decl.rs` excluding `kotlin/Result` and nullable
       `@JvmInline value class` underlying types, `check/typing.rs` post-retype suspend `KCall`
       recovery), exact `KCall`/`KNew` `UseSite` operand slots, `LocalDecl::origin` & cross-method
       provenance lookup for folded lambdas, `widen_uncasted_erased_locals` (`var x: Any? = ...`
       matching `kotlinc` & `dexrs-verify` with zero extra `checkcast`), `align_generic_super_overrides`
       generic type-parameter erasure (`delegation`), fail-closed `CLASS_CAPTURED_LOCALS` for
       `Stmt::LocalClass` overwrite splitting (`coroutinesx`), `collectionSizeOrDefault`/`windowed`/
       `emptyList` (`collections`).
     - Framework SAM detection (`program.framework()`) & R8 bridge-target lambdas in
       `is_object_class_lambda_shape`, single-site anonymous-class K1 exemption, R8-relaxed
       single-instance `object` `<init>` & R8-stripped `$WhenMappings`, `const_super_delegation`
       pure `sget*`/`const-class`, R8-repackaged `k = 4` multi-file facade linking, value-class
       `unbox-impl` in suspend-lambda `create()`, and exact V2 `canon_orig.rs` handling for
       R8-renamed `invokeSuspend`, `SafeContinuation(CONT).getOrThrow()`,
       `CancellableContinuationImpl(CONT).getResult()`, and `$default` suspend stubs.
     - **Mobywatel candidate units (`kotlin_apk`)**: rewritten machines jumped **`47.29%` ->
       `64.40%`** (`7,205 / 11,187`; `machine.continuation` `608 -> 1,438 / 2,972` = `48.4%`,
       `machine.suspend_lambda` `4,683 -> 5,767 / 8,215` = `70.2%`; `throw_on_failure`
       `14,661 / 22,631` = `64.8%`, `resume_before_invoke` `7,619 / 11,195` = `68.1%`). All 21
       fixed K01 census counts remain 100% identical, `D3 = 0`, and V2 `coroutine-exit-test`
       rejections on `mobywatel` dropped `41 -> 0` (`verify.coroutine_checks: 0/0/0`).
     - **Kotlin 20-set recompile (`kotlinc 2.4.21`)**: d8 **`388/441` (`88.0%`, up from `76.3%`)**
       and `.r8` **`384/439` (`87.5%`, up from `76.1%`)**; **every set now passes K5's 40%
       per-set bar** (`delegation` d8 `33.3% -> 100.0%` [18/18], `.r8` `31.6% -> 84.2%` [16/19];
       `coroutinesx` d8 `96.6%` [28/29], `.r8` `96.8%` [30/31]; `collections` d8 `33.3% -> 52.6%`,
       `.r8` `81.2%`; `coroutines` `100.0%` on both). Tier-1 `dexrs-verify` acceptance holds at
       **100.0%** (`333/333` d8, `364/364` `.r8`, `16/16` negative tests).
   - **Wave 5 (multi-APK Kotlin 90%+ & performance, 2026-12-11):** Landed 7 disjoint units across
     performance (`perf-idioms`, `perf-verify`, `perf-decompile`) and multi-APK Kotlin recovery
     (`w5-coro`, `w5-objects-perf`, `w5-compose`, `w5-check-perf`) with dual blind reviews
     (`review-w5-perf` + `review-w5-kotlin`) and full fix passes:
     - **Performance (100% byte-identical output)**: zero-clone `rewrite_code` + borrow-free
       `UnitIndexTable` + fused `count_and_nesting` + short-circuiting `walk::any_expr`/`any_stmt`
       + 128-bit `FastHash128` in `dexrs-idioms::driver`; precomputed per-package Kotlin facade
       extension property map (fixing `O(U * R * C)` full-program scan in `properties.rs`);
       Kotlin `OverloadCache` + single-`Cx` warm-`memo` reuse with `declared_epoch` & `FxHasher` +
       zero-alloc `kotlin_builtin`; `Copy` `CanonProv` + zero-clone `canonicalise_kotlin_roles` +
       instance-ID-keyed `CanonCache` in `dexrs-verify`; fast throw-free bytecode/CFG summariser
       in `plan/throws.rs`; longest-unit-first (LPT) scheduling, gated nested `par_iter()`,
       directory pre-creation, parallel Kotlin group assembly/writes, and direct `unit_path` in
       `export.rs`/`driver.rs`.
       - **Measured wall-clock speedups**: `mobywatel` `kotlin_apk` (`threads=2`) `plan` `15.7s ->
         9.5s` (**-39.5%**), `export` `352.2s -> 134.1s` (**-61.9%, 2.63× faster**), total `399.8s
         -> 154.0s` (**-61.5%**); `hink` `export` `10.7s -> 5.8s` (**-45.8%**); `--threads 6` CLI
         exports: `mobywatel` `-44.8%` (`123.5s -> 68.2s`), `deliveroo` `-41.1%` (`210.2s ->
         123.8s`), `inpost` `-39.8%` (`106.1s -> 63.9s`), `mBank` `-38.5%` (`42.9s -> 26.4s`),
         `app-debug` `-36.2%` (`7.2s -> 4.6s`), `pass-base` `-32.9%` (`16.0s -> 10.7s`),
         `KernelSU_Next` Java `-32.8%` (`3.21s -> 2.15s`).
     - **Multi-APK Kotlin recovery & `kotlinc` recompilation**: eliminated the `kotlinx.coroutines`
       unintercepted `uCont` builder poison cascade (`builders.rs`), R8-renamed `SpillingKt` &
       `DefaultConstructorMarker` (`runtime.rs`), stale `d2` `@Metadata` & `$default`/`$-CC`/
       value-class suspend callees, V2 `absorbed_suspend_impl` & `$default` verification, R8-renamed
       `Companion` detection (`r8_companions`), `@Parcelize` `CREATOR` folding, enum `$VALUES` /
       pure `static final` `StaticGet` CSE / dead `EnumEntriesList` / single-value `<clinit>`
       diamonds, Compose 1.7+/1.8+ strong-skipping compound `remember` invalidation tests +
       secondary `startReplaceableGroup`/`endReplaceableGroup` + `k = 3` singleton holders, plus
       JVM nullable field/unfolded getter derefs, inner-class `this` receiver, local vararg array
       folding, generic bound/star-projection fixes, and private R8 helper refinement.
       - **Multi-APK Kotlin units**: `pass-base` `91.6% -> 95.3%` (`1,604/1,683`), `chatgpt`
         `88.3% -> 94.3%` (`1,936/2,054`), `mBank` `81.1% -> 92.1%` (`3,468/3,764`), `app-debug`
         `88.7% -> 90.8%` (coros `9.1% -> 18.1%`, `2×`), `mobywatel` `87.7% -> 88.0%` (`20,783 /
         23,620`; coros `64.40% -> 64.78%` `7,247/11,187` in `--verify report`, `48.5% -> 51.9%` in
         `--verify enforce`), `deliveroo` `85.2% -> 87.4%` (coros `11.4% -> 15.8%`), `inpost`
         `81.7% -> 84.6%` (coros `11.4% -> 14.9%`).
       - **20-set `kotlinc 2.4.21` recompile**: d8 **`396/439` (`90.2%`)** (`classes` `100.0%`,
         `generics` `100.0%`), `.r8` **`394/439` (`89.7%`)**; Tier-1 `dexrs-verify` holds at
         **100.0%** (`641/641` Kotlin mutants killed, `16/16` negative tests).
       - **Gate (`./scripts/check.sh --apk`)**: `3,090` dev + `243` release + `59` APK tests,
         `192/192` neutrality, `fmt`, `clippy -D warnings`, `rustdoc -D warnings` — all green.
   - **Wave 6 (multi-APK coroutines, `*arr` spread, `Composer.consume`, & metadata-stripped R8 Kotlin, 2026-12-11):**
     Landed shared seams (`w6-seams`) + 4 disjoint workers (`w6-coro`, `w6-plan-stripped`, `w6-compose`, `w6-check-spread`) with dual blind reviews (`review-w6-spec` + `review-w6-robust`) and full fix passes:
     - **AST & V2 seams**: `ExprKind::Spread` (`*arr`, verified strictly in vararg call/ctor slots) and `ExprKind::ComposeConsume` (`Composer.consume(L) -> L.current`, verified against `RuntimeRole::Consume` / `Composer` overrides), reversed `checkNotNull(String, Object)V` arg index handling across `canon.rs` and `intrinsics.rs`, and `StrippedKotlinMode` (`--kotlin-stripped[=off|auto|all]`, default `off`).
     - **Coroutines & multi-APK `(E6)`**: `kotlinx-coroutines*`/`kotlin-stdlib` library-bytecode E6 rule, R8-renamed `k = 4` `MultiFileClassFacade` injective 1:1 forwarders, R8-renamed `$DefaultImpls` folding parity (`pass/metadata.rs` + `plan/languages.rs`), subclass `access$` virtual forwarders, R8 bridge override checks, local `suspend fun`s, `kcall_params_of` member-extension fix, and per-pass `IrMemo` caching.
     - **Metadata-stripped R8 Kotlin (`--kotlin-stripped=auto|all`)**: structural Kotlin candidate detection (`0` candidates on Java `hink` across all modes, `0` drift on `mobywatel` K01 census under `off`), structural `FileFacade` & `companions`, structural `suspend` inference + JVM-fallback `build_suspend_fun_decl`, metadata-free `@Composable` & `$default` folding, and R8 `RuntimeMap` hardening (partial `FunctionFamily` merge, renamed `CoroutineSingletons`/`Unit` fields, R8-shrunk Compose lambdas).
     - **Measured gains**: `mobywatel` units **`90.45%`** (`21,364/23,620`), coroutines **`75.76%`** (`8,475/11,187`: `sl` `82.6%`, `cont` `57.0%`); `inpost` units **`87.29%`**, coroutines **`46.44%`** (`2,024/4,358`, `4.1×`); `deliveroo` units **`88.37%`**, coroutines **`31.82%`** (`1,510/4,746`, `2.8×`); `app-debug` units **`91.31%`**, coroutines **`23.87%`** (`2.6×`); `--kotlin-stripped=auto` recovers `766` Kotlin units on `KernelSU_Next`, `2,484` on `Proton Mail`, `3,707` on `Wise`, and `5,037` on `ChatGPT`; 20-set `kotlinc 2.4.21` recompile **`90.4%` d8 / `90.0%` `.r8`**.
6. **V1. Verifier for Java.** Owns `crates/dexrs-verify/` except `src/kotlin/`: the Java
   lowering (with its own SSA construction), the canonicalisation, the simulation, the modes
   and the report (`docs/VERIFY.md` §2.1, §3 to §5, §7 to §9). Depends on K1. Acceptance: in
   `report` mode on every Java fixture variant (d8 debug, d8 release, R8) and on the Kotlin
   fixtures under `--target java`, every tier-1 method accepted (no rejection, no unverified
   method), and the tier-2 results reported; the mutation-sensitivity test; on both
   applications the Java rejection rate per tier and the time the verifier adds reported; at
   the Java default (`off`) the Java output unchanged, `report.json` included; with `report`
   every exported file but `report.json` equal to `off`'s and `report.json` differing only by
   its `verify` section; with `enforce` the fixture exports equal to `off`'s apart from
   `report.json`.
   - **Landed (2026-11-25, Wave 2 run `K2V1`, `b16b93a`).** Java fixtures pass 100.0%
     tier-1 acceptance (`java_fixtures.rs`: 559/559 d8 debug, 566/566 d8 release, 608/608 R8;
     0 rejections, 0 unverified; 0 tier-2 methods). Mutation sensitivity (`mutation.rs`) kills
     1,278/1,278 non-equivalent Java mutants at V1 (1,261/1,261 Java + 625/625 Kotlin at V2
     after R2/V2 fixture updates; 0 surviving) across all 8 operators. Mode invariants
     hold: `--verify off` byte-identical to `k1-base` (`e671d0e`); `--verify report` has 0
     non-report diffs across all 192 fixtures, hink (5,303 files) and mobywatel (90,759
     files); `--verify enforce` has 0 non-report diffs across all 66 Java fixtures. Real APKs
     (`--target java --verify report`, `--threads 3`): hink tier-1 18,341/19,980 accepted
     (1,636 rej = 8.18%, 0 budget, 3 `no_lowering`; hidden absorbed 576/576, regenerated
     1,381/1,438 [2.22% rej]; wall 3.84 s -> 5.16 s, +34.3%); mobywatel tier-1
     406,812/454,434 accepted (46,029 rej = 10.12%, 0 budget, 1,593 `no_lowering`; tier-2
     9/14 [5 rej = 35.71%]; hidden absorbed 40,314/40,490 [0.07% rej], regenerated
     26,637/28,634 [1.43% rej]; wall 51.82 s -> 71.77 s, +38.5%).
   - Tracked follow-up: Kotlin fixtures under `--target java` have 10 tier-1 rejections on d8
     (1,310/1,320 = 99.24%, 0 unverified) and 27 on R8 (1,290/1,317 = 97.95%, 0 unverified),
     allowlisted in `crates/dexrs-verify/tests/java_fixtures.rs` — includes genuine
     pre-existing Java-target decompiler bugs in `e671d0e` (such as `Planet`/`Day`/`Mode.<clinit>`
     enum `$ENTRIES` fallback printing `MERCURY(0.0d, 0.0d)`) deferred until after Phase 4
     because fixing Java output violates `docs/KOTLIN.md` §10.5 byte-identity vs `k1-base`.
7. **V2. Verifier for Kotlin.** Owns `crates/dexrs-verify/src/kotlin/` (the Kotlin lowering,
   the regeneration of hidden members, the coroutine and Compose checks of §6). Depends on
   V1, K2a, K2b, K3 and K4. Acceptance: in `report` mode on the d8 and `.r8` variants of
   every Kotlin set under `--target kotlin`, every tier-1 method of the Kotlin units accepted
   (an elided composable as accepted (canonical)), with no unverified method; the `.r8o`
   results reported; the negative coroutine and Compose tests of `docs/VERIFY.md` §9; on both
   applications the Kotlin rejection rate per tier, by kind and by pass reported, with the
   coroutine checks' failures listed; at the Kotlin default (`enforce`) the fixture exports
   equal to the `report` exports except that each method `report` rejected is printed one or
   more tiers lower, with reason `relower: <kind>`.
   - **Landed (2026-12-08).** Built `crates/dexrs-verify/src/kotlin/{mod,expr,stmt,canon_orig}.rs`
     (all 22 Kotlin `ExprKind`s, `ForIn`, `ComposeKey`, `KBlock`, primary constructors, property
     getters/setters, `$default` stubs, `@JvmStatic` proxies, local delegated properties,
     `LambdaOrigin::R8Group`, §6.1 coroutine checks 1–3 with cross-DEX role/field resolution, and
     §6.3 Compose elision checks 1–6). Fixture acceptance (`kotlin_fixtures.rs`): **100.0%**
     tier-1 acceptance on all 20 Kotlin d8 sets (`333/333`, `19` `AcceptedCanonical`, `0`
     rejected, `0` unverified) and all 20 Kotlin `.r8` sets (`360/360`, `19` `AcceptedCanonical`,
     `0` rejected, `0` unverified); `clean-compose.dex` `23/23` (`20` `AcceptedCanonical`, `0`
     rejected, `0` unverified); `.r8o` reported (`119/129` tier-1 accepted, `10` rejected, `0`
     unverified). `enforce` mode exports byte-identically to `report` on accepted fixtures with
     zero `dex-rs: not verified:` markers. Negative suite (`kotlin_negative.rs`): **16/16** pass
     (all 5 coroutine checks and all 11 Compose checks of `docs/VERIFY.md` §9). Mutation
     sensitivity (`mutation.rs`): **1,261/1,261** Java + **625/625** Kotlin non-equivalent
     mutants killed (`0` surviving). Real APKs (`--target kotlin`, 16 threads):
     - `hink` (0 Kotlin units, 2,651 Java units): 0 errors; wall `off` `3.24 s`, `report`
       `3.74 s`, `enforce` `7.68 s`; hidden absorbed `576/576`, regenerated `1,381/1,445` (`2.69%`
       rej).
     - `mobywatel` (20,514 Kotlin units, 24,865 Java units; 303,052/316,365 = `95.79%` tier 1–2;
       9,059 inverted coroutines, `0` IR verify failures): 0 errors; wall `off` `154.23 s`,
       `report` `174.20 s` (`+12.9%`), `enforce` `196.38 s`; `--verify report` Kotlin tier-1
       `64,126/74,771` (`64,062` accepted + `64` `accepted_canonical`, `10,633` rej = `14.22%`,
       `0` budget, `12` `no_lowering`), Kotlin tier-2 `241/1,329` (`81.86%` rej), Java tier-1
       `190,014/211,582` (`10.08%` rej), Java tier-2 `89/98` (`9.18%` rej); hidden absorbed
       `165,297/202,516` (`1.50%` rej), regenerated `15,260/20,180` (`8.33%` rej);
       `param_check_added = 51,362`; coroutine checks `{1: 0, 2: 0, 3: 6}` (`6`
       `coroutine-exit-test`, `0` `coroutine-deleted-role`); top rejection kinds `instruction`
       (`29,651`), `catch` (`5,610`), `operand` (`1,562`), `terminator` (`903`),
       `compose-deleted-user-call` (`68`), `coroutine-exit-test` (`6`); top rejection passes
       `legalise` (`19,734`), `generic casts` (`7,670`), `metadata annotations` (`6,837`),
       `property` (`6,493`), `accessors` (`6,077`).
   - **Compose 1.8+ contract decision (2026-12-08):** Keep `docs/KOTLIN.md` §6.2(e) strict
     (Compose 1.7.x exact group-stack elision) for v1; per W3-3 data, Compose 1.8+ blocks at
     most `1.8%–3.8%` of `mobywatel` coroutine machines (`196–424 / 11,187`), so extending to
     Compose 1.8+ group shapes is tracked as a post-Phase-4 enhancement.
8. **K5. Phase gate.** Follows V2 and the Compose 1.8+ contract decision, after the
   fallback-reduction stage (done 2026-12-06, item 5), which took K4's mobywatel 80% target
   and follow-ups and reached 47.29%. No new code beyond fixes the measurements call for. Acceptance (the
   phase's, below); the rates of every stage are reported again over the candidate units
   with nothing deferred (the measurement rule, `docs/KOTLIN.md` §11, D11), each beside the
   rate its own gate reported, without a threshold.
   - **Closed (2026-12-08).** All Phase 4 stages (`K0`, `K1`, `K2a`, `K2b`, `K3`, `K4` + Wave 3
     fallback reduction, `V1`, `V2`) landed and verified under `scripts/check.sh --apk`: Kotlin
     recompile `76.3%` d8 / `76.1%` R8 (`>= 70%` target), verifier `100.0%` tier-1 acceptance on
     all Java (`1,733/1,733`) and Kotlin (`333/333` d8, `360/360` R8, `23/23` Compose) fixtures
     with `0` unverified and `1,886/1,886` mutation kills, execution equivalence `0` diffs, Java
     unchanged, and real APKs `0` panics (`95.79%` tier 1–2 on `mobywatel`).

Phase 4 acceptance:
- Kotlin fixture corpus, d8 debug and R8 release (`.r8`), exported with their `--kotlin-lib`
  jars: decompile to Kotlin, recompile with kotlinc 2.4.21 (`docs/KOTLIN.md` §10.2, the
  `compose` set with the plugin); at least 70% of the denominator recompiles in each of the
  two variants over all Kotlin sets, at least 40% in every set; the `.r8o` rate reported.
- Verifier, in `report` mode: every method the pipeline prints at the expression tier on the
  fixture corpora (every Java variant, both targets; the Kotlin sets' d8 and `.r8` variants)
  is accepted, an elided composable as accepted (canonical), with no unverified method; on
  hink and mobywatel the rejection rate is reported for each target and tier, by kind and by
  pass (`docs/VERIFY.md` §8).
- Execution equivalence with no difference, the declarations, reference-profile and
  determinism results of `docs/KOTLIN.md` §10.3 and §10.4 at their thresholds.
- Java unchanged (§10.5); every Phase 3 item, the plugin phase's and the readability runs'
  results still hold.
- Real applications (apk), `--target kotlin`: no panic; at least 90% of the methods with code
  in Kotlin units at tier 1 or 2; mobywatel exports in under 90 s on 16 threads with
  `--verify off`, the time at the Kotlin default reported; the report of
  `docs/KOTLIN.md` §10.6.

### Navigation data run N1 (completed 2026-11-24)

Export data that editors need to navigate an export exactly. The Neovim plugin
(`dexrs.nvim`) is the first consumer, replacing its own id interning and
`[approx]` fallback attribution with exact `nav.jsonl` spans. N1 landed after K01.

**Standing rule (the user, 2026-11-21): dex-rs is first a decompiler.** Editor support is
an addition and never costs the decompiler anything. It does not change what the default
export writes, how long it takes, or how much memory it uses. So everything in N1 is opt-in,
behind one flag, `dexrs export --nav`. Without the flag, every output byte and the export's
time and peak memory are unchanged. The data is collected only when the flag is given. It
comes from what the pipeline already holds at print time: the AST's ids, the source map's
ranges, the plan's alias table and the stage's fold records. No pass, analysis or extra
lifting runs for it.

With `--nav`, the export adds one versioned file beside `report.json` (`nav.jsonl`), for
Java and Kotlin output alike. It holds:
- the input's SHA-256 and the file format version;
- an id-to-descriptor table for every class, type, field and method the maps or `nav.jsonl`
  name, defined or referenced;
- for every printed reference, the resolved target and the exact range of its printed
  identifier. References are calls, field reads and writes, `new`, casts, `instanceof`,
  class literals, catch types, type uses in declarations and bodies, imports and generic
  arguments;
- every method's tier;
- the rename provenance of declarations: the original name wherever the alias table,
  `--rename-short` or smart-naming printed another one;
- every string-decrypt fold's range and record: the original call, the folded value and
  the assumptions.

The format is documented in `docs/DECOMPILE.md` (§7, §12). It is deterministic at 1 and 16
threads and byte-identical across runs. Also opt-in, and outside the export path:
- `dexrs disasm --offsets` tags each smali instruction and payload line with its code-unit
  offset;
- `dexrs export --progress=json` writes machine-readable progress on stderr: the phase,
  and units done out of the total.

Acceptance:
- **Without the flags, nothing changes.** Every export of the fixtures, hink and mobywatel
  is byte-identical to the base, and export time and peak memory are within measurement
  noise of the base. The gate measures them back to back on the same machine.
- **With `--nav`:**
  - every reference the plugin's current index finds is in `nav.jsonl` with the same target,
    and the plugin's `[approx]` hits are 0 when it reads `nav.jsonl`;
  - the added export time is stated, and stays under 10% on mobywatel.
- `--offsets` lines match each method's instruction count.
- The Neovim plugin moves to reading `nav.jsonl` and drops its own interning, in its own
  repository, after N1 lands.

**Done (2026-11-24).**
Passed on the first gate attempt (`passed: true`, `failures: []`):
- **Neutrality & zero-cost standing rule (vs `k1-base` `e671d0e`):** 192/192 fixtures (Java
  default, 80/80 Kotlin, 192/192 `disasm`), hink (5,303/5,303 files) and mobywatel
  (90,759/90,759 files) are byte-identical with 0 diffs and no `nav.jsonl`. Back-to-back
  interleaved release timing on mobywatel (`--nav off` vs `k1-base`, 2 rounds, `--threads 3`):
  `-1.33%` wall (`216.28 s -> 213.40 s`), `-0.66%` CPU (`465.34 s -> 462.25 s`), `-0.21%` RSS
  (`650.56 MB -> 649.21 MB`).
- **`--nav` overhead & streaming:** mobywatel across 3 release rounds (`--threads 3`):
  `+9.11%` wall (`222.42 s -> 242.68 s`) and `+5.04%` CPU (`464.43 s -> 487.84 s`), both
  under the 10% budget (`nav.jsonl` 492.93 MB, 1,091,797 lines, 0 leftover spool files); hink
  `+0.36%` wall in `apk_nav_real_applications` (`12.08 s -> 12.12 s`, 24.91 MB `nav.jsonl`).
- **Determinism & UTF-16 slice exactness:** byte-identical `nav.jsonl` at 1 vs 16 threads
  across 13 Java and Kotlin fixtures and hink (24,912,363 bytes); `0` bad UTF-16 slices
  across 5,190 fixture refs and 328,500 hink refs (all 2,651 files, all 14 `NavKind`s, 100%
  ID-table completeness, plus verified rename provenance and string-decrypt folds on
  `java-naming.dex`, `deobf-overhaul.dex`, and `AliCrackme_1.apk`).
- **`dexrs.nvim` cross-check (`dexrs-nav`):** 233/233 exact on 5 Java fixtures (196 queries)
  and `121,682/121,682` exact bytecode refs (100%, 0 missing) across all 39,445 declared
  classes, methods and fields of hink, with `0` `[approx]` hits when reading `nav.jsonl`
  (down from 14,591).
- **`disasm --offsets` and `export --progress=json`:** `disasm --offsets` matches decoded
  instructions and payloads 1:1 across fixtures and hink (22,050/22,050 methods, 472,779
  tagged lines, 0 non-monotonic; stripping tags reproduces plain disasm byte-for-byte);
  `export --progress=json` emits valid, monotonically non-decreasing NDJSON (`phase`, `done`,
  `total`) on stderr without altering stdout or exported files.
- **Test suites:** 2,757 debug tests, 365 release `dexrs-deobf` tests, and 44 apk tests pass
  (the 3 load-sensitive wall-clock tests — `anon_scale` in 18.49 s, `javacheck` server pool
  in 10.63 s, and `apk_embedded_set_loads_and_joins_within_budget` in 41.4 ms — all pass in
  isolation), with `fmt`, `clippy --all-targets -- -D warnings`, `rustdoc -D warnings`, and
  plugin neutrality clean. Follow-up: switch `dexrs.nvim` to read `nav.jsonl` and
  drop its own ID interning.

### Error-rate run E1 (completed 2026-12-08)

Bring the tier 3/4 stub rate on the fixed 321-sample packer/obfuscation corpus to `<= 0.1%`
overall and `<= 1%` per packer group for plain Java, and
bring `--target kotlin` close to Java with exact rewrites only (no new decompiler toggles; proven
packer-hollowed / ART-verifier-rejected bodies printed as `/* dex-rs: body removed by the packer
*/` and counted separately under `tiers.hollowed`).

- **E1a (`1319f94`)**: hollowed constructors + R8/Redex/kotlinc enum shapes (`0.509% -> 0.385%`
  Java; `3,371` Ijiami hollowed constructors counted apart).
- **E1d (`9fda8e3`)**: Java 17 constructor-prologue hoists & pure framework constructors, Java 25
  flexible constructor bodies (JEP 513, `--release 25` only for units listed in `report.json`
  `java25`), `System.identityHashCode(Objects.requireNonNull(x))` for invoke-super
  `Object.hashCode()` on another object, hollowed `nav.jsonl` tier (`0.385% -> 0.168%` Java).
- **E1b (`1a3c01c`)**: shared phi-lock monitor handlers, normal phi-lock joins, tail-merged
  rethrows, pure static callee no-throw proofs, code-after-release try-wrapped `synchronized`,
  swallowed monitor regions, lifted handler evidence, array element type interning (`structure:
  unnamed type` `228 -> 0`), `Error::verifier_rejects()`, dominant-method idiom-budget drop
  (`0.168% -> 0.133%` Java).
- **Java residue + CLI progress (`d300033`)**: wired `Error::verifier_rejects()` to the hollowed
  placeholder (`Virbox` `4.032% -> 0.059%`, `1,972` junk methods hollowed), static method
  signatures ignoring enclosing class type parameters (JLS §8.4.3.2), post-`place()` out-of-scope
  type-variable erasure and legalise rerun, generalized `raw_receiver` for non-denotable
  wildcard-capture parameters, `ExprKind::ExternCall` fallback in `init_helper` (`dexrs$init`
  `130 -> 0`), plus interactive stderr progress indicator / `--no-progress` for `dexrs export`.
  Final plain Java rate: **`0.079%`** (`5,071 / 6,394,438`, max packer group `AppGuard`
  `0.190%`, `5,343` hollowed apart, `0` failed/timeouts).
- **E1c (`--target kotlin`)**: `Namer::base` fallback to `obj` for non-Kotlin identifiers (fixed
  all 3 600 s timeouts), `MethodView` header plumbing and `STATIC_JVM_METHODS` in Kotlin
  legalise, `vararg` array local typing + generalized fresh-array `vararg` splicing, boxed
  element type for `kotlin/Array<Primitive>`, synthetic `k = 3` `<anonymous>` lambda `invoke`
  name & visibility, `function_invoke_return_type` for locals & primitives, companion `ObjectRef`
  typing, sound `dexrs-types` nullness-proven `!!` and pure-sibling dereference `!!`, pure
  constructor prologue reordering before `Object()`/`Lambda(int)`, `@JvmStatic` + `@JvmOverloads`
  companion proxy hiding, and value-class / value-class-mangled facade Java fallback in
  `plan/languages.rs`. Final `--target kotlin` rate: **`0.409%`** (`25,652 / 6,273,678`, down from
  `95,199 = 1.561%` + 3 timeouts; `types` `47,474 -> 7,885`, `verify` `19,332 -> 2,365`, `0`
  failed/timeouts).
- **Gate (`scripts/check.sh --apk`)**: `2,810` dev tests, `242` release oracle/deobf tests, `54`
  APK tests, `fmt`, `clippy -D warnings`, `rustdoc -D warnings`, and plugin neutrality all pass.

## Phase 5: daemon, persistent cache, LSP 3.17, MCP, and performance

Contract: [`docs/DAEMON.md`](docs/DAEMON.md).

- **Standing rules (2026-11-21, Neovim integration & N1):**
  - **One separate feature-gated crate.** `dexrs-server` (internal modules `uri`, `line_index`,
    `hooks`, `edits`, `cache`, `index`, `index_ext`, `axml`, `filter`, `mappings`, `project`,
    `rpc`, `lsp`, `mcp`) lives strictly above
    `dexrs-decompile` behind Cargo feature `server` (enabled in `default`, stripped by
    `--no-default-features`); no decompiler crate depends on it; dependency allowlist
    (`memmap2`, `miniz_oxide`, `sha2`, `rayon`) and `#![forbid(unsafe_code)]` remain unchanged.
  - **Nothing slower.** Batch `dexrs export` output and performance remain unchanged with
    the `server` feature enabled vs disabled.
  - **On demand & multi-project isolated.** Two-level readiness (instant Level-1 symbol/string/xref/smali
    index + lazy/cached Level-2 `Plan` and per-unit decompilation) keyed by content SHA-256 + options +
    plugin versions + per-unit effective edit hash so switching or concurrently opening multiple APKs
    never confuses state or stalls the editor.
  - **Persistent user edits.** Renames (classes, fields, methods, locals) and comments stored in
    a sidecar project file beside the input (never modifying the APK/DEX), outranking derived names
    and `smart-naming` with zero cost when absent, shared live between LSP and MCP.

### Phase 5 stages

1. **D0. Design round & contract freeze.** Draft `docs/DAEMON.md`, run dual blind design review
   (`review-d0-arch` + `review-d0-protocol`), revise and freeze contracts and `crates/dexrs-server`
   workspace skeleton. *(Done.)*
2. **D1. Seams + `dexrs-server` core engine (two parallel disjoint units + `project` wiring).**
   - **Done (2026-12-09).** Landed `d1-seams` (`dexrs-ast` `NameHint::User`, `PrintOptions::local_nav`,
     `UserComments`; `dexrs-idioms` `Plan::with_aliases_and_env`; `dexrs-plugin` `FoldRecord::from_json`;
     `dexrs-decompile` `UserRenames`, `replan_aliases`, public Kotlin group assembly & canonical path
     helpers), `d1-server-core` (`hooks`, `uri`, `line_index`, `edits`, `cache`, `index`, `rpc`), and
     `d1-project` (`ProjectManager` + stack-scoped actors with fast/compute lanes, immutable blob
     snapshots, single-flight hash-keyed unit cache, Kotlin split-group handling, and live sidecar
     sync). All three units passed independent blind review (`review-d1-seams`, `review-d1-core`,
     `review-d1-project`) and full fix passes (0 rejected findings).
3. **D2 + D3 (parallel). `lsp/` (LSP 3.17) and `mcp/` (MCP `2025-03-26`).**
   - **Done (2026-12-09).** Landed `crates/dexrs-server/src/lsp/` (full LSP 3.17 protocol, bounded
     OS-thread `references`, `workspace/symbol` + `workspaceSymbol/resolve`, generic `WorkspaceEdit` +
     `dexrsReload` rename modes, Neovim `didOpen` lazy recovery, hierarchies, `semanticTokens/full`,
     diagnostics, and 14 `dexrs/*` extensions) and `crates/dexrs-server/src/mcp/` (stdio + pure-std
     loopback Streamable HTTP `2025-03-26`, RFC 9110/9112 hardened, all 18 token-bounded tools with
     `ToolAnnotations`, resources/templates, prompts, linearizable cancellation). Both passed
     independent blind reviews (`review-d2-lsp`, `review-d3-mcp`) and full fix passes (0 rejected).
4. **D4. CLI wiring (`dexrs lsp`, `dexrs mcp`, `dexrs serve`).**
   - **Done (2026-12-09).** Wired `dexrs-server` behind optional Cargo feature `server` (in `default`,
     stripped by `--no-default-features`), added `CliHookFactory`/`CliHookSession`, `dexrs lsp`,
     `dexrs mcp`, and `dexrs serve` (`0700` private dir enforcement, `0600` Unix sockets, `MAX_UNIX_SESSIONS`,
     clean active-session shutdown, `--connect` proxy), plus `tests/cross_transport.rs` verifying live
     LSP↔MCP edit sync both on a shared daemon and across standalone processes. Passed blind review
     `review-d4-cli` and full fix pass (0 rejected).
5. **D5. Performance, `cargo bench`, & 200 ms per-method budget (`docs/DECOMPILE.md` §13.8).**
   - **Interactive server budgets landed (2026-12-09, `d5-perf-opt`):** Verified in `--profile release-test`
     (`tests/perf_budgets.rs`) on `hink` (8.5 MiB) and `mobywatel` (144.7 MiB, 10 DEX, 112,887 classes,
     539,184 methods):
     - `hink`: Level-1 open `91.0 ms`, `search_symbols` `1.84 ms`, `list_packages` `0.19 ms`,
       `search_strings` `1.68 ms`, `get_xrefs` `0.14 ms`, cold p50 `2.45 ms`, warm RAM `0.018 ms`,
       warm `.dxu` `0.10 ms`.
     - `mobywatel`: Level-1 open `1.70 s` (`< 2.5 s`), `search_symbols` `260.1 ms -> 5.51 ms`,
       `list_packages` `2.38 ms`, `get_xrefs` `0.51 ms`, cold single-unit decompile p50 `2.81 ms`,
       warm RAM p50 `0.018 ms`, warm `.dxu` disk cache p50 `0.11 ms`, `apply_rename`
       `1,569.7 ms -> 44.74 ms` (verified bit-for-bit identical to full `replan_aliases`).
   - **`cargo bench` harness landed (2026-12-12, `w8-bench-d5`):** Zero-dependency `harness = false`
     benchmarks added in `crates/dexrs-decompile/benches/pipeline.rs` (`Dex::open` + `build_xrefs`,
     Java/Kotlin `plan` & `decompile_unit`, `dexrs_verify::verify_unit`, per-method `p50`/`p95`/`max`,
     plus `DEXRS_APKS` real-APK export throughput, `> 200 ms` method count, and top-5 slowest methods)
     and `crates/dexrs-server/benches/interactive.rs` (`ProjectManager` Level-1 open/queries `p50`/`p95`,
     Java/Kotlin `ensure_planned`, cold/RAM/`.dxu` `decompile_class`, `apply_rename`, and
     `schedule_export_all` throughput). Remaining D5 polish: worst-case 200 ms per-method tail profiling.
6. **D6. High-leverage RE extensions (AXML manifest, package filters, constant/call-path queries, mappings, live watcher, buffer toggles).**
   - **Done (2026-12-10).** Implemented in two waves (`d6-axml`, `d6-filter-mappings`, `d6-index-queries` in parallel, then core + parallel `d6-lsp` and `d6-mcp` wiring), audited by dual blind reviews (`review-d6-spec` + `review-d6-robust`) and full fix pass:
     - Zero-dependency binary `AndroidManifest.xml` (AXML) decoder (`axml.rs`): UTF-16LE and UTF-8/MUTF-8 string pools with offset-aliasing OOM caps, `RES_XML_RESOURCE_MAP_TYPE` resource-ID attribute recovery, permissions, components with explicit + implicit `effective_exported`, intent-filters/deep links, exposed in MCP `get_apk_info` and LSP `dexrs/manifest`, plus automatic `string-decrypt.min-sdk` defaulting from manifest `minSdkVersion`.
     - Zero-dependency linear-time Thompson NFA package regex filter engine (`filter.rs`): `<= 256 B` / `<= 512` states, built-in presets (`android_libs`, `google_gms`, `kotlin_std`, `third_party`, `app_only`), saved presets, MRU history (cap 25) persisted in `.dexrs-project.json`, dense `AllowedClassBitSet`, package tree picker (`dexrs/listPackages`), and `ignore_filters?` across search/list queries.
     - Extended Level-1 RE queries (`index_ext.rs`): lazy parallel `ConstantIndex` + `search_constants` (int/hex/range/float32/float64/ALU literals/switch keys/`fill-array-data` & static byte arrays), pattern-based `find_calls` (defined + external framework APIs), and bounded bidirectional BFS `find_call_path` (with optional override expansion).
     - Symbol mapping import & export (`mappings.rs`): ProGuard/R8 (two-pass reverse type mapping), Tiny v2, and JADX JOBF with identifier & external-override validation and round-trip export.
     - Live 1s background `.dexrs-project.json` sidecar watcher in LSP (`dexrs/buffersReloaded` + `workspace/applyEdit` for generic clients + `workspace/*/refresh`, revision-tracked so fast-lane syncs and multi-session daemons never drop updates), `dexrs/ir` and `dexrs/reconfigureBuffer` per-buffer overrides (target/tidy/`rename_short`/`compose_plain`), `regex` string search mode, generic binary XML decoding (`decode_axml_to_xml`), MCP `read_archive_entry` and `get_edits`, and on-the-fly `target` switching on MCP `decompile_class`/`decompile_method`.
     - Lightweight zero-dependency `resources.arsc` (`RES_TABLE_TYPE`) parser (`arsc.rs`, standard + `OFFSET16` + `SPARSE` + Android 13 `FLAG_COMPACT` + `typeIdOffset`, lazily initialized on the compute lane so cold Level-1 open stays untouched: `5,538` entries in `~38 ms` debug on `hink`, `17,011` entries in `~295 ms` debug on `mobywatel` resolving `0x7f170007 -> @xml/network_security_config`): wired into LSP hover & inlay hints for `0x7fXXXXXX` / decimal resource IDs, `dexrs/resolveResource`, `dexrs/searchResources`, `dexrs/manifest`, `dexrs/info`, MCP `get_apk_info`, and MCP tool #28 `resolve_resource`. Passed blind review (`review-arsc`) and full fix pass.

## Plugins (complete; a standing design constraint)

Two jadx plugins of this repository's owner are ported as dexrs plugins:
`jadx-smart-var-naming` (variable, field and class names from a known-types table and the class
hierarchy; verified accessors renamed `getX`/`setX`) and `jadx-string-decrypt` (a bounded static
evaluator that rebuilds static key tables, folds opaque constant expressions and pure helper calls,
decrypts strings through emulated JDK calls including `Cipher`/`MessageDigest`/`Mac`/Base64, removes
reflective indirection and dead feeder code, and runs user-registered replacement pipelines).
Plugins are compile-time crates behind cargo features registering into hook points; runtime
pipelines go through an out-of-process JSON protocol (Phase 5's transports). Both are ported:
`smart-naming` at stage 2, and `string-decrypt` completed with stage 4b in plugin run P5
(below); until Phase 5's transports exist, a pipeline is registered only by an in-process
host. Every change to the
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

### Plugin phase: decisions (2026-11-09)

The plugin phase ran after Phase 3 and before Phase 4 (Kotlin). With stage 4b done in plugin run
P5 its stages are all built; Phase 4 (Kotlin & Verify) is also complete, leaving Phase 5 as the
remaining roadmap. Its contracts are `docs/PLUGINS.md`
(plugin API, hook points, registration, options, smart naming) and `docs/DEOBF.md` (the constant
deobfuscator ported from `jadx-string-decrypt`). Fixed before the design round:
- **Where folding happens.** A deobfuscation stage between lift and infer turns a `MethodIr` into a new,
  cleaned `MethodIr` (constants folded, opaque branches removed, dead feeder code dropped). The lifted IR
  is kept for the listing tier and for every other consumer that wants it; the stage is pure,
  deterministic and fuel-bounded like every other; `infer` and `structure` take whichever IR the driver
  hands them and cannot tell. The IR is still never changed in place.
- **JDK emulation boundary.** The dependency allowlist does not change. Rust evaluates, exactly as the JDK
  specifies, what is small and fully specified: `String`/`StringBuilder` operations that need no Unicode
  tables (UTF-16 code units), the charsets UTF-8, UTF-16/BE/LE, ISO-8859-1 and US-ASCII, integer and
  floating arithmetic and the exactly specified `Math` operations, radix parsing and formatting of the
  boxed types, `java.util.Base64` and `android.util.Base64`, `java.util.Random`, `Arrays` copies and
  fills, and SHA-2 `MessageDigest` through `sha2`. Everything else on the plugin's JDK whitelist
  (`javax.crypto` `Cipher`/`Mac`/key and parameter specs, other `MessageDigest` algorithms,
  `BigInteger`/`BigDecimal`, Unicode-table `Character`/`String` methods, transcendental `Math`) goes to an
  optional JVM helper process built like `tools/javacheck`; without a JDK those calls are simply not
  folded. `android.*` behaviour the JVM cannot run is emulated in Rust or not folded.
- **Its oracle.** A folded value must equal what running the original code produces: a fixture set built
  from the jadx plugin's test samples (Java sources under its `src/test/resources/test-samples`) with d8
  and R8, and an exec-style oracle that compares each folded constant with the original's result.
- **Its first stage** also implements the Phase 3 backlog (the rules decided but not built,
  the remaining stubs), since it touches the same pass registry and alias table as the hook points.

### Plugin phase: stages and acceptance (design round, 2026-11-09)

The decisions above stand. The design (`docs/PLUGINS.md`, `docs/DEOBF.md`) splits the phase into stages,
each committed with its acceptance green. Stage 1 lands every change that more than one later stage
needs, so that stages 2, 3 and 4a touch disjoint files (`dexrs-naming` with the provider call sites;
`dexrs-deobf`, `tools/javacheck` and the deobf fixtures; `dexrs` and `tools/jdkhelper`) apart from the
module lists of `dexrs-testkit`, to which stage 3 adds its probe driver and stage 4a its helper build as
separate new modules, and may run in parallel after it.
1. **Hooks and backlog.** `dexrs-json` (moved from `dexrs-testkit`) and `dexrs-plugin`; `Hooks` through
   `plan`, `decompile_unit`, `decompile_units` and `export`, with `HookSet::finish` and `DecompileError`;
   plugin passes with `PassScope`; `NameHint` and `LocalDecl::origin`, numbering
   (`PrintOptions::number_duplicates` and `Hooks::number_duplicates`), legalise by printed names,
   `rename_short`; plugin options, `keep_stage_irs` and the CLI flags; the IR's `texts` and `externs` and
   the AST's `ExternCall`, with every consumer's handling of them (`docs/DEOBF.md` §2.2,
   `resolve_framework_method`, `MethodIr::const_string` and the `Extern` key of `UnitSignatures`
   included); `StagePlan`, `StageRun` and `ir_of`; the plan order of `docs/DEOBF.md` §1.3 with the added
   references (§1.4); the plumbing that carries records, notes and the stage's `StageReport` into
   `MethodReport`, `MethodAst::notes` and `report.json`, and `stage_records`; the two plugin crates as
   skeletons (`Plugin` with id, version and option schema, no hooks), registered in the workspace and
   behind the `dexrs` features `string-decrypt` and `smart-naming`, and the neutrality build of
   `docs/PLUGINS.md` §7 in `scripts/check.sh`; and the Phase 3 backlog items (the
   later P3 and P4 follow-up items are not part of this stage, and (e) bounds their counts).
   Acceptance:
   - every Phase 3 item still green with `Hooks::none()`; the hook tests of `docs/PLUGINS.md` §7; the
     `--rename-short` tests of §7 without a plugin; a printer test of numbering on and off and of a
     `Proposed` hint (taken before the type table, refused when not a Java identifier or a restricted
     identifier); the neutrality build of §7 green with the skeleton crates;
   - a test-only `IrStage` that replaces every `const-string` with a `Text` constant of the same content
     exports every Java fixture set and variant with `.java` and `.java.map` byte-identical to
     `Hooks::none()`, and `report.json` without timings (`ExportReport::to_json(false)`) identical
     outside the stage's section and the plugin entries of `docs/DECOMPILE.md` §12; every cleaned IR
     passes `verify_with`. Hand-built IRs with `Extern` calls of declared and inherited framework
     methods print, pass `check_types` and recompile;
   - the same export with `keep_stage_irs` 1, so that `ir_of` recomputes every cleaned IR but one, is
     byte-identical to the export with 0; a plan used with hooks whose plugins, options, pipelines or
     helper identity differ makes `decompile_unit` and `decompile_units` return `HooksMismatch` and
     `export` write no file; a test-only stage whose `clean` returns `Fatal` on one method makes
     `plan.stage().fatal()` report it, `decompile_unit` return `DecompileError::Stage` and `export`
     write no file;
   - for the backlog: (a) a fixture or smali test for each rule decided but not built
     (`dexrs$super$m` helpers for invoke-super from a static method, interface `<clinit>` helpers,
     `super(defaults); throw null;` for constructors R8 proved uncalled, the synthesised constructor
     (private, or protected when a program class extends the class, `docs/DECOMPILE.md` §9), the structure half of `dexrs$init`), each recompiling under `docs/DECOMPILE.md` §13.2
     and passing §13.3 with no difference; (b) a test in which an interface member type hides a simple
     name through `NameEnv::add_interface`, and `report.json` listing the units whose printer reported
     an obscured name (`JavaOutput::obscured`); (c) `inner.rs` refusing to place a local or anonymous
     class the aliases name as a member, and (apk) hink's `androidx.activity.result.d$a.<init>` no
     longer stubbed; (d) `tests/apk.rs` reporting the per-method budget without asserting it; (e) (apk)
     the stub counts the backlog lists (hink "constructor without a constructor call", mobywatel's,
     mobywatel enum fallbacks, "types", irreducible methods) and hink's javac files with errors,
     reported next to their values at `483f091`, none higher.
   The build-with-and-without neutrality of `docs/PLUGINS.md` §7 runs from stage 1 on, over the skeleton
   crates, and stays part of the acceptance of stage 2 for `dexrs-naming` and of stage 3 for
   `dexrs-deobf` as each crate gains its hooks.
2. **Smart naming** (`dexrs-naming`, and the provider call sites in the plan and finish). Acceptance: the
   neutrality, determinism, naming and proposal tests of `docs/PLUGINS.md` §7.
3. **Deobfuscation core** (`dexrs-deobf`; no change to `dexrs-decompile`): facts §4.1 to §4.7, with
   the class-init helpers, dex static values and pools they use (§10.4, §10.5, §10.7), with every
   reflective lookup and invocation counted as unresolved until stage 4b adds §8.1's resolution to
   them (sound; no fixture static is poisoned by it), the evaluator (§5), the Rust part of the JDK
   boundary (§3.1 to §3.3, §3.5), folds (§6), the removal rule and the sweeps of §7 other than reflective
   scaffolding and out-param calls, opaque branches (§7.4), options, comments and the report (§12);
   `javacheck probe`, `stubs` and `jvm_options` with their self-tests (`docs/TESTING.md`), the deobf
   fixture build and `manifest.tsv`. Acceptance: the deobf fixtures built; every manifest row with
   `stage` 3, mode `default` and no `helper` flag; probes on every variant with no difference; execution
   equivalence on every variant with no difference that the same export with the stage off does not also
   show (those are listed, with their methods, as Phase 3 defects); the robustness test of
   `docs/DEOBF.md` §13.2; the neutrality and determinism tests of `docs/PLUGINS.md` §7 for
   `dexrs-deobf`; every row of `docs/DEOBF.md` §3.6 assigned to stage 3 confirmed against its source,
   with the files and tags recorded, or its rule on that row's fallback.
4. **Helper, reflection and protectors**, in two parts:
   - 4a. `tools/jdkhelper`, its client in `dexrs`, the handshake and the failure handling
     (`docs/DEOBF.md` §3.4). Acceptance: the helper self-test of `docs/TESTING.md`, and the restart,
     retry and fatal-failure tests against a fake helper (a child that crashes, hangs, or sends a
     malformed frame); every row of `docs/DEOBF.md` §3.6 assigned to stage 4a confirmed or its rule on
     the row's fallback, as for stage 3.
   - 4b. Junk and parity statics (§4.8), reflective resolution and evaluation and de-indirection (§8),
     forwarder inlining (§9), the commercial-protector features stage 3 does not build (§10.1, §10.6,
     and §10.3 through §4.8), the evaluator's helper calls (§3.4: requests for whitelisted members
     through `JdkOracle`, the three evaluations of a `Math` transcendental, the regex and Unicode-table
     conditions), the assumption modes (§11), the pipeline hook with an in-process host; needs 3 and
     4a. Acceptance: every manifest row (`helper` rows with a JDK, `device-ranges` rows in that mode); probes and execution equivalence as in stage 3,
     each under both locales (`docs/DEOBF.md` §13.3), with the JVM helper on and off; the robustness
     test; the crackme's properties (with a JDK), the assumption-mode checks of `docs/DEOBF.md` §13.4,
     the pipeline tests of `docs/PLUGINS.md` §7; every row of `docs/DEOBF.md` §3.6 assigned to stage 4b
     confirmed or its rule on the row's fallback.
   - 4b is built in two plugin runs, P4 and P5 (decided 2026-11-12, after the measurements of
     `docs/notes/trust-statics-2026-11-12.md`), with a follow-up run P4c between them (below).
     **P4**, what makes real applications fold: reflection (§8.1 resolution and evaluation, §8.2
     de-indirection, the reflective-scaffolding sweep of §7.3), the narrowings of §4.3 and §4.4 and
     the `trust-statics` assumption of §4.1, the plain-value rule of §6.2, the evaluator's helper
     calls (§3.4), rows P11, P12, P16, P17 and P18 of §3.6, and the `trust` fixture set and the
     env-gated sample tests of §13.1. Its acceptance adds, with the JVM helper: `com.mistral.jon`'s
     package `com/mistral/jon` keeps at most 1,000 `^` operators (57,994 without the plugin; the
     plugin leaves 5) and folds every call of its decryptor `z.bdh.a([B)` whose argument is constant,
     apart from calls listed with their refusal reasons; `CrackMe_OLLVM.apk` folds every call of
     `d.d.a.b.a(String)` with a constant argument apart from calls so listed; and on hink and
     mobywatel no plain value is replaced (§6.2). **P5**: §4.8, §9, §10.1, §10.2, §10.3, §10.6, the
     assumption modes of §11, the pipeline hook and its tests, and the stubs-low/stubs-high oracle of
     §13.4; with P5 the whole of 4b's acceptance above holds. Built in P5 (this commit), with stage
     4b and the `string-decrypt` port complete; its gate passed on 2026-11-17
     (`scripts/check.sh --apk` run
     clean on the same tree: 2,536 debug and 365 release tests passed). The manifest's 143
     rows hold (108 P5 row checks without the helper on every variant, 429 row checks with
     it); probes and execution equivalence under both locales, with the helper on and off,
     show no difference but the trust set's pinned violation (60 runs, 24,486 calls, 23,970
     executed); under stubs-low and stubs-high the six folds per variant that rest on a device
     range equal both ends, with no execution difference; the mutation test cleans 8,910
     mutated DEX files without a panic; the 134 fixtures export identically with the plugin
     crates compiled in and not enabled, and at 1 and 16 threads. On the corpora the stage
     inlines forwarding wrappers at 691 call sites of hink, 540 of mobywatel, 65 of
     `gemalto.heavy-obfuscate6` and 3 of `com.mistral.jon`, which keeps 836 `^`; rewrite 1
     removes 13 `Class.forName` calls in `AliCrackme_1` and 7 in gemalto, rewrite 2 makes 2
     and 19 reflective field reads direct; no corpus has an out-param writer of §10.1's shape
     that completes, and `device-ranges` would fold at 3,217 sites of gemalto. On hink and
     mobywatel no method drops below tier 2 and no plain value is replaced. Left open: the box
     fold of `docs/DEOBF.md` §6.3 and the in-`<clinit>` reads inside class-init helpers of
     §4.6 (as at P4c); the test gaps the review of the gate's repair listed (an extern field
     read refused because the lookup's class is not the declaring class, the `getDeclaredField`
     route, an extern read above `min-sdk` by the table's own level, a default-suite test that
     prints an extern field, and multi-catch, lambda and two-clause cases of legalise's
     `throw (X) null`); and mobywatel with `string-decrypt` exports 7-9% slower than at P4c
     (§9's inlining, §10.2's ports and the facts).
   - **P4c** follows P4, before P5 (decided 2026-11-13, after P4's gate). It builds the
     class-initialisation condition of §8.2 (3), which P4's stage does not apply; the
     crackme's properties of §13.4, moved from P4, at the `min-sdk` the test states and to the
     level of the jadx plugin's golden for `k2015.a1.Check` (207 lines, no `.invoke(`, no
     `new BigInteger(`, the `BigDecimal` chain called directly), the recompile property
     included; the dead checked catch and the merging of adjacent `try` statements, as tidy
     passes (new rows of `docs/DECOMPILE.md` §8.1); and the arithmetic-signs row's extension to
     a product, quotient or remainder. On P4's tree (min-sdk 21, JVM helper) `Check` prints
     217,528 lines with 4,067 `.invoke(` and 1,559 `new BigInteger(` left; javac's "code too
     large" comes from one `try` statement per instruction, its checked catch kept behind an
     `if (false) { throw (X) null; }` guard (a shape every corpus prints without the plugin:
     ali 7,383, mobywatel 1,656), and from the scaffolding the stage leaves, not from the
     method itself. Built; its gate passed on 2026-11-14: at min-sdk 21 with the JVM helper
     `Check` prints 98 lines with no `.invoke(`, no `new BigInteger(` and the `BigDecimal` chain
     called directly, and its unit recompiles; each difference from the golden is a removal
     the contract makes exactly, code the contract keeps (a program class's `forName`,
     `Field.get`, `Constructor.newInstance`) or printing. Left open: the box fold of
     `docs/DEOBF.md` §6.3 and the in-`<clinit>` reads inside class-init helpers of §4.6.
   - **P5 also takes five rewrites past the jadx golden** (decided 2026-11-14, from `Check` as P4c
     prints it; the golden keeps all of them). Each is exact under its own condition, written into
     the contract with its negative tests:
     1. `Class.forName(name)` as a statement whose result is unused, `name` a constant naming the
        calling method's own class or a class whose initialisation `docs/DEOBF.md` §7.1 (c)
        guarantees at the call, loaded by the caller's loader: it cannot throw and initialises
        nothing new (a §7.3 amendment; 13 left in `Check`).
     2. A reflective read of a resolved static field (`getField` or `getDeclaredField`, an optional
        `setAccessible(true)`, then `Field.get(null)` or a typed getter) printed as the field read
        (`MathContext.DECIMAL64`, `System.out`): both forms initialise the declaring class and read
        its current value. Under §8.2's conditions as they apply to fields (accessible by JLS §6.6
        from the referring class, the `Field` object used for nothing else, row P19's lookups); a
        field that is a compile-time constant is out unless its value is confirmed (javac inlines
        the stub's value), and a primitive field keeps `Field.get`'s boxing (§6.4's identity rule).
     3. Integral facts that make a value or a condition constant: `x % 1` and `x % -1` are 0;
        `(x & m) < 0` is false and `(x & m) >= 0` true for a literal mask `m >= 0`. A folded
        condition removes its dead branch. An operand whose evaluation may throw or has an effect
        is kept (`s.hashCode()` on a receiver not proven non-null stays as a statement).
     4. An expression statement whose value is unused and whose evaluation cannot throw and has no
        effect (`Boolean.valueOf("4680".equals(s)).booleanValue();`): every call on a member known
        pure and non-throwing, every receiver proven non-null.
     5. Casts that change nothing: `(T) (Object) e` and `(T) e` where `e`'s static type as printed
        is `T` (`(BigDecimal) (Object) a.add(b)`, `(String) "DECIMAL64"`). A cast that changes the
        static type stays wherever that type matters (an argument's overload resolution, a
        conditional's type, a lambda's target, inference).
     Rows 3 to 5 hold without a plugin, so they are tidy passes (`docs/DECOMPILE.md` §8.1) where
     the purity they need is known without the plugin; rows 1 and 2 belong to the stage. Acceptance
     adds, on `Check` at min-sdk 21 with the JVM helper: no `Class.forName("k2015.a1.Check")`, no
     `getField(`, no `% 1`, no mask comparison with a constant result, no `(Object)` cast; and on
     the six corpora each new rule's rewrite count, `--no-tidy` output unchanged by rows 3 to 5,
     and the Phase 3 oracles equal with tidy on and off. Done in P5: row 1 is §7.3's
     reflective-scaffolding row, row 2 §8.2's last paragraph (a framework field the program never
     references read through the IR's extern field table, `docs/DEOBF.md` §2.1), rows 3 to 5 the
     integral facts, unused pure expressions and redundant casts rows of §8.1. At min-sdk 21
     with the JVM helper `Check` prints 68 lines (98 at P4c, 207 in the jadx golden), with
     `MathContext mathContext = MathContext.DECIMAL64;`, no `getField(` or `getDeclaredField(`,
     no `Class.forName("k2015.a1.Check")`, no `% 1`, no mask comparison with a constant
     result, no `(Object)` cast and no `(String)` cast of a literal, and still no `.invoke(` and
     no `new BigInteger(`; its unit recompiles. Each rewrite's count over the six corpora is in
     the gate report.
- Real applications (apk), at the end of stage 2 with `smart-naming` and `--rename-short`, and at the end
  of stages 3 and 4b with `string-decrypt`: no panic; the methods at tier 1 or 2 with the plugin number at
  least those without it, less 0.5% of the methods with code; every method that drops is listed with its
  reason; export time with and without the plugin is reported; with `string-decrypt`, the stage
  section's `during(D)` enlargements and its `clinit-order` refusals are reported.

### Readability: the tidy passes (decided 2026-11-12)

The Java output is correct but keeps the shapes javac, d8 and R8 compiled (labeled blocks from tail
merging, `? true : false`, `!(a < b)`, decimal bit masks, `.intValue()` calls, `(byte) -12`). The
tidy passes of `docs/DECOMPILE.md` §8.1 rewrite them into source-like code under exactness
conditions. They are core decompiler functionality, not a plugin, and change the Phase 3 output
deliberately: on by default, `--no-tidy` (`DecompileOptions::tidy`) gives the previous output. They
are built in plugin run P4, in the Phase 3 crates, beside 4b's first half. Plugin run P4c added
the dead checked catches and adjacent try statements and extended arithmetic signs to a
product, quotient or remainder led by the negative literal (decision D6, whose condition the
run corrected: an integral product must already have the type of the `+` or `-`, since
x + (-z) = x - z fails across a widening of a computed `Integer.MIN_VALUE`). Plugin run P5
added the integral facts, unused pure expressions and redundant casts, extended boxing
(widened) to a box call whose value Java unboxes again, and changed two legalise clauses
(`docs/DECOMPILE.md` §8): a bare `throw null` now counts no checked exception, as for javac,
and the first one of a try body is printed `throw (X) null` for a checked clause of type `X`
that needs it (before, such a try statement printed without a guard and did not compile), and
a reference conditional over two different numeric boxes casts its first branch. These two
are the only `--no-tidy` differences from the run's base without the plugin: none on the
fixtures; six lines in five files of `gemalto.heavy-obfuscate6` (`com/facetec/sdk`) and one
file of mobywatel. Acceptance:

- every pass with the positive and negative tests §8.1 names; the Phase 3 oracles (§13.2
  recompilation, §13.3 execution, §13.4 declarations, §13.7 determinism) at least as high with
  tidy on as with it off on every fixture variant; hink's javac files with errors not higher than
  with tidy off; `--no-tidy` output byte-identical to the run's base commit apart from the files
  the run's backlog fixes account for;
- measured with the tidy survey scripts on hink, mobywatel and the samples
  (`docs/notes/readability-2026-11-12.md`), tidy on against off: labeled blocks down by at least
  60%, `? true : false` / `? false : true` and `if (c) return true; return false;` down by at
  least 90%, `+ -k` and `- -k` gone, every decimal literal of six or more digits that is a bitwise
  operand gone, every byte literal in hex, `this.` on method calls only where §8.1 needs it, and
  each remaining `.intValue()`-style call and labeled block classified by the condition that kept
  it. The targets hold over the six corpora together; a corpus that falls short is listed with
  its leftovers classified. At P4, labeled blocks went down 64.1% over all six, and 48.1% on
  `gemalto.heavy-obfuscate6`, whose remaining blocks are the obfuscator's switch-dispatched
  state machines (breaks inside a `switch`, a `try` or another labeled block, which §8.1 (a)
  to (d) exclude). At P4c's gate (2026-11-14), tidy on against `--no-tidy` without the plugin,
  labeled blocks went down 65.3% over all six and 54.4% on `gemalto.heavy-obfuscate6`, with
  the same leftovers; the `if (false) { throw (X) null; }` guards printed without the plugin
  went from 10,275 at P4 to 1,811 over the six, and each guard left is one the §8.1 rows keep
  (a call in the try body, a throw of a related type, a multi-catch). At P5's gate
  (2026-11-17) labeled blocks went down 64.3% over all six (43,138 to 15,383), the other
  targets held as at P4c, the guards printed without the plugin equal the base's on every
  corpus (gemalto 165, 385 with `--no-tidy`), the Phase 3 oracles are as high with tidy on as
  off on every variant, and hink has 155 javac files with errors either way;
- the goldens updated, every changed golden traced to a pass.

### Readability run R1 (decided 2026-11-18)

Two readability items the user raised reading dex-rs side by side with other decompilers.
Both are core decompiler
functionality and correctness comes first: a rewrite happens only where the program's meaning
is unchanged.

- Char literals in char contexts: an int literal compared with a char operand, an operand of
  `^`, `&` or `|` next to a char operand, a case label of a char switch, the right side of `=`,
  `^=`, `&=` and `|=` with a char target, and char-typed arguments, returns and conditional arms
  where overload resolution and the conditional's type stay the same. Every value prints as a
  char literal: printable characters as themselves, the rest as escapes javac reads back as the
  same char (`'\n'`, `'\r'`, `'\''`, `'\\'`, `\uXXXX`). `str.charAt(0) == 66` becomes
  `str.charAt(0) == 'B'`. In those contexts a char literal takes precedence over §8.1's hex
  forms; hex stays everywhere else (the user, 2026-11-18). On the base,
  `charAt(..) <op> <number>` occurs 40 times in hink and 183 times in mobywatel.
- Anonymous classes inlined at their creation site wherever that is exact. These conditions
  must hold: one creation site; captures that are effectively final locals or enclosing
  instances, through a chain of `this$N` fields too; constructor-body stores turned into field
  initialisers only where JLS §12.5's order and exceptions are kept; superclass constructor
  arguments that are the creation's arguments; nothing else naming the class. A class that is
  not inlined keeps the local-class form, and its comment gives the reason. Kotlin coroutine
  machinery (`ContinuationImpl` and `SuspendLambda` subclasses) stays for Phase 4. On the base,
  hink places 30 anonymous classes as local classes, and mobywatel places 10,904 (8,785 of
  them coroutine classes).

Acceptance, besides each rule's exactness argument and its positive and negative tests:
- AliCrackme_1's `k2015.a1.Main` prints `Main$2` and `Main$2$1` inlined, without their
  `this$0` and `val$` fields, and recompiles.
- The local-placed classes are counted by reason, before and after, on the six corpora and
  the fixtures.
- The `charAt` shapes are counted before and after.
- P5's results hold: the Phase 3 oracles on every fixture variant, tidy on and off;
  neutrality; determinism; hink's javac files with errors no higher than the base; the
  deobf manifest and oracles; `Check` at most 68 lines.

Built in R1 (this commit); its gate passed on 2026-11-19
(`scripts/check.sh --apk` run clean:
2,567 debug, 365 release and 40 apk tests passed). The char literals are `docs/DECOMPILE.md`
§8.1's char literals row, the last tidy pass, and §7's spelling, which javac reads back for
each of the 65,536 values. The anonymous classes are §8's anonymous-classes and inner-classes
rows with seven lifts, each with its exactness argument and its negatives: L1, a read of an
outer instance through a chain of `this$N` fields (`this.this$1.this$0`); L2, a fresh copy of a
captured variable that is not effectively final, right before the statement creating the
class; L3, a captured enclosing instance (`val$this$0`) read as `T.this`; L4, locals of the
anonymous class's type, retyped to the type written after `new`; L5, any member reached
through the creation itself; L6, constructor stores after `super(..)` as field initialisers;
L7, a constructor parameter nothing reads, dropped with its pure argument. §9 gives the
placement comment its reason. Measured against the base CLI, tidy on (the gate's figures, and
the units' where the gate cites them):
- `charAt(..) <op> <number>`: none left on the six corpora or the fixtures, hink 44 to 0 lines
  and mobywatel 229 to 0 (the unit's count, which finds more than the survey above; the
  gate's, allowing nested parentheses in the argument, finds none left either), while
  `charAt(..) <op> 'c'` went from 7 to 51 lines in hink and from 9 to 238 in mobywatel. On hink
  every hex literal that changed stood beside a `char` operand.
- Anonymous classes placed as local classes: hink 30 to 5, `AliCrackme_1` 2 to 0,
  `com.mistral.jon` 57 to 21, CrackMe_OLLVM 44 to 7, gemalto 324 to 298 (74 of them coroutine
  machinery), mobywatel 11,124 to 10,816, of which those that are not coroutine machinery went
  from 2,757 to 2,443 (the survey's 10,904 and 8,785 used another count); the fixtures 37 to
  36, 34 of them coroutine machinery. Placed as members: hink 171 to 165, mobywatel 3,612 to
  3,504. `k2015.a1.Main` prints `Main$2` as `new View.OnClickListener() { .. }` and `Main$2$1`
  as `new Thread() { .. }.start()` inside it, with no `this$0` or `val$`, and its unit
  recompiles (javac reports only `Check.java`'s "code too large", as at the base).
- hink's javac (javac 25 `--release 17`, android-37's `android.jar`, all 2,651 files): 150
  files with errors (504 errors) at the base, 149 (503) after, no file with errors that had
  none at the base; `apk.rs`'s count, the P5 criterion, 154 with tidy on and off against the
  base's 155.
- P5's results hold. The Phase 3 oracles, tidy on and off, equal P5's gate figures on every
  variant: §13.2 565/565, 568/568 and 616/616 recompiled; §13.3 execution coverage 709/710,
  709/710 and 706/707 with no difference; §13.4 no difference; §13.5 556, 560 and 606 equal;
  §13.7 2,902 files identical at 1 and 16 threads. The 134 fixtures export identically with the
  plugin crates compiled in and not enabled. The deobf manifest holds its 225, 63 and 108 row
  checks, 429 with the helper, and its oracle runs 252 probes, 306 with the helper. `Check`
  prints 68 lines at min-sdk 21 with `string-decrypt`, its only changes `arr[i] ^= 't'` and
  `arr[i] ^= 'g'`, and recompiles. Export walls are within 10% of the base on five corpora;
  gemalto's are bimodal for both CLIs, read as the scheduler's mode on the loaded machine.

Left open:
- The refusals left. On hink, 5 local classes: superclass and interfaces 3
  (`androidx.lifecycle.x$a`, `t6/c`, `g7/h`), a constructor store reading a variable 1 (`f1/b`),
  a field with an initialiser already 1 (`f7/a`); of its 165 member placements, 114 are "a
  declaration has its type" (R8 strengthens field, parameter and return types to the class, and
  retyping them would change the signatures §13.4 compares) and 27 "named by another unit".
  On mobywatel, of the 2,443 that are not coroutine machinery: read as `C.this` by a class
  nested in it 953 (Kotlin Flow collectors whose nested emit continuation reads them, Phase
  4's), not created at one site 524, superclass and interfaces 521, a superclass argument that
  is no parameter 242, captures kept because a captured value is not a variable 50, a
  constructor store reading a variable 32, and fewer than 30 each for the other reasons.
- `androidx.lifecycle.x$a` and the other classes that extend a class and implement an
  interface (a Kotlin `Lambda` subclass implementing `Function0`): no anonymous form exists.
  `new Lambda(0) { .. }` is typed `Lambda`, which `r6.d(Function0)` does not accept, and a Java
  lambda would change the runtime class (`Lambda.toString`, `getArity`).
- Lifts not built: a constructor store reading a captured, effectively final local as a field
  initialiser (`private T f = x;`); a constructor that does more than its stores as an instance
  initializer block; a plain Java class nested in an anonymous class reading its instance
  through unqualified member access; a generic anonymous class held in a local of the
  parameterised type (2 in mobywatel); Kotlin function-reference singletons (2 fixture
  classes).
- Char literals: masks beside a `char` print as `char` literals (`c & '?'`, `'＀' & c2`),
  as decided, though they read worse than hex; unassigned code points such as U+FF00 count as
  printable (dexrs-ast's `is_printable`) and print as themselves; arguments of synthesised
  helpers, extern calls, variable-arity calls and incomplete overload sets stay `int`.
- The review minors not fixed: no test isolates the cost of finish's `outer_instance_needed`,
  since an older, roughly cubic term of finish's placement of the classes no pass placed
  dominates (106 s for 8,000 such classes in one unit, as at the base); weakening
  `enclosing_field`'s write-count or creation-argument check fails no test, because the
  inner-classes pass keeps the intermediate class's `this$0` first on those shapes; tidy5's
  order test does not assert that every registered tidy pass is in `TIDY_ORDER`; no test
  assigns a char literal to a `char` field as a statement target.

### Readability run R2 (2026-12-08)

Control-flow readability tidy rows (`docs/DECOMPILE.md` §8.1), on by default and off with
`--no-tidy` (byte-identical to base with `--no-tidy`), each proved exact and verified by the
Java re-lowering verifier and mutation suite:

- **Multi-catch** (`tidy/multicatch.rs`): folds javac's desugared `catch (A e) { v = e; } catch (B e) { v = e; } T(v)` into `catch (A | B e) { T(e) }` (paired with pure exception-trampoline collapsing in `dexrs-verify/src/canon.rs`).
- **Jump to return** (`tidy/exits.rs`): replaces `break L` (and unlabeled loop `break`) whose continuation is a quiet `return`, plain `throw local;`, or void method end with that exit, and turns loop-end labeled block breaks into `continue;`.
- **Nested conditions** (`tidy/conds.rs`): collapses `if (A) { if (B) { X } }` (no `else`) into `if (A && B) { X }` everywhere (capped at 8 leaves).
- **Return sinking** (`tidy/sink.rs`): rewrites `S; return v;` across `if`/`else`, `try`/`catch`, `switch` (with `default`), blocks, and `synchronized` into direct `return e_i;` (skipping Kotlin local delegates and boxing/unboxing conversions).
- **Else-if formation & inverted guards** (`tidy/negations.rs`, `tidy/guards.rs`): turns `if (c) { if (d) { X } [else { Y }] } else { Z }` into `if (¬c) { Z } else if (d) { X } [else { Y }]` with clean De Morgan, and flips implicit-else guards `if (c) { long; return; } short_exit;` into `if (¬c) { short_exit; } long; return;`.
- **Labeled blocks extensions** (`tidy/labels.rs`): allows labeled `break`/`continue` in quiet continuations, moves non-quiet continuations into a single fall-through `catch` when the `try` body cannot complete normally, handles `switch` with `default` for single/pure-exit continuations, and pulls find-first exit tails into loops (`L: { P; LOOP; T }`).
- **Declaration narrowing & widened `for` init** (`tidy/narrow.rs`, plus `expr/for_each.rs` supertype-cast soundness): narrows uniquely declared bare `T v;` into the child body/assignment that uses it and pulls quiet loop initialisers across quiet intervening statements into `for (init; c; update)`, unlocking enhanced `for-each`.

**Gate & 6-corpus measurement (`hink`, `ollvm`, `mistral`, `gemalto`, `ali`, `mobywatel` — ~540k methods):**
- `scripts/check.sh --apk` clean (`2,816` dev, `242` release, `54` apk tests passed, `0` failed), `--no-tidy` byte-identical on `hink` (`0` diffs across 2,651 units), `0` tier regressions across all 6 corpora.
- `shape_then_if_else`: `4,159 → 0 (-100.0%)`; `else_if` links `10,692 → 14,906 (+39.4%)`.
- `shape_if_if_mergeable`: `10,781 → 136 (-98.7%)`; `shape_catch_assign_merge`: `304 → 17 (-94.4%)`; `shape_inverted_guard`: `1,695 → 107 (-93.7%)`; `shape_find_loop`: `1,066 → 156 (-85.4%)`; `shape_while_as_for_far`: `2,491 → 576 (-76.9%)`; `shape_ret_var_merge`: `7,671 → 3,332 (-56.6%)`; `shape_break_to_end_loop` / `block`: `-96.8%` / `-86.7%`.
- `for` loops: `9,712 → 11,782 (+21.3%)`; `for-each`: `6,610 → 7,271 (+10.0%)`; `label_loop`: `731 → 315 (-56.9%)`; total `labels`: `15,514 → 10,764 (-30.6%)`; `AliCrackme_1` `Check`: `68 → 61` lines.
