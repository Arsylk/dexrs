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

The plugin phase runs after Phase 3 and before Phase 4 (Kotlin). With stage 4b done in plugin run
P5 its stages are all built, and Phase 4 (Kotlin) is next. Its contracts are `docs/PLUGINS.md`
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
- **Its first stage** also implements `.orchestration/phase3/backlog.md` (the rules decided but not built,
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
   `docs/PLUGINS.md` §7 in `scripts/check.sh`; and `.orchestration/phase3/backlog.md` (its own items; the
   P3 and P4 items of `.orchestration/phase3/reports/assess-3.json`, which the backlog names as the work
   after it, are not part of this stage, and (e) bounds their counts).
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
     (`.orchestration/plugins/reports/P5/stagegate-P5-2.json`, on `scripts/check.sh --apk` run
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
     method itself. Built; its gate passed on 2026-11-14
     (`.orchestration/plugins/reports/P4c/stagegate-P4c-1.json`): at min-sdk 21 with the JVM helper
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
- measured with `.orchestration/plugins/tidy-survey` on hink, mobywatel and the samples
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

Two readability items the user raised reading dex-rs side by side with other decompilers
(decisions in `.orchestration/plugins/decisions-R1.md`). Both are core decompiler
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
