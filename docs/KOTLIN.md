# Kotlin output

This is the contract for Phase 4's Kotlin output: which classes print as Kotlin, how Kotlin
facts enter the pipeline, the recovery passes of `dexrs-kotlin`, the Kotlin printer, the
fallback tiers, the plugins under the Kotlin target, and the oracles. The re-lowering verifier
has its own contract, `docs/VERIFY.md`. Read `docs/DECOMPILE.md` first: Kotlin output reuses
its plan, pipeline, passes, finish and fallback, and changes only what this document names.
`docs/TYPES.md`, `docs/STRUCTURE.md`, `docs/PLUGINS.md` and `docs/DEOBF.md` §1 hold.

The measurements behind the order and the acceptance numbers are in
`docs/notes/kotlin-survey-2026-11-18.md` (cited as "survey §n"); what kotlinc, d8 and R8 emit
per construct, and the jadx linearizer, are in `docs/notes/kotlin-prior-art-2026-11-18.md`
(cited as "prior art §n"). The rules below were written against kotlinc 2.4.21, d8 9.2.4 and
R8 9.5.28, the versions that build the fixture corpus. Every corpus fact listed in §9 has
been settled against the Phase 4 fixtures.

Three rules hold throughout, as they do for Java:

- **Exact or untouched.** A pass rewrites only where its condition proves the rewrite exact;
  otherwise the code stays as it is. Exact means what `docs/DECOMPILE.md` §8.1 says for the
  tidy passes, and in addition, for a rewrite that removes code kotlinc generates, that
  re-lowering the printed construct regenerates the removed code (`docs/VERIFY.md` §2). The
  one exception is the Compose elision of §4.4, which is the default (§11, D5): it cannot be
  exact against re-lowering, so every method it changes carries a marker comment and is
  verified by canonicalisation only (`docs/VERIFY.md` §6.3).
- **Java output does not change.** With `--target java` (the default) and the verifier at its
  Java default (`off`, §11 D8), every file and `report.json` (without timings) is
  byte-identical to the output before Phase 4, on every fixture variant and on the real
  applications, unless a stage of `docs/ROADMAP.md` names a Java-target rule. None does.
  Every Kotlin pass, legalise row and printer rule below runs only under `--target kotlin`.
  A Java unit under `--target kotlin` prints exactly as under `--target java`: the verifier's
  default is taken per unit by its language (`docs/VERIFY.md` §7), so `Enforce` applies to
  Kotlin units only unless `--verify` says otherwise.
- **Recognised by structure.** R8 renames the Kotlin runtime, merges it into other classes,
  inlines its small methods and strips metadata (survey §3.1). A pattern keys on flags, shapes,
  constant strings that survive renaming, and metadata. A name that R8 can rename is a hint
  at most; the names kotlinc or the JVM fixes for a construct (`<init>`, `<clinit>`,
  `values`, `$values`, `$ENTRIES`) may be part of a pattern together with its flags, as in
  `docs/DECOMPILE.md` §8.

## 1. Output target and selection

### 1.1 Targets

`DecompileOptions::target: OutputTarget` (`Java`, the default, or `Kotlin`; the enum is
`dexrs_structure::OutputTarget`, which exists already). CLI: `decompile` and `export` take
`--target java|kotlin`. The target is part of the plan's inputs, of every cache key
(`docs/ARCHITECTURE.md` §4.10, which already names it; the cache lands in Phase 5, so this is
a contract for it) and, under `--target kotlin`, of `report.json` (§6.2). The plan, the
passes and finish read it; `dexrs-decompile` maps it to `dexrs_idioms::IdiomTarget` for the
pass lists (§3.2). The structurer structures both targets alike (Kotlin's extra expression
forms are made by passes, §4.14), so `dexrs-structure` does not change; the driver passes it
the real target, which it stores and reads nowhere. Units are the same for both targets
(`docs/DECOMPILE.md` §2).

### 1.2 Which units print as Kotlin

The language is chosen per unit (`docs/DECOMPILE.md` §2: a top-level class and everything
printed inside it), because a Kotlin file cannot nest a Java class and the binary names of
nested classes must survive. Under `--target kotlin` the plan marks a unit **Kotlin** when its
top-level class is a *Kotlin class*:

- it carries a `kotlin.Metadata` annotation (by descriptor `Lkotlin/Metadata;`, which R8
  keeps when it keeps the metadata, `prior art` §16) that `dexrs_kotlin::read_metadata`
  decodes without error, with kind 1 (class), 2 (file facade), 3 (synthetic class), 4
  (multi-file facade) or 5 (multi-file part); and
- its metadata version is one the decoder reads (survey §2: 1.4 to 2.4 occur).

Every other unit is **Java** and prints exactly as under `--target java`, with the names of
the Kotlin-target alias table (§5.1). A unit whose top-level class has no metadata prints as
Java even when its code is plainly kotlinc's (hink: no class has metadata, survey §3.1, so all
of hink prints as Java). The user decided that such code never prints as Kotlin in Phase 4
(§11, D2); the contract keeps room for a second gate (`KotlinPlan::is_kotlin_unit` is the
only place that decides).

A Kotlin unit's other classes print as Kotlin too. A nested class with metadata prints from
its metadata. A nested class without metadata (a d8 or R8 synthetic class, a class whose
metadata R8 stripped) is either folded by a pass (lambdas, `$WhenMappings`, continuations,
`DefaultImpls`) or printed from its JVM declarations when it has a *JVM-faithful Kotlin form*
(§5.2): a Kotlin declaration whose lowering by kotlinc has the same JVM declarations (class
flags, supertypes, fields, methods with their names, descriptors and flags), allowing for
the members the Kotlin form adds that §5.2 lists. A nested class with neither makes the
whole unit fall back to Java (§6.2, reason `kotlin: java fallback: no Kotlin form: <class>: <what>`).

A unit that begins as Kotlin can end as Java: §6.2 lists the unit-level fallbacks. Once a
unit is Java it is printed by the Java pipeline from the start (plan decisions included), so
its text is the text `--target java` prints for it, with the names of the Kotlin-target alias
table (§5.1).

Unit languages, the Java fallbacks of §6.2 included, are plan facts, decided before any unit
is printed. `dexrs_kotlin::languages` (§2.1) runs the tests of §6.2 on every Kotlin unit,
among them the coroutine step of §3.1 on every machine the unit holds, `compose::plan_check`
(§6.2) on every composable it declares or calls, `compose::holder_plan_check` (§6.2) on every
singleton holder it holds or names, and `objects::clinit_plan_check` (§6.2) on every
class of the unit, each a pure function of IR and plan facts that the unit's own pipeline
relies on later under the same budget, so the unit's run gives the same answer. It then repeats until no unit changes:
a unit that would fall back because another unit prints as Java (a suspend call whose callee
is in a Java unit fails (E6) of §4.2; a composable call whose callee is in a Java unit fails
§4.4's composable-call row; a singleton holder's getter called from a Java unit fails §4.4's
holder row for the holder's unit and every unit naming it) falls back too. Units only move from Kotlin to Java, so the
repetition ends. The coroutine checks read languages only through (E6), and in round 0 every
unit whose language they read (through `access$` forwarders and bridges, `$default` stubs,
multi-file parts, renamed `$suspendImpl`, inherited resolution, and suspend-lambda and merged
`invokeSuspend` bodies) other than the checked unit is recorded as one of its *suspend deps*;
when any suspend dep turns Java the unit falls back (`coroutine: callee in Java unit`). So the
checks hold under the final languages, and no Kotlin unit prints an uninverted machine (§11,
D3). These are the only suspend-call tests: `coroutines::plan_check`,
`coroutines::suspend_fns_plan_check` (§6.2) and round 0's suspend deps decide (E6) for every
unit. K1's separate bytecode pre-pass over suspend calls in `plan/languages.rs` was redundant
with them and was removed in the fallback-reduction stage (Wave 3). `KotlinPlan::is_kotlin_unit` answers the final language, and a row whose
condition names another unit's language reads that answer (the `$default` call row of §4.5,
§4.10's `X.m()`, §4.9's property syntax on another unit's property): when the other unit is
Java, the row does not fire and the code prints in its JVM form, which is legal Kotlin.

### 1.3 Files

`export` writes one `.kt` file per Kotlin *file group* and one `.java` file per Java unit,
each under its package path, with a `.kt.map` or `.java.map` beside it.

- **Groups.** Kotlin units of one package whose classes all carry the same `SourceFile`
  attribute ending in `.kt`, other than the placeholder `SourceFile` that R8 writes, form one
  group and print into one file of that name. This is how kotlinc received them, and it keeps
  file-private top-level declarations (`private fun` in a facade) reachable from the classes
  that call them. Every other Kotlin unit is its own group. A group's file is the
  concatenation of its units' texts in `ClassId` order under one package header and one
  import list, the union of theirs; when two units import different types under one simple
  name, or a unit's text needs the qualified form of a name another unit imports, the group
  is split into one file per unit (decided from each unit's `KotlinOutput::imports` and
  `qualified`, §5). The units are still decompiled independently and cached per unit; only
  `export` assembles groups, offsetting each unit's source map, which is relative to its
  `body`, into the group's `.kt.map`.
- **Names.** A group's file is named after its `SourceFile`. A lone unit's file is named
  after its top-level class's simple name, or, for a facade, after the facade's printed
  name with a trailing `Kt` removed. Name clashes resolve as `docs/DECOMPILE.md` §12 does
  (`<stem>$unit<N>.kt`).
- **File facades (k = 2).** The facade class prints as the file's top-level functions,
  properties and type aliases (from `KmPackage`), not as a class. The file gets
  `@file:JvmName("<printed name>")` unless the facade's binary simple name is the file
  name's stem followed by `Kt`, which is kotlinc's default. A group holds at most one facade;
  a facade that would join a group with another facade is its own group.
- **Multi-file classes (k = 4, k = 5).** Each part (k = 5) prints as one file holding its
  top-level declarations with `@file:JvmName("<facade>")` and `@file:JvmMultifileClass`, where
  `<facade>` is the facade's printed simple name, or, when the program does not hold it, the
  one the part's metadata names (`KotlinHeader::extra_string`, the `xs` element; R8 renames the
  facade and leaves the old name there, so a part is also found through the facade that lists
  it, `MetadataIndex::facade_of_part`). A call that names a function through a facade which
  only inherits it (`-Xmultifile-parts-inherit`, the standard library) has the part's
  declaration, and calls through a facade print as calls of the top-level function. The facade class (k = 4), whose methods only
  forward to the parts, is hidden when every method of it is such a forwarder (one static
  call of the part method with the same name and descriptor, parameters in order, and a
  return of its result); otherwise the facade unit prints as Java and its parts as Kotlin. The
  parts of one facade must lie in one package; when they do not, the facade and its parts
  print as Java.
- **Synthetic classes (k = 3).** A k = 3 class joins a unit as any synthetic class does
  (`docs/DECOMPILE.md` §2, rule (2)). One that is its own unit prints, when no pass folds it,
  as a plain Kotlin class from its JVM declarations (§5.2), or the unit falls back to Java.

### 1.4 Mixed programs

An application may mix Kotlin units, Java units and units whose Kotlin form failed. All of
them come from one plan with one alias table, so every member has one printed name in both
languages (§5.1). The recompile oracle compiles a variant's Kotlin and Java files together,
kotlinc first with the Java files as sources it reads but does not compile, then javac with
kotlinc's output on its class path (§10.2), which is how Gradle builds a mixed module.

## 2. Kotlin facts

### 2.1 The Kotlin plan

The Kotlin plan runs in `plan()` when the target is Kotlin, in two calls, under its own
budget (`Budgets::kotlin_plan`). `KotlinBudgets::plan` below is `Budgets::kotlin_plan` and
`KotlinBudgets::method` is `Budgets::kotlin`. The plan's fuel is charged per unit in `UnitId`
order, as `docs/DEOBF.md` §1.5 charges the stage, so the result does not depend on the number
of threads. A unit whose checks the exhausted plan budget cannot finish is Java, reason
`kotlin: java fallback: budget`.

- `dexrs_kotlin::plan(program, &KotlinOptions, lift_other, fuel) -> KotlinProgram`, after
  steps 1 to 4 of `docs/DEOBF.md` §1.3 (so recognisers read `ir_of` through `lift_other`, and
  the references the IR stage added are in `DeclRefs`) and before step 5. `KotlinOptions {
  compose_plain, libraries, budgets: KotlinBudgets { plan, method } }` is a `dexrs-kotlin`
  value that `dexrs-decompile` builds from `DecompileOptions` (which `dexrs-kotlin`, being
  below it, cannot name). It computes the metadata index, the runtime map and the
  program-wide pass facts below;
- `dexrs_kotlin::languages(&KotlinProgram, units, lift_other, fuel)`, after step 5 has formed
  the units (units do not depend on the target, and aliases do not depend on unit
  languages), computing the unit languages with the fallback repetition of §1.2, the file
  groups (§1.3), and the candidate units with their census (§6.3).

The first call reads every class's metadata once, in parallel over classes, merged in
`ClassId` order, and computes:

- **The metadata index** (`MetadataIndex`). Per class, the decoded
  `KotlinClassMetadata`, or the decode error (counted in the report by kind;
  such a class counts as having no metadata). Per method and field, the
  metadata declaration (`MemberDecl`, classified by `MemberDeclKind`) that
  names it: a `KmFunction`, `KmConstructor` or property accessor whose
  `JvmMethodSignature` (name and descriptor) equals the method's own, a
  `KmProperty` whose field signature equals the field's own, looked up in the
  declaring class's metadata (and, for a facade part, in its own). A metadata
  declaration whose JVM signature resolves to no member (R8 removed it, survey
  §3.3: `component1` and `copy$default` survive in only 138 classes) is kept
  as a *declaration without code* (§4.11). Two metadata declarations naming
  one member make both unusable for that member (reported).
- **Library metadata.** `DecompileOptions::kotlin_libraries: Vec<PathBuf>` (CLI
  `--kotlin-lib <jar>`, repeatable) names class-path jars whose `kotlin.Metadata` the plan
  reads through `dexrs-classfile` (which decodes `RuntimeVisibleAnnotations`) and
  `dexrs-container`, for the classes the program references and does not define; each
  annotation becomes a `KotlinHeader` that the existing decoder decodes. They feed only the
  metadata index's library part (`isSuspend`, nullability and parameter names of callees,
  §2.3, §4.2 (E6)), never the runtime map's shapes. The jars' SHA-256 values join the cache
  key (Phase 5) and the `kotlin` section of `report.json`. The oracles pass the variant's
  class-path jars (the stdlib, and the set's `classpath` file, §10.1). Without them, a
  library callee has no metadata: its calls are Java calls (platform types), and a suspend
  call of it fails (E6).
- **The runtime map** (§2.2): which methods and classes of the program, or of the class set,
  play each role of the Kotlin runtime, or which referenced runtime members do.
- **The unit languages** (§1.2) and the file groups (§1.3), from the second call, and, per
  Kotlin unit, the list of its classes' Kotlin kinds and its recorded modes (JVM-default mode,
  §4.1; string-concat mode, §4.7).
- **Program-wide pass facts** the passes need across units: the sealed hierarchies (metadata
  `sealedSubclasses`, else the program's subclass set of a class whose every subclass is in
  the program), the `$WhenMappings` classes with their maps, the continuation classes with
  the functions that use them (§4.2), the `$default` stubs with their targets (§4.5), the
  companions and objects (§4.10), the property groups (§4.9), and the Compose singleton
  holders with their getters, fields and block classes (§4.4).

`KotlinProgram` is a value of `dexrs-kotlin`. `Plan` (a `dexrs-idioms` type, which cannot
name it) gains `kotlin: Option<Arc<dyn KotlinPlan>>`, a data-only trait in `dexrs-idioms`
vocabulary on the pattern of `StagePlan` (`docs/PLUGINS.md` §3.3), `KotlinPlan: Send + Sync +
Debug` (`Plan` derives `Debug`): `is_kotlin_unit(UnitId) -> bool`, `file_group(UnitId) ->
GroupId` (`GroupId` a `dexrs-ast` newtype, §8), `as_any() -> &dyn Any`. The Kotlin passes
downcast it through `as_any`; `dexrs-decompile` reads `is_kotlin_unit` to choose a unit's
pass list (§3.2), `file_group` in `export`, and the candidate units and the census through
`as_any` for `report.json` (§6.3); nothing else reads it. Under `--target java`,
`plan.kotlin` is `None` and neither call is made.

### 2.2 The runtime map

`RuntimeMap` maps each `RuntimeRole` (56 roles; workspace-unique name for the
role enum, since `dexrs_model::Role` exists) to its resolved member(s). Every
role is resolved by name first when the program defines the member under its
runtime name (`kotlin.*`, or `androidx.compose.runtime.*` for the Compose
roles), or references it under that name: a `MethodId`, `FieldId` or `TypeId`
of the runtime that no program class defines, which is how a build that does
not shrink the stdlib calls it (the d8 and `.r8` fixture variants, which have
the stdlib on the class path only, §10.1). A reference must
have the role's descriptor, and when a `--kotlin-lib` jar (§2.1) declares the class, the jar
must declare the member with it. Otherwise a role is resolved by the shape below, one method
or class at a time, never by assuming that the members of one runtime class stay together
(hink's Intrinsics sits in a class with `R.styleable` arrays, survey §3.1). A role resolved
from a reference has no body to read; the rows and `docs/VERIFY.md` §6.1 check 3 then rely on
the name, which kotlinc fixes and only a shrinker that processes the stdlib changes. A shape
that two candidates satisfy resolves the role to neither (reported as ambiguous). A recogniser that reads another method's
body reads its lifted IR through `lift_other`, bounded and charged to the plan's fuel, and
follows calls at most two levels deep (R8 inlines one level of `throwParameterIsNullNPE` and
the like). The `.r8o` fixture variants (§10.1) check every recogniser against R8's mapping
file: a role resolved to a member the mapping does not name for it is a failure. A role R8
inlined everywhere has no member (`compare` becomes the `-1/0/1` chain in place, and its row
then never fires, which is harmless); the rows that must still recognise such a role name its
inlined form (`getCOROUTINE_SUSPENDED`, `throwOnFailure`, `Boxing.box*`,
`throwUninitializedPropertyAccessException`). The report lists, per role, the member it
resolved to (or `ambiguous`, `unresolved`, `inlined`) and its call-site count (§6.2).

| role | shape (name-free) |
|---|---|
| `checkNotNullParameter` | static `(Object, String)V`; tests the first parameter against null and, when null, calls a static `(String)V` method (or holds inline) code that loads `"Parameter specified as non-null is null"` and throws `NullPointerException` |
| `checkParameterIsNotNull` (pre-1.4) | the same with `IllegalArgumentException` |
| `checkNotNullExpressionValue` | static `(Object, String)V`; the same with `" must not be null"` and `NullPointerException` |
| `checkExpressionValueIsNotNull` (pre-1.4) | the same with `IllegalStateException` |
| `checkNotNull(Object)` | static `(Object)V` that tests its parameter against null and, when null, throws a `NullPointerException` built without a message (directly or through one static `()V` call) |
| `checkNotNull(Object, String)` | static `(Object, String)V` that, when the first parameter is null, throws `NullPointerException` with the second as its message (kotlinc's cast to a non-null type, `TypeOperatorLowering.lowerCast`, §4.8's non-null-cast row) |
| `throwUninitializedPropertyAccessException` | static `(String)V` that builds a message starting with `"lateinit property "` and throws an exception whose class extends `RuntimeException`; when R8 inlined it (the stdlib as program input), a `throw` of `new X(m)` with the constant `m = "lateinit property " + name + " has not been initialized"` and `X` extending `RuntimeException`, possibly through an inlined `sanitizeStackTrace` |
| `areEqual` | static `(Object, Object)Z` whose body is `a == null ? b == null : a.equals(b)` (the call is `Object.equals`, virtual) |
| `areEqual` (IEEE) | the static overloads `(Double, Double)Z`, `(Double, D)Z`, `(D, Double)Z` and the three `Float` ones, whose bodies compare the unboxed values with the primitive comparison after null tests (kotlinc's `==` on `Double?` and `Float?`, which is IEEE) |
| `stringPlus` | static `(String, Object)String` concatenating its two parameters through `String.valueOf` of the second |
| `compare` | static `(II)I` or `(JJ)I` computing `a < b ? -1 : a == b ? 0 : 1` |
| `Unit` | a final class with a private constructor without parameters, a `static final` field of its own type set in `<clinit>` by `new`, and a `toString` returning the constant `"kotlin.Unit"` (the string survives renaming) |
| `Function` family | the interfaces that extend one common interface with no methods, each declaring exactly one abstract method with N `Object` parameters returning `Object`, for distinct N |
| `Lambda` (LV < 2.0 class lambdas) | an abstract class implementing a `Function`-family marker, whose only constructor is `(I)V` storing its parameter into one final `int` field, with a no-parameter method returning that field |
| `Ref` boxes | final classes with a public constructor without parameters and exactly one public non-final instance field, named `element` unless renamed, of type `int`, `long`, ..., or `Object` (`ObjectRef`), with nothing else but `toString` |
| `DefaultConstructorMarker` | a class with no fields, no methods other than a private constructor, used as the type of the last parameter of synthetic constructors and passed only `null` |
| `Continuation`, state-machine bases | jadx's rule (prior art §1.1): an interface with exactly a `(Object)V` method and a method without parameters returning a reference, corroborated by an abstract class implementing it that holds a field of the interface's type and declares an abstract `(Object)Object` method; the bases are closed under program subclassing |
| `SuspendLambda` vs `ContinuationImpl` | among the bases, the ones whose concrete subclasses also implement a `Function`-family interface (survey §3.3 splits mobywatel's 11,263 machines this way: 8,186 and 3,039); `Restricted*` variants are the bases whose context getter throws |
| `CoroutineSingletons` | an enum of exactly three constants whose `<clinit>` names them `"COROUTINE_SUSPENDED"`, `"UNDECIDED"`, `"RESUMED"` (`docs/DECOMPILE.md` §2: R8 keeps the name strings) |
| `getCOROUTINE_SUSPENDED` | static `()Object` returning the `COROUTINE_SUSPENDED` constant; after R8 inlines it, the `sget` of that constant stands for it |
| `throwOnFailure` | static `(Object)V` whose body only tests `instanceof F` and throws `F`'s one final `Throwable` field, `F` a final class with exactly that field (`Result$Failure`), wherever R8 moved it (9.5.28 moves it into the class that holds `Intrinsics`, `q0.c(Object)V` in the verification's `.r8o` build); when R8 inlined it, that test and throw in place (not seen with 9.5.28, accepted) |
| `Boxing.box*` | static `(P)Ljava/lang/<Box>;` whose body allocates the box with `new` (or calls `Boolean.valueOf`, `Byte.valueOf` for those two) and returns it; when R8 inlined it (`Boxing` becomes `R8$$REMOVED$$CLASS` with the stdlib as program input), `new B(x)` of the box class `B` with its `(P)V` constructor stands for it in a suspend body (§4.2) |
| `nullOutSpilledVariable` | static `(Object)Object` whose body returns `null` |
| `DebugMetadata` | a runtime-visible annotation type found on state-machine classes whose elements have the types `int`, `String`, `int[]`, `String[]`, `String[]`, `int[]`, `String`, `String` and optionally `int[]` (prior art §2.5); element names when not renamed (`v f l n s i m c nl`) only confirm |
| `Composer` | prior art §15.3: the one type X that ends the parameter lists of at least 16 static methods as `[X, int+, int*]`, whose bodies start with a call on X taking an `int` constant and returning X; the trace, restart and remember triples identify the other runtime members relative to X |
| Compose members | relative to X, each by its descriptor and its place in the composables that use it (prior art §15.3; names from runtime 1.7.6): `startRestartGroup`, the X method `(I)X` called first with a constant; `endRestartGroup`, the X method `()U` whose result is null-tested and given a `Function2` by `U`'s one method `(Function2)V` (`updateScope`); `getSkipping`, the X method `()Z` of the skip test, and `skipToGroupEnd`, the X method `()V` that is alone on its skipping branch; `changed` and `changedInstance`, the X methods `(P)Z` (one per primitive `P` and `Object`) called on parameters while `$dirty` is built; `isTraceInProgress` `()Z`, `traceEventStart` `(IIILjava/lang/String;)V` and `traceEventEnd` `()V`, the static triple of the trace test; `startDefaults` `()V`, `endDefaults` `()V` and `getDefaultsInvalid` `()Z` around a defaults group; `rememberedValue` `()Object`, `updateRememberedValue` `(Object)V`, and `getEmpty` `()Object` on the type of X's static companion field: the remember triple; `startReplaceGroup` `(I)V` and `endReplaceGroup` `()V` (or the older `startReplaceableGroup` and `endReplaceableGroup` with the same descriptors), paired on one path around a conditional region; `startMovableGroup` `(ILjava/lang/Object;)V` and `endMovableGroup` `()V`, paired on one path around a `key` block, and `joinKey`, the X method `(Object, Object)Object` whose results feed `startMovableGroup`'s second argument; `updateChangedFlags`, the static `(I)I` of the restart lambda; `rememberComposableLambda`, `composableLambda` and `composableLambdaInstance` by their descriptors over an `int` key, a `boolean` and an `Object` block (and X for the first two). Each is resolved by name first, as every role is |
| `Intrinsics.reifiedOperationMarker` | static `(ILjava/lang/String;)V` that only throws, called only from synthetic methods |

**Coroutine helpers** (K4, shape resolvers for R8-renamed kotlinx added in the
fallback-reduction stage; outside the 56 roles, resolved by name or reference first, then
by shape, with 0 false positives against the 20 `.r8o` mappings,
`runtime_map_matches_r8o_mapping_files` and `coroutine_helpers_match_r8o_mapping_files`).
Each helper resolves to one member or to none, and every row that needs a helper refuses
when it has none (§4.2, §9). A static helper is compared after static resolution through the
superclass chain: the helper's *alias set* holds the member it resolved to and every
`invoke-static` reference that resolves to it through a subclass (mobywatel calls
`intercepted` as `Luq/b;->c`, which resolves to `Luq/c;->c`); `intercepted`,
`probeCoroutineSuspended` and the `suspendCoroutine` row's helpers match by alias set.

| helper | shape (name-free) |
|---|---|
| `Continuation.getContext()` | the Continuation role's method without parameters returning a reference, and its overrides on the state-machine bases (`continuation_context_getters`) |
| `SafeContinuation` | a class implementing the Continuation role with a `(Continuation)` or `(Continuation, Object)` constructor and a `getOrThrow()Object` |
| `SafeContinuation.getOrThrow` | that `()Object` method; none when R8 inlined it |
| `intercepted` | a static `(Continuation)Continuation` (`IntrinsicsKt[__IntrinsicsJvmKt]`); none when R8 inlined it |
| `probeCoroutineSuspended` | a static `(Continuation)V` with an empty or debug-probe body (`DebugProbesKt`); none when R8 removed it. Tie-break when several candidates have the shape (mobywatel's `Lvq/g;->b` and `->c` both have empty bodies): a candidate called from a state-machine base is dropped (the unintercepted helpers), and the probe must be called alone on the taken branch of a sentinel test; one survivor resolves, otherwise none |
| `CancellableContinuationImpl` (kotlinx) | by name or reference first: the class, its `<init>(Continuation, int)`, `initCancellability()V`, `getResult()Object`, and the `CancellableContinuation` interface, resolved together or not at all. By shape when renamed: CCI is a non-interface class implementing the Continuation role transitively (possibly open) with a `{Continuation, int}` constructor in either order, one `volatile int` and at least two `volatile Object` fields (or field updaters or `Unsafe`), and at least one site of the full prefix-and-tail shape of §4.2's `suspendCancellableCoroutine` row (mobywatel `Lju/p;`); `CancellableContinuation` is the unique interface CCI implements that extends the Continuation role (`Lju/n;`); `initCancellability()V` and `getResult()Object` are the members in their places at every shape site (`Lju/p;->D()V`, `Lju/p;->x()`). A class with the class shape but no full site resolves none (`coroutinesx.r8o`'s renamed CCI, where R8 removed the probe tests) |

### 2.3 Kotlin facts in type inference

`dexrs-types` never names a `dexrs-kotlin` type (`docs/ARCHITECTURE.md` §2). The driver asks
`dexrs-kotlin` for each method's `KotlinDecl` (`docs/TYPES.md` §5) and puts it into
`DeclaredTypes::kotlin`, which keeps its existing type:

```rust
pub struct KotlinDecl {                     // dexrs-types vocabulary (declared.rs, exists)
    pub params: Vec<KotlinSlot>,            // aligned with DeclaredTypes::params: `this` first for an
                                            // instance method, then the descriptor's parameters; a
                                            // synthetic slot (mask, marker, $completion, the Composer
                                            // and $changed/$default of a composable) is KotlinSlot::default()
    pub ret: KotlinSlot,
    pub receiver: Option<KotlinSlot>,       // the extension receiver (also the first declared parameter)
    pub fields: Vec<(FieldId, KotlinSlot)>, // the property backing fields the method reads
}
pub struct KotlinSlot {
    pub ty: Option<Type>,                   // None keeps the JVM type
    pub nullability: Nullability,
    pub flexible: bool,                     // new: a platform type in metadata
}
```

`dexrs-kotlin` builds it from the metadata declaration of §2.1: each `KmType` maps to a
`Type` by the JVM mapping kotlinc applies (`kotlin/Int` to `int` for a non-null value
parameter or return of a non-generic position, to `java.lang.Integer` when nullable or a type
argument; `kotlin/collections/List` and `MutableList` to `java.util.List`; `kotlin/Any` to
`java.lang.Object`; `kotlin/Nothing` to `java.lang.Void` as a return, `Void` boxed;
function types to the `Function` family), checked against the descriptor: a mapped type whose
erasure differs from the descriptor's is dropped for that position (reported). `UnitSignatures`
gains the same facts for callees and fields, given through closures the driver builds over
the Kotlin plan (`SignaturesBuilder::kotlin_methods(&dyn Fn(MethodId) -> Option<KotlinDecl>)`
and `SignaturesBuilder::kotlin_fields(&dyn Fn(FieldId) -> Option<KotlinSlot>)`), so a call's
result takes its callee's declared nullability, a library callee's from `--kotlin-lib` (§2.1)
included.

Nullability is computed by `infer` beside the type (`TypeTable::nullability`, which exists
and today takes `decl.kotlin` and the defining op). For a method whose `DeclaredTypes::kotlin`
is set (a method of a Kotlin unit) it is extended into a forward dataflow over the IR after
the type fixpoint (the type constraints are not changed); every other method keeps the
current rules exactly. The null checks the dataflow recognises reach it in `dexrs-types`
vocabulary: `SignaturesBuilder::null_checks(Vec<MethodId>)`, the members the runtime map
resolved to a null-check role (empty for a Java unit). The rules:

- `NotNull`: `this`; `new`, `new-array`, string, class and method-handle constants; a caught
  exception; the result of a callee or field read whose `KotlinSlot` is non-null and not
  flexible; a parameter whose `KotlinDecl` slot is non-null; a value after a null check of it
  (a call of a `null_checks` member, an unused `Object.getClass()` call, a dereference) on
  every path; on the branch of `if (v == null)` that excludes null.
- `Nullable`: the `null` constant; a callee, field or parameter declared nullable.
- `Unknown` (Kotlin's platform type, printed per §5.3): anything else, in particular every
  result of a Java callee.
- A phi joins its operands: `NotNull` when all are, `Nullable` when one is, else `Unknown`.

Nullability never changes a type, a cast or a tier; it decides printing (§5.3) and the
exactness conditions that cite it. The `TypeTable` records it per value
(`TypeTable::nullability(v)`).

### 2.4 Name sources

Kotlin output takes names from more sources than Java does. Each source fills only what the
earlier ones left, in this order (the trust order prior art §18 asks for, strongest first):

1. the alias table's renames (`docs/DECOMPILE.md` §2), which no source overrides;
2. Kotlin metadata: class, function, parameter, property and type-parameter names (`d2`
   strings, which R8 rewrites through its renaming when it keeps the metadata);
3. debug info (locals and parameters), as for Java;
4. `@DebugMetadata`: `n` and `s` name the spilled locals of a state machine; `m` and `c` name
   the function and class only for the comment of §4.2, never as a printed name, since a
   printed name must be the JVM name for the oracles to match;
5. the intrinsics' parameter-name strings (`checkNotNullParameter(p, "name")`), for a
   parameter without a name from 2 or 3;
6. data-class `toString` strings (`"User(name="`), for property names only, as jadx's
   `ToStringParser` reads them (prior art §14);
7. a `LocalNameProvider`'s proposal (§7), then the printer's type table.

`$i$f$` and `$i$a$` marker locals and SMAP (`SourceDebugExtension`) name nothing: the markers
are hidden (§4.1), and SMAP's file names are shown only in the comment of an inlined region.
The AST records which source a local's name came from (`NameHint`, §8), so the namer can
apply this order. A name from sources 2 to 6 is a base name for the printer's namer, which keeps every rule of
`docs/DECOMPILE.md` §7 (uniqueness, shadowing), with Kotlin's identifier rules (§5.1). For a
member (source 2), the name is printed only when it equals the member's JVM name; otherwise
the JVM name is printed with the annotation of §5.2 that makes kotlinc keep it, since a member
must keep its JVM name.

### 2.5 Crates

`dexrs-kotlin` gains its passes beside the decoder and its dependencies become
`dexrs-format`, `dexrs-container`, `dexrs-classfile` (library metadata, §2.1), `dexrs-model`,
`dexrs-ir`, `dexrs-types`, `dexrs-ast` and `dexrs-idioms`, all below it in
`docs/ARCHITECTURE.md` §2. `dexrs-decompile` depends on `dexrs-kotlin` and
`dexrs-verify` (both below it). `dexrs-ast` holds the Kotlin printer (§5) and the Kotlin AST
additions (§8), in its own vocabulary; it never names `dexrs-kotlin`. `dexrs-plugin` and the
plugin crates do not depend on `dexrs-kotlin` (§7). The dependency allowlist does not change;
every new crate carries `#![forbid(unsafe_code)]` and builds with Rust 1.85.

## 3. Pipeline

Under `--target kotlin`, a Kotlin unit runs the pipeline of `docs/DECOMPILE.md` §1 with these
differences:

```
plan                once per program      dexrs-decompile   + KotlinProgram (§2.1); Kotlin alias rules (§5.1)
per Kotlin unit:
  lift, deobf                             as for Java       ir_of(m)
  kotlin IR step    each method           dexrs-kotlin      kir_of(m): coroutine inversion (§3.1)
  signatures                              dexrs-types       over kir_of, with the Kotlin callee facts (§2.3)
  infer, structure  each method           dexrs-types/-structure  over kir_of; DeclaredTypes::kotlin
  skeleton                                dexrs-decompile   + Kotlin declaration info (§8)
  idioms            fixpoint              dexrs-idioms      the Kotlin pass list of §3.2 (PassSets)
  legalise          after each fixpoint   dexrs-kotlin      Kotlin legalise (§3.3), not Java's (run_legalise_with)
  finish                                  dexrs-decompile   check_kotlin instead of check_types; verify (VERIFY.md)
  print                                   dexrs-ast         Kotlin text + source map (§5)
```

### 3.1 The Kotlin IR step

Coroutine inversion (§4.2) deletes CFG edges and blocks, which no AST pass can do, and the IR
is never changed in place (`docs/IR.md`). It therefore runs as a core IR step, after `ir_of`
and before signatures: `kir_of(m)` is `dexrs_kotlin::invert(ir_of(m), facts, fuel)`'s new
`MethodIr` when the method is a recognised state machine, and `ir_of(m)` otherwise. The step
is pure and deterministic, runs under the method's `Budgets::kotlin` fuel, never fails a
method (an exhausted budget leaves `ir_of`), and its output passes `ir::verify_with`; an output
that fails it is discarded and the method keeps `ir_of` (counted as `kotlin-ir: verify`, a
bug). In both cases the plan has then already made the unit Java (§1.2); `KirOf::refusal`
carries the refusal (or `kotlin-ir: verify`), and in a Kotlin unit it is a `kotlin: plan
mismatch` (§6.2). The step charges each of its whole-IR passes (value aliases, sentinel
values, constant labels, unreachability, the per-arm and per-field scans) to one meter per
inversion, shared by nested inversions; an exhausted meter, or a CFG walk that reaches its
step cap, refuses with `budget` and discards any partial answer. An edge of a kept block into
a deleted block other than the skipped prologue refuses (`coroutine: edge into deleted
block`). The plan runs the step first (§2.1, `languages`) and keeps its
results, or the unit recomputes them, as `ir_of` is kept or recomputed (`docs/DEOBF.md` §1.3,
bounded by `keep_stage_irs`, with the digest check in debug builds); purity gives the same
answer either way. Each round-0 plan check runs on a `PlanCx` whose fuel is
`min(remaining plan fuel, KotlinBudgets::method)`, the budget the unit's own run of the step
has, so an answer the plan gets with more fuel than the method would have cannot become a
`plan mismatch` later. It copies the `texts`, `externs` and `extern_fields` tables of a cleaned
`ir_of` unchanged, so it composes with the deobfuscation stage, which runs first: decryption
and de-indirection see the original machine, and inversion sees their result.

The step builds the new IR with `IrBuilder` and `finish_with_remap`, because `MethodIr`'s
arenas are dense (`docs/IR.md` §4: every block reachable, every instruction listed by one
block, every bound value live), so the deletions renumber blocks, instructions and values.
Bindings of deleted values are dropped (IR invariant 8). The step records, per method, an
`Inversion` record for the verifier and the report: the deleted edges, blocks and
instructions in `ir_of`'s ids, the role of each deleted instruction, and the `Remap` from
`ir_of`'s value and instruction ids to `kir_of`'s. The values of a Kotlin unit's AST
(`LocalDecl::values`) index `kir_of`.

`kir_of` is what infer, structure, finish's restructure and `MethodFacts::ir` read in a
Kotlin unit. The listing tier still prints the lifted IR. The verifier's reference stays
`ir_of`: it checks the inversion independently (`docs/VERIFY.md` §6), so no rewrite is
checked against its own output. A Java unit never runs the step.

### 3.2 Passes under the Kotlin target

`IdiomTarget` gains `Kotlin`; `dexrs-decompile` maps `OutputTarget` to it. The real list of a
run is `dexrs-decompile`'s `PassSets` (`finish.rs`), not `dexrs_idioms::pass_list`, and
`PassSets` holds a list for each target: a unit gets the Kotlin list when
`plan.kotlin().is_some_and(|k| k.is_kotlin_unit(unit))`, and the Java list otherwise, so no
`COMMON` pass reads the unit's language and every `COMMON` pass behaves in a Java unit exactly
as today. The Kotlin list is, in order: `COMMON`'s rows of `docs/DECOMPILE.md` §8 as the table
below changes them (a row it replaces is left out); then the plugin passes whose `targets()`
lists `Kotlin`, by name, as Java's list places plugin passes after `COMMON`; then
`dexrs_kotlin::passes()`, each a `KotlinRow` wrapping a `dexrs_idioms::Pass`
with its `RowScope` (`Body` or `Class`; workspace-unique name beside
`dexrs_plugin::PassScope`), in the order of §4's sections; then the tidy passes (`docs/DECOMPILE.md` §8.1 rows apply unchanged in meaning, with the
exceptions listed). Two `KOTLIN` rows run earlier, before `COMMON`'s "anonymous classes" row
in each round, because that row would otherwise fold a Kotlin lambda class into an object
expression (in mobywatel 11,124 of the 11,263 state-machine classes are anonymous, survey
§3.3): §4.3's class-lambda row and §4.2's suspend-lambda row, registered with an order key
that `PassSets` places there. `Body`-scoped `KOTLIN` rows join the incremental round's list
(`docs/DECOMPILE.md` §10) as `COMMON`'s body passes do, and `Class`-scoped ones join its set
of class passes. `JAVA` rows (records) do not run: a Kotlin class is never a Java record. The
fixpoint, its round limit and finish's rebuilds are as for Java.

| COMMON row | under the Kotlin target |
|---|---|
| inner and local classes, access constructors, accessors, outer access | as for Java; `Outer.this` prints `this@Outer` |
| anonymous classes | as for Java (an object expression `object : Super(args) { .. }`); Kotlin lambda and suspend-lambda classes are taken first by the two rows placed before it |
| enums | as for Java; kotlinc's entry classes print as entry bodies; `$ENTRIES` and `getEntries` are §4.1's (a `KOTLIN` row in `pass/metadata.rs`), so the `COMMON` pass is unchanged |
| lambdas | as for Java, then §4.3 decides the Kotlin form |
| string concat | as for Java, then §4.7 turns the `+` chain into a template |
| string switch, enum switch | as for Java, then §4.6 prints `when` |
| boxing | replaced by the Kotlin boxing row of §3.3: Kotlin has no implicit unboxing of a declared box and no `Integer.valueOf` in source |
| compound assignment, array initialisers, class literals, for-each, try-with-resources, assert | as for Java; their printed forms are §5's (`intArrayOf`, `X::class.java`, `for (x in xs)`) |
| for loops | a `for` prints as Kotlin `for (i in a until b)` only under §4.14's counted-loop rule, otherwise as `while` |
| field initialisers, constructors, constructor prologue | replaced by §4.9 and §4.10, which build primary constructors, property initialisers and `init` blocks from the same facts; the Java rows' synthesised helpers (`dexrs$clinit`, `dexrs$arg`, `dexrs$pre`) are never added: Kotlin allows statements before a super call nowhere, so a prologue the Kotlin rows cannot place makes the method drop a tier |
| generic casts | as for Java, under Kotlin typing (§3.3) |
| legalise | replaced by Kotlin legalise (§3.3) |

Tidy passes under the Kotlin target: all rows of `docs/DECOMPILE.md` §8.1 run; "labeled
blocks", "loop conditions" and "guard clauses" reduce labels exactly as for Java and
matter more, since a remaining labeled block prints as §5.5's `do .. while (false)` form;
"hex literals" and "`this` qualifiers" are printing forms the Kotlin printer applies with its
own syntax (`0xFF`, `this.`), the hex form only under §5.6's literal rule; "boolean values"
applies with `==` meaning value equality on `Boolean`, which for the primitive `boolean` it
rewrites is identical, so the pass's code does not change.

`dexrs-idioms` gains `run_legalise_with(unit, facts, pass, fuel)`; finish calls it with
`dexrs_kotlin::legalise()` for a Kotlin unit in every place it calls `run_legalise` today (the
whole-unit round and the incremental rebuild), and `run_legalise` stays Java's.

### 3.3 Kotlin legalise and the checker

`dexrs_kotlin::check_kotlin(body, scope) -> Result<(), KotlinTypeError>` (and
fuel-charged `check_kotlin_with_fuel`, plus `check_kotlin_expr` for standalone
initialisers/arguments; `KotlinTypeError::fallback_reason() -> &'static str`
carries the Kotlin fallback reasons `kotlin: overload`, `kotlin: platform value
needs a type`, `kotlin: conditional assignment`, `no Kotlin form: ..`, `budget`
that `dexrs_idioms::TypeError` does not model) replaces
`dexrs_idioms::check_types` for a Kotlin unit: assignment and argument
compatibility under `kotlin_type`, the Kotlin typing of a printed expression (no implicit widening of primitives,
`Char` not a number, `==` as `equals`, smart casts by §4.13's stability rule, nullability by
§2.3 with platform types assignable both ways, the result types of `if`, `when` and `try`
expressions, overload resolution by Kotlin's rules for the subset §5 prints, with §5.6's
binding conditions). Kotlin legalise runs after each fixpoint and adds only what kotlinc
needs:

- **Conversions.** Wherever Java widens a primitive implicitly (an `int` into a `long` slot, a
  `char` into an `int` operand, `byte` arithmetic), the conversion prints explicitly:
  `.toLong()`, `.code`, `.toInt()`, `.toChar()`; these compile to the conversion instruction
  Java's widening is, or to nothing for `byte`/`short`/`char` to `int`. A narrowing cast
  `(byte) x` prints `x.toByte()`.
- **Boxing.** A primitive value in a box slot and a box value in a primitive slot need no
  call: Kotlin boxes and unboxes by the declared types. A Java `Integer.valueOf(x)` that
  `java_type` says Java needs prints as the value when the slot's Kotlin type is `Int?` or a
  type argument, and stays as the call where it is the identity of a fresh box that the code
  observes (`===`); `boxInt` (allocating) is §4.2's.
- **Equality.** A reference `==` prints `===`, a reference `!=` prints `!==`. A primitive
  `==` prints `==` only when both operands' Kotlin types are non-null primitives; otherwise
  the operands are converted first. Kotlin's `==` is IEEE whenever the static type of both
  operands is `Float`, `Double` or their nullable forms (on `Double?` through the IEEE
  `areEqual(Double, Double)` overload, §2.2); only an operand typed `Any`, `Comparable` or a
  type parameter gets `equals`, which differs for `NaN` and `-0.0`.
- **Assignments as values.** Kotlin assignments are not expressions. An `Assign` used as a
  value is hoisted into a statement before the enclosing statement when every operand the
  enclosing expression evaluates before it is free of effects; otherwise those operands are
  hoisted into `val` temporaries first, in evaluation order. An assignment inside the right
  operand of `&&` or `||`, or inside an arm of a conditional (`c ? a : b`), is not hoisted out
  of it, since it does not always run: the operand becomes a
  `run { x = e; x != null }` block expression where Kotlin needs a value there, or the
  condition is split into nested `if`s; failing both, the method drops a tier (`kotlin:
  conditional assignment`). A loop condition holding an assignment (`while ((line =
  r.readLine()) != null)`) becomes `while (true) { line = r.readLine(); if (line == null)
  break; .. }`, which kotlinc compiles to the same CFG.
- **Casts.** A `check-cast` prints `x as T` when the printed expression `x` has a non-null
  Kotlin type, a smart cast to one, or is the operand of §4.8's non-null-cast row, and `x as
  T?` otherwise: kotlinc compiles a cast to a non-null `T` with a `checkNotNull(Object,
  String)` role call unless its typing knows `x` is non-null, while the original's
  `check-cast` lets `null` through. (The dataflow fact of §2.3 is not kotlinc's typing: after
  a dereference of a platform value kotlinc still emits the check.) A cast a call needs for
  overload resolution prints the same way. A cast on `null` prints `null as T?`. Java's
  unchecked casts print `as T` (or `as T?`) with `@Suppress("UNCHECKED_CAST")` on the
  enclosing declaration. A cast or type test against a mapped collection interface (`as`,
  `as?` from a JVM type, `is`) prints the read-only Kotlin type (`as List<*>`,
  `is Collection<*>`), never `Mutable*`: kotlinc compiles a cast or test to `MutableList` and
  the others through `TypeIntrinsics.asMutable*`/`isMutable*`, which reject a Kotlin
  read-only collection (`emptyList()`) that the original's `check-cast`/`instance-of`
  accepts, while `as List<*>` and `is List<*>` are a plain `check-cast`/`instance-of`. A
  later mutator call on such a value fails kotlinc (a compile error, not a behaviour
  change); no legalise row adds a cast to a `Mutable*` type. A nullable value returned into
  a return slot typed by a type parameter prints `x as T`: kotlinc emits no instruction for
  a cast to a type parameter.
- **`!!` at a dereference.** A dereference of a value declared with a nullable type (§5.3)
  whose nullability is `Unknown` prints `x!!.f()` (likewise for any nullable non-`null`-literal
  receiver when all sibling arguments are pure literals/locals/`this`/`ObjectRef`/`ClassLit` so
  throwing `NullPointerException` on the receiver preserves exact evaluation order). The
  dereference positions are exactly: a call, property or field receiver, an array index or
  `.size`/length access, `throw`, `synchronized`, and the iterable of a `for`-in loop (an
  outer-instance argument of a constructor call and the receiver of a callable reference are
  not dereferences). `throw null` prints `throw null!!`. A call on a parameter printed `T?`
  whose arguments have effects reads them into `val`s first (`hoist_nullable_field_derefs`, as
  for a nullable field), so the check stays next to the call. Exact: the `!!` check stands directly before the dereference with nothing
  between, so both throw `NullPointerException` at the same point; the messages differ (ART's
  dereference NPE has one, `checkNotNull`'s has none), and exception messages of
  `NullPointerException` are not part of the compared behaviour (the oracle runs with
  `-XX:-ShowCodeDetailsInExceptionMessages`, `docs/DECOMPILE.md` §13.3; `docs/VERIFY.md`
  §3.10). This row is legalise's, not §4.13's, because the Kotlin baseline needs it. In an
  inverted suspend body (§4.2, `tighten_suspend_body_nullability`) the row also covers values
  known `Nullable`: a `Nullable` local, or a local initialised from a nullable cast or a
  nullable field read, with the same positions and the same argument. Outside a dereference
  `!!` is printed only when the value is proven non-null: a call of a JVM-only helper of the
  unit every `return` of which is surely non-null (`surely_non_null_helpers`), a call of
  `Arrays.copyOf` or `copyOfRange` (each returns a new array or throws), a cast of a
  surely non-null value, or an expression whose IR value `dexrs-types`'s nullness dataflow
  proves `Nullability::NotNull` at that use site (e.g. past `checkNotNullParameter`,
  `checkParameterIsNotNull`, `checkNotNullExpressionValue`, or an `instanceof` guard), where
  it never throws, and where the original throws at the same point: on a box used where the JVM
  takes a primitive (it is unboxed there), and on the last argument with an effect of a call to
  a static method of the unit that dereferences that parameter before anything else, when no
  static initialiser runs in between (`callee_checks_arg`; `x as T?` becomes `x as T`). Every
  other use of a nullable value in a non-null argument, store, cast or return slot drops the
  method a tier (§5.3).
- **Casts of erased reads** (`check/generic_read.rs`). A `check-cast B` of a value the source
  read through a type parameter lets `null` through, so it prints `x as B?`, which does not fit
  a slot of type `B`; `x as B` would add a check. Where such a slot needs it, the declaration
  gets its type instead, for which kotlinc writes the cast without a check, and the cast goes:
  a member declared with a type parameter of its class is read as it is when the receiver's own
  type fixes the parameter (`class LoadCards : UseCase<Id, Cards>`), else from
  `(r as Ok<B>).value`; so are `next`, `get`, `key` and `value` of the mapped collection types;
  a lambda parameter typed `Any?` or `B?` that is only read as a `B` is typed `B` (unless the
  function type it is passed as is known to take `null`), and so is a `for` variable, over
  `iterable as Iterable<B>`; the one parameter of an override in a class without metadata names
  the type argument of its raw interface (`object : FlowCollector<B> { .. emit(value: B) }`,
  which the inliner had erased). A box, a local compared with `null` and an assigned one keep
  their types.
- **Smart casts of assigned locals.** As in kotlinc, a local assigned a non-null value is
  smart-cast from there on, and both branches of an `if` that leave it non-null leave it so
  after the `if` (`if (x == null) { x = T() }`). A `var` that its initialiser makes non-null and
  that is assigned a nullable value later is declared `T?`, and the initialiser of a primitive
  one that is assigned later is converted to the variable's own type (`var i = 0.toByte()` of an
  `int` would truncate every later `i = i + n`).
- **Varargs.** An array passed to a vararg parameter prints with the spread operator
  (`*arr`, `ExprKind::Spread`) when it is non-null, or proven non-null by the rule above
  (`maybe_spread_vararg_arg`). Spreading `null` would throw where the original passes it on,
  so an array that may be `null`, or a literal `null`, drops the method a tier (`no Kotlin
  form: array passed to a vararg`, on `Call`, `New`, `KCall` and `KNew`). The exception is a
  literal `null` passed to `Class.getMethod`, `getDeclaredMethod`, `getConstructor` or
  `getDeclaredConstructor`, `Method.invoke` or `Constructor.newInstance`, which take it to
  mean no arguments: the argument is left out (`null_vararg_is_empty`; the canonicalisation of
  `docs/VERIFY.md` §3 equates the two forms). A fresh array
  literal (including `new T[0]` and kotlinc's spread copy `Arrays.copyOf(literal, n)`) in a
  Java or Kotlin `vararg` method's vararg slot prints as separate arguments when no method of
  the class with the same name (from the program or the framework class set) could take the
  spliced argument list (`splice_vararg_literal`); a single spliced element is checked
  against the element type. kotlinc allocates an array of the type it infers for a type
  parameter `T`, so a call `f(vararg xs: T)` whose elements are not all of the literal's
  element type gets that type as its type argument (`listOf<Any>(1, 0.5f)`,
  `vararg_type_arg`). Inside a `vararg` function's body, the parameter is typed by its
  JVM array type (`IntArray`, `Array<out T>`), not its element type.
- **Pure constructor prologues & value-class facades.** In Kotlin legalise, a constructor of
  an un-inlined anonymous or lambda class whose body starts with pure `this.f = param_or_lit`
  stores before `super()` (`Object.<init>()V`, `Lambda.<init>(I)V`, or a framework constructor
  that keeps `this` to itself, `docs/DECOMPILE.md` §8, in a class without a finalizer) reorders `super(..)`
  before those stores. Every other prologue takes Kotlin's form of the Java constructor-prologue
  row (`dexrs_idioms::kotlin_prologue`), under that row's conditions: stores and checks move
  after a call whose superclass chain allows it, and the statements that compute an argument go
  into `run { .. }` in the argument's place, which kotlinc inlines (`this(run { val sb = ..;
  sb.toString() })`), where Java needs a `dexrs$arg` helper. A prologue with a `return`, `try`
  or local class, and a `super(..)` beside a primary constructor, keep the tier drop.
  In `plan/languages.rs`, a value class whose value-class row would
  refuse (or a non-value-class facade where at least half of non-synthetic methods have
  value-class-mangled names `name-<hash>`) falls back to Java where its bytecode prints at
  tier 1. Synthetic `k = 3` lambda `KmFunction`s named `<anonymous>` use their JVM method name
  (`invoke`) and public visibility when un-inlined; `kotlin/Array<Primitive>` preserves its
  boxed JVM element type (`Array<Long>`, not `LongArray`); `@JvmStatic` proxies forwarding to
  `@JvmOverloads` stubs on a companion object hide alongside them.
- **Local typing repairs** (fallback-reduction stage, Wave 3). Each keeps the JVM code and
  changes only what kotlinc must be told, each charged to the method's fuel per node, and a
  truncated walk aborts it: a local whose straight-line overwrites have incompatible types
  is split into one local per stretch (`split_incompatible_local_overwrites`: not when a
  lambda or anonymous class in the range reads it or a local class lies in the range, at
  most 8 splits per slice, each `run { }` block split on its own); a raw local collection
  gets type arguments only from consistent non-null element evidence (`add`, `add(i, x)`,
  `set(i, x)`; a `null` element, another mutator, or a conflicting `Channel` leaves it raw;
  `specialise_local_generics`); a lambda used once as a direct, eagerly evaluated call
  argument is inlined into that argument, bare or under casts to Kotlin function types only,
  and its declaration removed only after the substitution (`inline_single_use_lambdas`); a
  lambda whose first parameter is used as a receiver becomes a receiver lambda only when its
  body has no own `this`/`super`, no assignment to that parameter, no use of it in a nested
  lambda, anonymous class or local class, and no unqualified call of a name the receiver
  type's hierarchy declares (an unknown supertype refuses), and only a leading runtime-map
  `checkNotNullParameter` of it is dropped (`fix_receiver_lambda_args`); `collectionSizeOrDefault(c, d)`
  prints `c.size` only with a constant `Int` default and a Kotlin-non-null receiver; a radix
  `toString` rewrite needs an exactly `Int` or `Long` value.
- **Checked exceptions.** Kotlin has none: Java legalise's `if (false) { throw (X) null; }`
  guards, `throw (X) null`, `dexrs$sneaky` and the wrapping of a static initialiser are never
  added (survey §3.3: 16,007 `catch (Throwable) { throw dexrs$sneaky(e); }` bodies and 7,815
  `throws Throwable` in mobywatel's Java vanish). A method's `Throws` annotation prints
  `@Throws(X::class)` (§5.2).
- **Qualification.** A member that Kotlin's name lookup would bind to another declaration
  (an extension, a member of an implicit receiver, a top-level function of the package) is
  qualified: `this.f`, `Outer.f`, the class name for a Java static, the facade's package for
  a top-level function.

Finish runs `dexrs_ast::verify_kotlin_method` / `verify_kotlin_class` (with the
Kotlin structural rules of §8), then `check_kotlin_with_fuel` /
`check_kotlin_expr`, then the verifier when it is on (`docs/VERIFY.md` §7); a
failure drops a tier exactly as `docs/DECOMPILE.md` §10 says for Java.

## 4. The recovery passes

Each section below is one family of `KOTLIN` rows (or, for §4.2, the Kotlin IR step of §3.1).
The tables follow `docs/DECOMPILE.md` §8: **shape** is what is recognised, by structure and
metadata wherever R8 can rename; **exact when** is the condition under which the rewrite
changes nothing the program can observe and re-lowering regenerates what it removes;
**rewrite** is what prints; **refused** names the cases the condition excludes that a
reviewer would otherwise expect to be handled, each with a negative test. A row whose
condition fails leaves the code alone, and the code then prints in its JVM form (a call of
`Intrinsics.areEqual`, a `$default` call, a `$WhenMappings` read), which is legal Kotlin. Each
section ends with what the verifier does for it (`docs/VERIFY.md` §5): **regenerate** (the
re-lowering emits kotlinc's shape again from the printed construct) or **canonicalise** (the
verifier rewrites the original side, and checks the conditions that make the rewrite
independent of the recogniser).

Every row reads the runtime map of §2.2: "a `checkNotNullParameter` call" means a call of
the member the map resolved to that role, whatever its name. Volumes are mobywatel's unless
hink is named (survey §3.3, §5).

### 4.1 Metadata and generated members

Volume: 56,808 `@Metadata` lines, 23.7% of mobywatel's printed bytes; 35,705 `Unit.INSTANCE`
reads; 13,106 empty static blocks; 266 interfaces with JVM default methods and no
`DefaultImpls`, and `DefaultImpls` classes in every library built with `-jvm-default=disable`.

| pass | shape | exact when | rewrite | refused |
|---|---|---|---|---|
| metadata annotations | `kotlin.Metadata`, `kotlin.coroutines.jvm.internal.DebugMetadata`, `dalvik.annotation.SourceDebugExtension` and `kotlin.jvm.internal.SourceDebugExtension` on a class of a Kotlin unit, by the runtime map's annotation roles | the class prints as a Kotlin declaration (kotlinc writes these annotations for every class it compiles) | not printed; their content feeds §2 | a Java unit (prints them as today, §1.2) |
| implicit `Unit` | `return Unit.INSTANCE` (the `Unit` role's field) as the last statement on a path of a function or lambda whose Kotlin return type is `Unit` (metadata, or the lambda's function type), or `Unit.INSTANCE` as an expression statement | the value is the `Unit` singleton read through its field (reading it initialises `Unit`, which is initialised by any Kotlin code that runs) | `return` without a value, removed when last; the statement removed | a read used as a value (`val u = Unit` prints `Unit`) |
| static block | `<clinit>` statements of a Kotlin class after §4.9 and §4.10 took their property initialisers, enum entries and companion creation | none left, or every left statement is the initialiser part of a `companion object` or `object` declaration (§4.10) | no `static { }`; the statements go to the object's `init { }` in order, after the leftover static fields they store (§5.2) | statements left in a class with no object to hold them: the class has no Kotlin form (§6.2), except the initialiser of a `$WhenMappings` table that stayed or of a lambda or function-reference class, which prints in the class's own object (§5.2) |
| inline markers | a local whose debug name starts with `$i$f$` or `$i$a$`, bound to a `Const 0` with no use | always (an unused constant has no effect; kotlinc regenerates the markers in its own debug builds) | no declaration | none |
| reified marker | a synthetic method whose `KmFunction` has `isInline` and a `reified` type parameter, holding `reifiedOperationMarker(k, "T")` before a placeholder operation (`instance-of`, `check-cast`, `const-class`, `new-array` of `Object`) | every placeholder is directly preceded by its marker, `k` names the operation (`ReifiedTypeInliner`'s kinds, prior art §10), `"T"` names a reified parameter | `inline fun <reified T>`; the placeholder prints `x is T`, `x as T`, `x as? T`, `T::class.java`, `arrayOfNulls<T>(n)`; the markers removed | a marker of kind 6 (`typeOf`) or 7 (`catch`), which print the method at its JVM form with the marker calls kept |
| interface defaults (`enable`) | an interface method with a body, its `static synthetic access$<m>$jd(I)` accessor (body: `invoke-super I.m` on its parameter), a `DefaultImpls` class (k = 3) of `@Deprecated` static forwarders to the accessors, and in each class implementing the interface directly a bridge whose body is only `invoke-super I.m(params in order)` with the result returned | the accessor, the forwarders and the bridges have exactly those bodies; nothing outside the interface, `DefaultImpls` and the bridges' classes calls the accessor; nothing calls a `DefaultImpls` method except other `DefaultImpls` methods | the interface method prints with its body; accessor, `DefaultImpls` and bridges hidden (kotlinc regenerates all of them under `-jvm-default=enable`, the 2.4.21 default) | a bridge whose class also overrides the method with a body (it is then that override) |
| interface defaults (`disable`) | an abstract interface method, a `DefaultImpls` class whose static method `m(I $this, ..)` holds the body, and in each implementing class a non-bridge forwarder `invoke-static DefaultImpls.m(this, params in order)` | the forwarders have exactly that body; the `DefaultImpls` method is called only by forwarders and other `DefaultImpls` methods | the interface method prints with the `DefaultImpls` body (`$this` read as `this`); forwarders and `DefaultImpls` hidden; the file is compiled with `-jvm-default=disable` (§10.2, the module's mode, recorded per Kotlin unit from the shape it shows). Private static helpers of `I$DefaultImpls` and its `$default` parameter stubs fold into `I` (`InterfaceDefaultsDisablePass`, Wave 3) when no Kotlin caller in the unit remains outside them; callers in Java units are allowed, since `-jvm-default=disable` regenerates `I$DefaultImpls` with the same members | a unit whose interfaces show both modes (the mode is per module): the interfaces of the minority mode print in their JVM form |
| no-JVM-default interfaces | an interface whose methods have bodies, with no `$jd` accessors, no `DefaultImpls` and no bridges (mobywatel's 266) | kotlinc's `no-compatibility` mode produces exactly this | the methods print with their bodies; the unit is compiled with `-jvm-default=no-compatibility` | as above |
| enum entries | in an enum class with metadata, the `private static final synthetic` field `$ENTRIES`, set in `<clinit>` after `$VALUES` by the result of one static call whose only argument is the `$VALUES` array (`enumEntries`, by name or renamed), and the static `getEntries()` returning it | the field is read only by `getEntries`; the shapes are exactly these (the names are kotlinc's fixed ones) | both hidden (Kotlin's `entries` regenerates them); the `COMMON` enums pass is unchanged | another use of the field |
| `$$forInline` copies | a `private static` method `<name>$$forInline` of an inline suspend function `<name>` (the metadata declares `<name>` with `isInline` and `isSuspend`), holding `InlineMarker.mark` calls | the method's name and flags are these and nothing calls it | hidden: kotlinc regenerates it from `inline suspend fun` (R8 usually removes it; d8 keeps it) | none |

The other generated members (`$default` stubs, `$annotations` methods, `$cp` accessors,
`$suspendImpl`, `-impl` statics, `$delegate` helpers, data members, `@JvmStatic` proxies) are
hidden by their own rows; each is a member the metadata does not declare and kotlinc
regenerates from what prints. The Compose plugin's `$stable` fields are §4.4's stability row:
the plugin, not kotlinc, writes them.

Verifier: the annotations are not code. Implicit `Unit` and the static block regenerate (the
re-lowering emits the `sget` and the return). Interface defaults: each hidden member is
regenerated from the printed interface by kotlinc's rule for the unit's mode and compared with
its `ir_of` (`docs/VERIFY.md` §5.2). Enum entries and `$$forInline` copies regenerate.
Inline markers: the unused constant is removed by the canonicalisation on both sides.

### 4.2 Coroutine state machines

Volume: 11,263 state-machine classes (10% of mobywatel's classes): 3,039 continuations of
named suspend functions and 8,186 suspend lambdas (36 and 2 restricted), 16,526 methods with a
suspend signature and code, 26,920 suspend call sites, 22,727 `throwOnFailure` calls, 12,788
`getCOROUTINE_SUSPENDED` calls, 11,252 resume-before-invoke throws. None in hink. The inversion
is the Kotlin IR step (§3.1); this section is its contract. Prior art §1, §2 and §16 describe
the shapes and jadx's linearizer, which is the reference for the shapes but not for the
conditions: it refuses loops and try/catch, which the construction does not force (prior art
§2.4).

**Definitions.** All are over `ir_of(f)`, after the IR canonicalisation of `docs/VERIFY.md`
§3 (jump threading, if-chains folded into switches, edge kinds) is applied to a working copy;
the step's output is built from `ir_of` itself.

- A *suspend function* is a method whose `KmFunction` has `isSuspend`. In a Kotlin unit only
  metadata decides; the runtime map's Continuation type makes a method *suspend-shaped* (its
  last parameter is a Continuation type and it returns `Object`), which identifies callees
  and continuation classes but never makes a declaration print `suspend`.
- The *completion* is `f`'s last parameter; the *continuation value* `K` is the value the
  prologue produces for a named function (below), and `this` in a suspend lambda's
  `invokeSuspend`.
- The *continuation class* `C` of a named suspend function `f` is a final class extending a
  `ContinuationImpl`-role base, with one `int` field (the *label*), one `Object` field (the
  *result*), optionally one field of `f`'s class (the receiver), and *spill fields*, whose
  `invokeSuspend(Object)` body is exactly: store its parameter into the result field;
  `label = label | 0x80000000`; return the call of `f` (or of `f$suspendImpl`, a static
  synthetic method taking the receiver first) whose arguments are the receiver field or
  nothing, then `0`, `0L`, `0f`, `0d`, `false` or `null` for each value parameter, then `this`.
  For a class R8 merged, the case of `invokeSuspend` that `f`'s class id selects (§4.15).
- The *prologue* of `f` is the code from the entry to the first read of the label of `K`:
  `if (completion instanceof C && (((C) completion).label & 0x80000000) != 0) { K =
  (C) completion; K.label = K.label - 0x80000000 (or + 0x80000000, as R8 writes it) } else {
  K = new C(completion) }` (or `new C(this, completion)`, or `C`'s class-id constructor; the
  creation is `new C` followed by the `<init>` call of `C` or, when R8 removed `C`'s
  constructor, of its base, `new C; Base.<init>(completion)`), then the read of `K.result`
  (`$result`). The two tests may be one block or two, in either nesting;
  the `new` may be shared by both failing paths.
- `S`, the *sentinel*, is the value of one call of the `getCOROUTINE_SUSPENDED` role, or one
  `sget` of the `COROUTINE_SUSPENDED` constant, defined once before the dispatch.
- The *dispatch* is a `Switch` (after canonicalisation) whose key is the read of `K.label`
  after the prologue, with key 0 targeting the *start*; every other key's target is a *resume
  entry*; the default reaches a `throw` of `new IllegalStateException("call to 'resume' before
  'invoke' with coroutine")` (the string by value; the throw directly, or as the only effect of
  a static call whose callee builds and throws that exception, R8's outlined form) with no
  other effect on the way.
- The *start region* is every block reachable from the start without passing a resume entry
  or an exit edge (below).
- A *suspension point* `j` is, in the start region: a store `K.label = k_j` with a constant
  `k_j`, followed on every path, without another label store or a call in between other than
  the argument computations, by an invoke `X_j` whose last argument is `K` (or `this` in a
  lambda) and whose result `r_j` is compared, in the next terminator that reads it, as
  `if (r_j == S)`, whose taken branch (the *exit edge*) reaches, through blocks with no
  instruction other than phis, a `return` of `S` or of `r_j`. The other branch is `L_j`.
- The *resume path* of key `k` is the code from its resume entry to the first block of the
  start region it enters; it holds the unspill reads of `K`'s fields and a `throwOnFailure`
  of `$result`, and joins the start region at `L_j` of a point with `k_j = k`, where a phi
  joins `r_j` with `$result` (cast) on the resume edge.

The builder rows (the last three of the table) add these. Here `K` is the completion
parameter in a function without a continuation class, the prologue's continuation value in a
named machine, and `this` in a suspend lambda's `invokeSuspend` (inside a region, a bare
`this` that is not the receiver of a capture or parameter field read).

- A *builder tail* of `K` is two consecutive pieces in one block, or in blocks joined by empty
  gotos: a test `if (a == b)` (`Eq` or `Ne`, either operand order) of `r` against `S'`, a
  sentinel definition in the test's block used only by this test; then a taken branch whose
  only effect is one static call of the probe helper `probeCoroutineSuspended(K')` (`K'` is
  `K` through casts, §2.2), falling through to the not-taken successor through empty gotos.
  `H` is the handlers of the test block.
- The *region* `R` of a builder tail: let `G` be the blocks from which no path reaches a
  `return` or another exit other than a `throw` without first reaching the tail's test (catch
  edges to `H` excluded); the start is the highest dominator `d` of the test such that every
  dominator between `d` and the test lies in `G` (in a machine, the instruction after the
  point's label store); `R` is `G` restricted to blocks `d` dominates, throw-only blocks
  included. `R` is *single-entry* (the start dominates `R`, and no edge from outside enters
  it elsewhere), *single-exit* (every path from `R` reaches the test or a `throw`: no `return`;
  kotlinc's builder lambdas are `crossinline`), and *only `r` leaves* (every value `R` defines
  and a block outside `R` uses is `r`, with its casts and phis; values defined before `R` may
  be read in it). Catch edges to `H` are the call's own exceptional exit; a phi or exception
  value at a handler of `H` is a use outside `R`.
- *Try ranges*: without a machine `H` is empty (else `coroutine: builder inside try`); every
  throwing instruction of the prefix, of `R` and of the tail is covered by all of `H`; any
  other handler of a block of `R` targets a block of `R`, or a throw-only block whose throw `H`
  covers; in a machine, `H` equals the handlers of the resume path's `throwOnFailure` at
  `L_j`. Where kotlinc's try range is split between the prefix and the tail, the block
  holding the prefix and the block holding the tail's test have equal handler lists, and the
  next split block is entered only by a goto from its single predecessor (catch-handler
  parity). *Monitors*: every `monitor-enter` and `monitor-exit` of the function lies in `R`.
- *Use of `r`*: (a) returned; (b) checked by the tail-call row's check, with the builder as
  `X_j`; (c) a point's `r_j`, the point's exit test being the comparison of `r` with `S`
  directly after the tail (`r` may itself be a sentinel).

| pass | shape | exact when | rewrite | refused |
|---|---|---|---|---|
| named suspend function | a suspend function `f` with a prologue, `S`, a dispatch and one or more points, as defined | (E1) every `If` of the start region that compares a value with `S` is the exit test of a point (jadx's gate 4); (E2) after deleting the dispatch's edges other than key 0, its default edge and every exit edge, every resume entry, every exit block, the default's throw and every block reachable only through them (handlers included) are unreachable from the entry, and every point's `L_j` phi has one remaining operand, `r_j`; (E3) every instruction of a remaining block that the rewrite deletes is in the deletable set below; (E4) every field of `C` a deleted instruction writes is read in the whole program (`xrefs`, plus the references the IR stage added, `StagePlan::added_refs`) only by deleted instructions and by `C`'s own `invokeSuspend`; (E5) `C` is named only by `f`'s prologue, `C`'s own members and the other functions that share a merged `C` (§4.15); `C` has no `<clinit>`; `C` declares no constructor (R8 removed it), or one that only stores its parameters and calls its base's constructor; and the base is the runtime's; (E6) each `X_j` prints as a Kotlin suspend call: its target is a suspend function by metadata (a program method in a unit the plan makes Kotlin, §1.2, or a declaration of a `--kotlin-lib` jar with metadata, §2.1), or `invoke` on a value of a suspend function type (the `FunctionN` interface with a Continuation last parameter, whose Kotlin type metadata gives); (E7) `K` is used by remaining instructions only as the last argument of the `X_j`, as the receiver of the Continuation role's context getter (kotlinc lowers the `coroutineContext` intrinsic to that call on the continuation, and it prints as `coroutineContext`), and by deleted instructions; (E8) `f` returns, on every remaining `return`, a value whose Kotlin form is `f`'s return type: a `Boxing` role call over a primitive (`boxInt` allocates, prior art §2.1, and is what kotlinc emits for `return x` in a suspend function) or, where R8 inlined the role, `new B(x)` of the box class `B` with its `(P)V` constructor (both allocate), the `Unit` singleton for `Unit`, or a reference | the step deletes the edges and blocks of (E2) and the deletable instructions; the printer then prints `suspend fun f(..)` (the completion parameter not printed), each `X_j` without its last argument (a `KCall` with `suspend` set, §8), every `Boxing` call or its inlined `new B(x)` in the body as its operand (kotlinc rewrites every boxing of a suspend body to `Boxing`, not only at returns), the context getter on `K` as `coroutineContext`, and `C` hidden; the owner `f` is found through an `access$` forwarder as `plan_check` finds it, an `f` whose `kir_of` still names `C` is `kotlin: plan mismatch: owner function not inverted`, and an `f` printed at a fallback tier hides `C` with it | (E6) fails for a callee that is suspend-shaped but prints as Java or has no metadata; a dispatch with a key whose target is the start; a point inside a `finally` duplicate whose copies disagree; recursion through `K` (`f` passing `K` to anything else) |
| tail-call suspend function | a suspend function with no dispatch whose suspend calls `X_j` take the completion as their last argument (a `$default` stub's call, at its continuation position), each followed directly by `if (r_j == S) return r_j;` or in a `return X_j(..)` | every comparison with `S` is such a check; the completion is used only as the last argument of the `X_j` and as the receiver of the context getter; (E6) for each `X_j` | the checks deleted (each an `ExitTest`); `suspend fun`; calls without the completion; each `Boxing` role call (or its inlined `new B(x)`) as its operand | a completion stored or passed elsewhere (`coroutine: completion stored or passed elsewhere`); a surviving comparison with `S` (`coroutine: COROUTINE_SUSPENDED test not inverted`); a `CancellableContinuationImpl` outside its row (`coroutine: kotlinx builder`) |
| suspend function without points | a suspend function whose completion has no use other than as the receiver of the context getter | always | `suspend fun`; the body as it is, except that each `Boxing` role call (or its inlined `new B(x)`) prints as its operand (`Boxing` is `@PublishedApi internal`, so the call does not compile, and kotlinc regenerates it from the boxing) and the context getter as `coroutineContext` | none |
| suspend lambda | a class extending a `SuspendLambda`-role base and implementing a `FunctionN` interface, with `<init>(captures.., Continuation)` calling `super(arity, completion)` (or no constructor of its own where R8 removed it, the creation then calling the base's); `create(Object.., Continuation)` that only creates `new Self(captures from its own fields.., completion)` and stores each of its parameters into one field of the new instance; `invoke(P.., Continuation)` returning `((Self) create(..)).invokeSuspend(Unit)` and its bridge; `invokeSuspend(Object)` holding a machine whose `K` is `this` | `invokeSuspend` satisfies the named-function row's (E1) to (E4), (E6) to (E8) with `this` for `K`, no prologue and `$result` its parameter; the reads before the dispatch read only the fields `create` stores from its parameters (the lambda's parameters) and the capture fields; every creation of the class outside its own members passes `null` as the completion, checked at the completion parameter's own index: the `<init>` (or the base's `<init>` when R8 removed the class's) is read to find which parameter it forwards to `super(arity, completion)`, and that argument of each creation must be `null` (or a value R8 constant-propagated to `null`), not assumed trailing; (E5) for the class: one creator method in the unit with one `new`, and no member of the class named outside it but by that creation's constructor call, with one exception (the nested-lambda helper rule below the table); `invokeSuspend` names none of the class's static members except under that rule | `invokeSuspend` inverted as for a named function; the class prints as a suspend lambda `{ p1, p2 -> body }` at its creation site through §4.3's creation-site fold (K3's, §8), each parameter field read as its parameter, capture fields as the captured values, `this` of the lambda as the coroutine scope receiver when the function type has a receiver | a `create` that does more than store; a parameter field written in `invokeSuspend` with a value other than its own pre-dispatch read (`coroutine: suspend lambda modifies parameter field`); a lambda created in more than one place; a member named outside the class other than by the helper rule (`coroutine: suspend lambda member used outside it`, `.. field used outside it`); `invokeSuspend` calling the class's own static method outside that rule (`coroutine: suspend lambda body calls its own static method`) |
| restricted suspend lambda | as the suspend-lambda row with a `RestrictedSuspendLambda`-role base (`sequence { }`, `iterator { }`) | as that row | as that row | as that row |
| `suspendCoroutine` | in a suspend function, `s = new SafeContinuation(intercepted(K))` (both by role: a class whose constructor takes a Continuation and which has a `getOrThrow()Object`; `intercepted` a static `(Continuation)Continuation`), the body, `r = s.getOrThrow()`, `if (r == S) probeCoroutineSuspended(K)` (a static `(Continuation)V` call), then `r` used as a point's `r_j` or returned | the body uses `s` only as a value; the probe call has no other effect (its role's body is empty or a debug-probe check); the `SafeContinuation`, `getOrThrow`, `intercepted` and probe helpers all resolve (§2.2; on `.r8o` R8 inlines `getOrThrow` and `intercepted` and removes the probe, so the row refuses there, §9) | `suspendCoroutine { c -> body }` (import `kotlin.coroutines.suspendCoroutine`) with `s` read as `c`, the whole counted as one point | `suspendCancellableCoroutine` outside its row, and every other kotlinx builder whose inlined body is library code (§11, D3) |
| `suspendCancellableCoroutine` | `s = new CCI(intercepted(K), m)` (the `CCI.<init>` call; the arguments in either order on R8), directly followed by `s.initCancellability()` on the same value, then the body, then `r = s.getResult()`, then a builder tail of `K` whose `r` is that value, with only `S'`, moves and nops between `getResult` and the tail's test and no use of `r` before the test but the test and its casts; `r` used as (a), (b) or (c); CCI, `CancellableContinuation`, `initCancellability`, `getResult` and `intercepted` resolve (§2.2) | `m` is the constant 1 (`MODE_CANCELLABLE`; it may be the label store's constant register); the `new`, the `intercepted` call, the constructor and `initCancellability` are adjacent apart from argument moves; `R` is `initCancellability`..`getResult` (both excluded) and is single-entry, single-exit, holds no suspend call, lets only `r` leave, and meets the try-range and monitor rules; in `R`, `K` is not used, the CCI role (a `new`, a cast or `instance-of`, a member call, a method returning it) and `SafeContinuation` are not named, and `s` is used only as a value, cast to `CancellableContinuation`, `Continuation` or `Object`, or as the receiver of `Continuation`- or `CancellableContinuation`-role members (an R8-devirtualised CCI member only when it implements a `CancellableContinuation` member); `s` is not used after `getResult` and never reassigned; every other condition of the next row holds | `suspendCancellableCoroutine<T> { cont -> body }` (import `kotlinx.coroutines.suspendCancellableCoroutine`), `s` and its `CancellableContinuation` cast alias read as the parameter, typed `CancellableContinuation<T>`; the prefix (`new`, `intercepted`, `initCancellability`), `getResult` and the tail dropped; one point | another mode (`2` is `getOrCreateCancellableContinuation`'s reusable mode), a missing or non-adjacent `initCancellability` (`androidx.concurrent.futures`, older kotlinx inline bodies), a `getResult` not directly followed by the tail, a CCI subclass, a `getOrCreateCancellableContinuation`-shaped static, a CCI or `SafeContinuation` named in `R`, a cast of `s` to the CCI class, or an unresolved role: `coroutine: kotlinx builder`; the other cells as in the next row |
| `suspendCoroutineUninterceptedOrReturn` | in a suspend function or a suspend lambda's `invokeSuspend` (with or without a machine), a builder tail of `K` whose region `R` no row above claims; `R` is the inlined body with `K` as its parameter `c`, its value is `r`, and `r` is used as (a), (b) or (c) | `R` is single-entry and single-exit, only `r` leaves it, and the try-range and monitor rules hold; the probe and sentinel helpers resolve, and a probe resolved by shape has an empty or debug-probe body (one resolved by name or from `--kotlin-lib` is trusted); in a machine, on the IR before the continuation value is substituted, every use treated as `K` is an alias of the prologue's continuation value, and the raw completion has no use outside the prologue's blocks before its join; outside every region, `K`'s uses are those (E7) or the tail-call row allow, plus `probe(K)` in tails; inside `R`, `K` is used only as a value (stored, passed as a plain argument, captured, cast to a Continuation role type) or as the receiver of a Continuation-role member (`getContext`, `resumeWith`), never under an `instance-of` or `check-cast` to a machine base or the `ContinuationImpl` role (R8's inlined `intercepted`, which has no Kotlin form, §5.2), never in the continuation position of a `(.., Continuation)Object` callee, never as an argument of the constructor of a class that is or may be a Continuation subtype, and, when `intercepted` does not resolve, never as a non-receiver argument of a static `(Continuation)Continuation`; `R` names neither the CCI role (its `new`, its members, a method returning it such as `getOrCreateCancellableContinuation`) nor `SafeContinuation`; every sentinel value of `R` other than `S'` flows only into `r` or into comparisons inside `R`, and a body sentinel needs an interned `IntrinsicsKt` facade; `R` holds no suspend call and no other builder tail; in a machine, the point's label store directly precedes `R`, with only spill stores before it, and (E1) to (E8) hold with this point's `X_j` the builder | `suspendCoroutineUninterceptedOrReturn<T> { c -> body }` (import `kotlin.coroutines.intrinsics.suspendCoroutineUninterceptedOrReturn`), `K` read as `c`, each body sentinel as `COROUTINE_SUSPENDED` (import `kotlin.coroutines.intrinsics.COROUTINE_SUSPENDED`), the tail (`S'`, the test, the probe) dropped; the lambda starts at the first statement after the previous suspension point that mentions `K` other than as the context getter's receiver; one point (a machine's `X_j`, or the tail call of a function without a machine) | a region naming the CCI or `SafeContinuation` role without matching its row exactly (`suspendCancellableCoroutineReusable`, `AwaitContinuation`, other modes, other kotlinx inline bodies), or `K` passed to a Continuation-subtype constructor or to an `intercepted`-shaped static while `intercepted` is unresolved: `coroutine: kotlinx builder`; an unresolved probe or sentinel helper, a tail without the probe test (`.r8o`, which removed it), or a body sentinel without the facade: `coroutine: builder tail not recognised`; a handler over the tail without a machine: `coroutine: builder inside try`; a `return`, suspend call or second tail in `R`, more than `r` leaving `R`, `K` as the receiver of another member or in a continuation position, or a `K` use outside every region: `coroutine: completion stored or passed elsewhere`; `K` under a machine-base `instance-of` or `check-cast`: `coroutine: continuation escapes` |

**Deletable instructions** (E3), and nothing else: the label stores `K.label = k`; stores
into spill fields of `C` (or of the lambda's class, other than its parameter and capture
fields), including those whose value is a `nullOutSpilledVariable` call (which is deleted
with them when its result has no other use); in a suspend lambda, a store into a parameter
field of the value that the field's read before the dispatch produced (kotlinc 2.4.21 spills
a parameter that is live across a point into its own field; the parameter is a `val`, so the
store writes the value the field already holds); the `throwOnFailure` call of the start whose
argument is `$result` (the result field read of the prologue, or the parameter of
`invokeSuspend`), and the result field read when it has no other use; the read of `K.label`
the dispatch switches on; `S`'s definition when every use left is deleted, and a
`getCOROUTINE_SUSPENDED` call whose result d8 dropped (no destination; role `Sentinel`), in a
machine and in a tail-call suspend function alike; the
prologue, whose result `K` the printer drops; and each point's exit test. Sentinel liveness
is judged per sentinel value: a dead exit-test sentinel `S` is deleted, while a builder
tail's `S'`, whose probe test stays in `kir_of` (below), survives. A parameter-field store
that is not of the field's own pre-dispatch value is still deletable (role
`ParamFieldStore`) when the remaining CFG shows it only re-spills a value the parameter
cannot be observed to differ from: a post-dispatch `check-cast` of the parameter or a phi on
a remaining edge stored back into its own field (a self-spill), or a dead parameter's field
reused as a spill slot; and in both cases (E4)'s whole-program read check holds for the
field, every remaining write to `this.f` is a deleted `ParamFieldStore`, and a breadth-first
walk over the remaining successors and catch handlers finds no remaining read of `f`
reachable from any store that is not a self-spill (`docs/VERIFY.md` §6.1 check 2). The field accesses on `K` that are
deleted cannot throw where they stand: `K` is non-null (a `new` or an instance-of-checked
cast, or `this`). The state-0 `throwOnFailure` call can throw: a suspend lambda started by
`createCoroutineUnintercepted(..).resumeWith(Result.failure(e))` reaches `invokeSuspend` at
label 0 with a `Result.Failure`, and the call throws `e`. Its deletion is still exact relative
to re-lowering, because kotlinc emits the same call at the start of state 0 of the printed
function or lambda.

**Nested-lambda helpers (E5's exception, fallback-reduction stage).** R8 outlines the body
of a lambda nested in a suspend lambda `def` into a static method of `def`, called from a
d8 lambda class `S`. (E5) then allows a static synthetic member `O` of `def` that is not a
constructor to be called by same-unit d8 lambda classes `S` that only `def` references, either
directly or through a pure one-call `public static synthetic` forwarding accessor `M -> O`
to a private, package-private or synthetic static method `O` of `def` whose only caller is
`M`, provided neither the signature nor the IR of `O` (or `M`) names `def`'s type. Before
`def` is hidden, the suspend-lambda row inlines `O` into the folded nested lambda (a
`KLambda`) or into the d8 SAM forwarder that calls it, under §4.3's helper-inlining rule; a
use the rule refuses leaves the unit to fall back (`coroutine: suspend lambda member used
outside it`). On mobywatel that reason fell from 573 units to 2.

**Suspend-call results.** Two typing rules for the results of suspend calls:
- a single-assigned local of type `Object` initialised by a suspend `KCall` whose callee's
  metadata return type is a concrete class `T` is retyped to `T`, and a `check-cast` of it
  (or of the `KCall` itself) to `T` or a known supertype of `T` is removed
  (`retype_ref_suspend_result_locals`, `unwrap_ref_casts_of_locals`). kotlinc emits the cast
  to `T` again on recompilation. The trust basis is the callee's metadata return type, the
  same trust (E6) and the `L_j` `check-cast` already place in it; behaviour differs only when
  the callee returns a value that is not a `T` (heap pollution). The user accepted this
  (2026-12-05, Wave 3 decision W3-6, §11 D3);
- `return f(..)` of a suspend `KCall` whose metadata return type is a type parameter is
  typed as the enclosing function's return type (`specialize_generic_suspend_returns`): the
  text is unchanged, and kotlinc infers the type argument from the expected type.

**Other widenings (fallback-reduction stage).** When the owner function of a continuation
is found through a forwarder (the named-function row's `access$` rule), a synthetic
forwarder, such as §4.1's static synthetic `access$..$jd` accessor, may reach it by
`invoke-super`, as a bridge already could. The inlining of `$suspendImpl`
helpers (`inline_suspend_impls`) also matches R8-renamed static synthetic `$suspendImpl`
helpers by the definitions' `f$suspendImpl` shape without its name (a static synthetic
method taking the receiver first), and the owner's continuation class is hidden whether the helper was inlined
or not. A tail-call suspend function finds each callee's continuation argument by
`suspend_call_cont_arg_pos` (the last parameter, or a `$default` stub's continuation position
before its masks and marker), not by assuming the last argument.

**Builder rows.** At a builder tail the rows apply in table order: `suspendCoroutine`, then
`suspendCancellableCoroutine`, then `suspendCoroutineUninterceptedOrReturn`. They delete no
instruction of their own: the prefix (`SafeContinuation` or CCI with `intercepted`), `S'`,
the test and the probe stay in `kir_of`, and the AST fold drops them, since kotlinc
re-inlines the builder and regenerates them (a builder point in a machine deletes what any
point deletes). kotlinc's builder lambdas are inline and `crossinline`, run synchronously and
hold no suspend call, so moving a statement that does not mention `K` across the lambda's
start changes neither behaviour nor re-lowering while "only `r` leaves" holds; the first
statement that mentions `K` lies in `R`, because Kotlin source cannot name `K` outside a
builder except as `coroutineContext`. Printing: the call is a suspend call of the top-level
library function with a trailing lambda; the parameter is the debug name of `K` (or of `s`
or its `CancellableContinuation` cast alias) when it is live in `R` and is not `$completion`
or `uCont$iv`, else `cont` made unique by the local namer, never `it`; `<T>` is always
printed: in tail position the function's metadata return type, at a point the type of the
one `check-cast` of `phi(r, $result)` at `L_j` or `Any?` (two different casts refuse;
`Nothing` when `L_j` throws `KotlinNothingValueException`, which the named-function row
drops); the body's value is a single expression or a local assigned on every path
(`val r: Any?; ..; r`). The fold is anchored at the probe test, runs on `invokeSuspend` before
the suspend-lambda fold (which turns `this` into the scope receiver, where a `K` `this` must
become `c`), drops the dead debug aliases of `K` before the tail (d8's `.restart local`
copies in a catch block included), and folds anonymous classes of the body inside the
lambda. A site whose plan check held and that no fold rewrote is `kotlin: plan mismatch:
builder tail not folded`. Each row logs its rewrites under its own name.

**Scope.** In K4, `suspendCancellableCoroutine` and `suspendCoroutineUninterceptedOrReturn`
fired only in a suspend function without a continuation class whose tail is the builder,
with use (a) `return r`, and with their roles resolved by name or reference. The
fallback-reduction stage (Wave 3) widened them, under the same conditions:
- the roles also resolve by shape on R8-renamed kotlinx (§2.2: CCI, `CancellableContinuation`,
  `initCancellability`, `getResult`, the probe tie-break, and `intercepted` and the probe
  matched by alias set through the superclass chain; the same alias rule serves
  `suspendCoroutine`);
- the rows fire at a point of a named machine and inside a suspend lambda's `invokeSuspend`,
  with or without a machine;
- use (b) is accepted in a function without a machine, including a function that returns
  `Unit` after the builder's tail-call check (a Unit tail). There
  `invert_tail_call` deletes the check (`ExitTest`) and its sentinel `S''`, so the
  completion's uses are checked on the IR before inversion, against the accepted
  `BuilderSite`.

On mobywatel the rows now rewrite `suspendCancellableCoroutine` 10 times and
`suspendCoroutine` once, with no refusals, and no `.kt` file names the CCI class `Lju/p;`;
`coroutine: kotlinx builder` remains for 11 units whose kotlinx bodies match no row. The
builder call prints as a `SynthCall` with the qualified top-level name, and a body sentinel
as an `ExternField` of the `IntrinsicsKt` facade; the printer prints both as imported
top-level names.

**Try ranges and loops.** Neither is refused. kotlinc splits each try range around a point
(prior art §2.1); after the deletion, the halves cover remaining blocks with the same
handlers, or with handler blocks that differ only in the copies d8 placed for their phis,
and the structurer forms the `try` regions as it does for any input. Where the halves end up
as two `try` statements with equal clauses, the tidy row "adjacent try statements" of
`docs/DECOMPILE.md` §8.1 merges them under its own condition. A loop whose resume edge entered
its body (two entries, irreducible) is reducible once that edge is deleted.

**Names.** A spilled local takes its name from `@DebugMetadata`'s `n` at the index whose `s`
names its field, when the annotation survives; the function's name in `m` and class in `c`
appear only in the comment the step adds when it refuses. A suspend lambda's parameter takes
`n`'s name for the field `create` stores it into.

**Java target.** The step never runs for a Java unit: Java has no form for a suspend call, and
the machines print as today (§11, D4).

**Refused machines in a Kotlin unit.** `ContinuationImpl` and `SuspendLambda` are internal to
the standard library, so a continuation or suspend-lambda class has no Kotlin form (§5.2), and
a machine the step refuses cannot print as Kotlin: the unit falls back to Java (§6.2, reason
`kotlin: java fallback: coroutine: <refusal>`), as the user decided (§11, D3 (i)). The plan
decides it (§1.2), so the unit is Java from the start. No Kotlin unit prints an uninverted
machine; the AST rows check this rather than trust it. In a Kotlin unit, a continuation
class hidden with a single owner function that ends at a fallback tier is recorded as `owner
at a fallback tier: hidden with it`: `sync_continuation_hide_reasons` reconciles the hide
reasons against the owners' tiers after legalise, `verify_kotlin_method` and
`check_kotlin_with_fuel`, running that work on capped sub-budgets charged to the unit's fuel
and failing closed (every tracked continuation counted as owned by a fallback-tier function)
on any budget miss; the census then counts it as not rewritten (§6.3). A suspend lambda
whose creators all print at a fallback tier is hidden with them (census: not rewritten); one
whose `invokeSuspend` dropped to a fallback tier folds with that stub as its body; any other
refusal of the suspend-lambda row is `kotlin: plan mismatch: <reason>`, and on its second
consecutive round the lambda folds with a bytecode-tier stub body (`throw
UnsupportedOperationException("dex-rs: ..")`, or `throw null` when the program interns no
such exception). The row retargets `$default` `SynthCall`s built against the lambda class to
the creator's class, and retypes expressions typed as the lambda class to the literal's
function type. A metadata-suspend function of a Kotlin unit left without `suspend` is
`kotlin: plan mismatch: suspend function without a suspend form`. A plan mismatch drops the
method to the bytecode tier (§6.2).

Verifier: canonicalise (`docs/VERIFY.md` §6). The original side gets the recorded deletions,
and the verifier checks (E2) and (E4) itself (a CFG fact and an `xrefs` fact, neither of which
uses the recogniser), checks that every deleted instruction of a remaining block is of a
deletable kind for the roles, and then compares the rest with the re-lowered Kotlin, each
suspend call lowered to a call with the continuation placeholder as its last argument.
Builder sites are recorded on the plan (`coroutines::builders::BuilderSite`), not in
`Inversion`; `docs/VERIFY.md` §6.1 states what the verifier checks for them.

### 4.3 Lambdas, references and SAM conversions

Volume: 24,103 one-method synthetic classes of d8 and R8 (22,275 printed today as member
classes), 628 `Lambda` subclasses, 278 function references (332 callable references), 2,021
lambda-like classes with metadata, 8,186 suspend lambdas (§4.2). No invokedynamic in either
application (survey §3.1).

| pass | shape | exact when | rewrite | refused |
|---|---|---|---|---|
| Kotlin lambda | the `docs/DECOMPILE.md` §8 lambda row's shapes (d8 classes, R8 lambda groups, `$r8$lambda$` forwarders), folded by that row into an `ExprKind::Lambda` whose implementation method is a static or instance method of the unit's classes | the Java row's conditions; the lambda's interface is a `FunctionN` role (Kotlin function type) or a SAM interface (a Java interface with one abstract method, or a `fun interface` by metadata); the implementation method's Kotlin parameter and return types are the function type's (boxing and unboxing between the interface's `Object` signature and the implementation's typed one only, `checkcast` to the parameter type included) | `{ a: A, b: B -> body }`, parameter types printed only where Kotlin inference would not give the same ones; a trailing `return Unit` dropped (§4.1); a single parameter named `it` only when it has no name from §2.4 | an implementation method called elsewhere (it prints as a function and the lambda as a reference to it, `::name` only under the reference row) |
| captured `var` | a `Ref` role box created in the enclosing body, its `element` set right after creation, used only through `.element` reads and writes in that body and in the bodies of lambdas or object expressions it is captured by | every use of the box is such a read or write, or a capture by a lambda creation; the box is created once on every path to its uses | a `var x` (the element's Kotlin type) read and written directly; the box creation and its captures dropped | a box stored into a field, passed to a call, or compared |
| class lambda | a class extending `Object` (kotlinc 2.x) or the `Lambda` role (`-Xlambdas=class`, LV < 2.0) implementing one `FunctionN` or SAM interface, whose constructor only stores its parameters into synthetic final fields and calls the superclass constructor (`Lambda(arity)` with the constant arity of the interface), with one typed `invoke` and a bridge `invoke(Object..)` that only casts and forwards, created at one site, or held in a `static final INSTANCE` read at one site | the bridge only casts and forwards; no other member; the arity constant equals the interface's | as the Kotlin-lambda row | an `INSTANCE` read at more than one site (a literal at each site would create several objects where the original shares one) |
| function reference | a class extending a `FunctionReferenceImpl`-role base (`FunctionReferenceImpl`, `AdaptedFunctionReference`, `FunInterfaceConstructorReference`, `PropertyReference*Impl`), constructed with `(arity, [receiver,] owner Class, "name", "jvmSig", flags)` constants, or its `INSTANCE` | the `"name"` and `"jvmSig"` strings name a method or property of the owner class that resolves in the program or the class set, whose printed name is `name`; the bound receiver, if any, is evaluated once at the creation | `::name`, `Owner::name`, `receiver::name`, `::Owner` for a constructor | a reference whose strings do not resolve (R8 rewrote the member's name but not the strings: the class prints in its JVM form) |
| SAM form | a lambda whose interface is a SAM | the printing condition of §5.6 (SAM arguments) | a bare lambda where the slot's type is the interface and the callee is a Java method or takes a `fun interface`; `Runnable { .. }` (the interface's constructor form) elsewhere | a callee with another overload of the same arity that accepts a lambda at that position: the SAM-constructor form `Callable { .. }`, which fixes the interface |
| object expression | an anonymous class (the `docs/DECOMPILE.md` §8 anonymous-classes row) | that row's conditions | `object : Super(args), I { .. }` | an anonymous class whose captures are not effectively final |

Compose's restart lambdas (`updateScope { c, _ -> .. }`) are lambdas of this section; §4.4
decides how their body prints.

The creation-site fold (captures, `INSTANCE` sharing, the single-site rule) is one function,
`pass/lambdas.rs`'s `pub(crate) fn fold_at_site`, whose signature K1 fixes and K3 fills;
§4.2's suspend-lambda row calls it too.

**Helper inlining** (fallback-reduction stage; `inline_nested_lambda_helpers`,
`try_inline_helper_into_klambda`, `inline_helper_into_method_forwarder`,
`inline_static_suspend_lambda_creators`, `fold_d8_lambda_with_static_helper`). A static
helper `O` (called directly or through a synthetic forwarder `M -> O`, §4.2's nested-lambda
rule) is inlined into a `KLambda` or a d8 SAM forwarder whose body is
`D1..Dk; [return] [casts or box] O(args); [return Unit]` when:
- the statements `Di` are kept verbatim and in order (none dropped or duplicated);
- the arguments are evaluated once, in order: a non-stable argument (a call, a field read, a
  cast) is bound to a temporary; only a local, `this` or a literal is substituted, and only
  for a parameter `O` never writes; arguments are never resolved through aliases;
- a lambda parameter becomes `O`'s (retyped to `O`'s parameter type) only when the body is
  the bare forwarding call, its conversions are this section's (a cast to `O`'s own
  parameter type, unboxing) applied in parameter order, every earlier argument is stable,
  and no other argument mentions that parameter;
- a discarded call value needs a `void`/`Unit` `O`, and a result cast that is peeled must be
  to a known supertype of `O`'s return type.

A single-site, unhidden d8 lambda whose SAM method only casts and forwards to `O` (every `Di`
a conversion alias read by an argument, parameters converted in order, casts to `O`'s
parameter types) folds at its creation site with `O`'s body as the lambda body. `O` is hidden
once nothing references it. Any other shape keeps the call.

Verifier: regenerate. A Kotlin lambda over a d8 class lowers to the creation the fold
recorded (`new C(captures)`, with `C` and the forwarder id carried in the node's `origin`, §8), and
the lambda body lowers back into the implementation method, compared with its `ir_of`
(`docs/ARCHITECTURE.md` §4.10: lambda bodies back into their methods). A captured `var`
lowers to the `Ref` box and `.element` accesses.

### 4.4 Compose

Volume: 19,975 methods take the Composer, 68,857 invokes on it, 3,025 restart groups, 8,928
trace blocks, about 4,000 `$changed` mask computations, 3,028 `updateScope` tails, 250
`ComposableSingletons` holders. hink has none. The Compose compiler plugin writes this code;
its keys, stability bits and group structure depend on facts the source does not hold
(prior art §15.4), so removing it cannot be exact against re-lowering without the plugin's
analysis.

A *composable* is a method whose metadata `JvmMethodSignature` has a parameter of the
Composer role (§2.2) that its `KmFunction`'s value parameters do not account for (the Composer
and the `$changed` and `$default` masks after it, which `KotlinDecl` lists as synthetic slots,
§2.3). Its metadata hides those parameters from every Kotlin caller: kotlinc 2.4.21 without
the plugin rejects `Leaf(name, c, 0)` against `@Composable fun Leaf(s: String)` ("too many
arguments") and compiles `Leaf(name)` to `Leaf(String)V`, which does not exist. So a
composable has no plain Kotlin form, and a unit that declares or calls one prints either with
its Compose boilerplate elided or as Java.

By default (§11, D5) the rows below elide it: a composable prints as its `@Composable` source
form, which kotlinc recompiles with the Compose plugin (§10.2). The rows apply in the same way
to the block method of a composable lambda: the implementation method of the block's lambda
class, whose parameters end in the Composer and an `int` mask (`User$lambda$0(String,
Composer, int)` for `Box { Leaf(s) }`), which the plugin compiles with the skip and trace
scaffolding and no restart group (checked). Elision cannot be exact (the
plugin's keys and stability bits are not in the source), so the "exact when" column of these
rows states the condition the verifier's canonical check relies on, every method they change
is marked `/* dex-rs: Compose boilerplate elided */`, and it is verified by canonicalisation
only (`docs/VERIFY.md` §6.3), never as exact. A unit with a composable that the rows do not
elide completely (the signature row refused, which includes any use of the Composer or a mask
that no row takes, a `remember` key test that the `remember` row cannot map to a key and a
`key` block the movable-group row refuses among them), with a composable call the
composable-call row refuses, or naming a singleton holder the holder row refuses, falls back
to Java (§6.2, reason `kotlin: java fallback: compose: <refusal>`). The plan decides this
through `compose::plan_check` and `compose::holder_plan_check` (§6.2) over `ir_of`, so the
unit is Java from the start, and a Kotlin unit that calls a composable of a Java unit falls
back with it.

The elision of a method is computed at the IR level by one function, `compose::elision(cx, m,
ir) -> Result<ComposeElision, KotlinRefusal>` in `pass/compose.rs`, a pure function of `ir_of(m)`,
the runtime map, the plan facts and the languages `cx` gives. Its result is the method's
`ComposeElision` record (§8): the deleted edges `E_d`, blocks `B_d` and instructions `I_d` of
`ir_of(m)`, each instruction with its role, and the restart tails. `compose::plan_check` calls
it in the plan. The unit's rows call it again on the same `ir_of(m)`, with a `PlanCx` over the
final languages, which the last round of §1.2's repetition also used, so the record is the
plan's (a plan that keeps the record, as §3.1 keeps the step's results, gives the same answer).
The rows then remove exactly the AST nodes whose provenance is `(m, at)` of an instruction of
`I_d`, the statements of the blocks of `B_d`, and the branches whose tests `I_d` defines;
they store the record in `MethodAst::compose`, which the verifier reads (`docs/VERIFY.md`
§6.3). For a composable, `kir_of` is `ir_of` (a composable is never a state machine), so the
AST's provenance and the record name the same instructions.

The `$changed` *slot* of a parameter is its index in the plugin's slot order: `context
parameters -> extension receiver -> value parameters -> dispatch receiver (this)` (each
receiver takes a slot; settled in K3 on kotlinc 2.4.21 + compose-compiler-plugin + runtime
1.7.6, §9). Slot `n` occupies bits `3j + 1 .. 3j + 3` of `$changed_w`, the `w`-th `$changed`
parameter, with `w = n / 10` and `j = n % 10`; `$dirty_w` is the value the method builds from
`$changed_w` and the `changed` tests (the plugin's `$dirty`, `$dirty1`, ..). The `$default`
bitmask indexes value parameters only, skipping context parameters and the extension receiver.

With `--compose-plain` (`DecompileOptions::compose_plain`, `KotlinOptions::compose_plain`)
no row of this section runs except the stability row's plain form, and every unit that declares or calls a composable prints as
Java (reason `kotlin: java fallback: compose`): Java calls the JVM signature directly, so
that output is exact.

| pass | shape | exact when | rewrite | refused |
|---|---|---|---|---|
| composable signature | a method whose parameters end in `[X, int+, int*]` with X the Composer role, the `int`s being `$changed` (one per 10 slots of real parameters and receivers) and `$default` (one per 31 defaulted parameters, present only when the metadata or the body shows defaults) | the counts agree with the real parameters (the metadata's value parameters plus receivers); `compose::plan_check` holds for the method (§6.2), which requires every use of X and the masks to be one of the rows below | `@Composable fun F(real params)` (`KFlags::composable`, §8), defaults from the defaults row | a count that disagrees |
| restart group | `c = c.startRestartGroup(KEY)` first, and at each exit `c.endRestartGroup()?.updateScope(lambda)` (kotlinc puts the tail before every `return`, each with its own restart lambda: `@Composable fun Early(s: String) { if (s.isEmpty()) return; Leaf(s) }` has two, `Early$lambda$0` and `Early$lambda$1`, checked), each lambda calling `F` back with its captured arguments, `c` and `updateChangedFlags(changed \| 1)` | KEY is the same constant in the restart and trace calls; each lambda has exactly that body: the d8 class of the lambda (or R8's lambda-group case) whose `invoke` calls, directly or through one private static synthetic implementation method `F$lambda$n`, `F` with the captures in order, the Composer argument and `updateChangedFlags($changed \| 1)` (and the captured `$default`), then returns `Unit`; the class and the implementation method are named by nothing else | all removed; each restart lambda's class and implementation method hidden (`KotlinHide::ComposeRestart`) | a body that uses `c` after an `endRestartGroup` |
| skip | `$dirty` built from `$changed` and `c.changed(p)` / `changedInstance(p)` tests per parameter, then `if (($dirty & M) != V \|\| !c.getSkipping()) body else c.skipToGroupEnd()` (the form the 2.4.21 plugin emits against runtime 1.7.6, which lacks `shouldExecute`), or the `if (c.shouldExecute(($dirty & M) != V, $dirty & 1)) body else c.skipToGroupEnd()` form of later runtimes | `$dirty` and the tested values are used only by these tests, by the trace call, by the intrinsic tests of the `remember` row and as the `$changed` arguments of composable calls in the body; the skipping branch is only `skipToGroupEnd()` | the tests removed; the body unconditional | a `$dirty` bit read by user code |
| trace | `if (isTraceInProgress()) traceEventStart(KEY, $dirty, -1, "pkg.Fn (File.kt:N)")` and the matching `if (isTraceInProgress()) traceEventEnd()` | the string's last segment before the parenthesis equals the function's Kotlin name, or names it when obfuscated (the string then names the function in the comment) | removed | none |
| defaults group | `if (($changed & 1) == 0 \|\| c.getDefaultsInvalid()) { defaults }` between `startDefaults` and `endDefaults`; or, without a group, each `if (($default & b) != 0) p = e` at the start of the non-skipping branch (the 2.4.21 plugin's form for `n: Int = 3`, checked), with `$dirty`'s bits for `p` set from `$default` | each default assignment reads only earlier parameters, constants, statics and composable calls | the default expressions move into the parameter list | a defaults group with other statements |
| `remember` | `v = c.rememberedValue(); if (invalid \|\| v == Composer.Companion.getEmpty()) { v = calc; c.updateRememberedValue(v) }`, with `invalid` absent (`remember { calc }`) or an OR, in evaluation order, of *key tests*: a *keyed test* `c.changed(k)` or `c.changedInstance(k)`, which the 2.4.21 plugin emits for a key that is not a parameter or is an unstable parameter, or an *intrinsic test* `($dirty_w & (7 << s)) == (2 << s)` with `s = 3j + 1`, `0 ≤ j < 10`, which it emits for a key that is a stable parameter of the composable (`remember(m) { .. }` with `m: Model` a parameter gives `($dirty & 14) == 4`, checked) | each keyed test's `k` is its key; each intrinsic test names slot `10w + j`, which is the slot of a real parameter (a value parameter or a receiver) of the composable, and that parameter has no default (the plugin assigns a parameter only in its default block, so the key's value is the method's parameter value wherever the test stands); `calc` reads no `$dirty` bit and no mask. The intrinsic test is mapped back as decided (§11, D10): the canonical check of `docs/VERIFY.md` §6.3 compares the printed keys, a parameter among them, with the tests | `remember(k_1, ..) { calc }`, the keys in the order of their tests: a keyed test's `k`; an intrinsic test's parameter by its printed name, `this` for a receiver (`this@C` for the dispatch receiver of a member extension) | an intrinsic test of another form (another mask or compared constant, the `Uncertain`-state form of a body that cannot skip), one whose slot is no real parameter, or one naming a defaulted parameter: the signature row refuses and the unit is Java (`compose: remember: <what>`) |
| replace group | `c.startReplaceGroup(KEY)` .. `c.endReplaceGroup()` (or `startReplaceableGroup`/`endReplaceableGroup`) paired on each path through a conditional region; the 2.4.21 plugin brackets each branch of an `if` that holds a composable call so, an empty branch included (checked) | every start has one end on each path from it, in the same branch, with only the region between | both removed | a start without its end on some path |
| movable group (`key`) | `c.startMovableGroup(KEY, o)` .. `c.endMovableGroup()`, which `key(k) { .. }` compiles to (checked), `o` being the boxed value directly for 1 key, `c.joinKey(a, b)` for 2 keys, or a left-nested `joinKey` tree with leaves left-to-right and primitives boxed for 3+ keys (settled in K3, §9) | `KEY` is a constant; the start has one end on every path from it, in the same branch, with only the block's region between, and no `return`, `break` or `continue` leaves the region; the `joinKey` results are used only by the tree and the start; the block's value is unused | `key(k_1, ..) { body }` (`Stmt::ComposeKey`, §8, decided §11, D12), the keys the tree's leaves in order; the start, the end and the `joinKey` calls removed | an early `return` inside `key` (emits `endMovableGroup()` before returning) or other exit from inside the region, a used value, a start without its end on some path: the unit is Java (`compose: key: <what>`) |
| composable lambda | `rememberComposableLambda(KEY, tracked, block, c)` / `composableLambda(c, KEY, tracked, block)` / `composableLambdaInstance(KEY, tracked, block)`, `block` the creation at that one site of a lambda class of §4.3; or a getter call of a singleton holder (the next row) | `KEY` and `tracked` are constants (they have no source meaning, prior art §15.4); the creation has no other use | the block as a `@Composable` lambda (`KLambda::composable`, its `origin` the block's class), folded by §4.3's `fold_at_site`; the wrapper call removed | none |
| composable lambda (bare) | `C.INSTANCE` or `new C(captures)`, `C` a lambda class whose bridge boxes its typed method's result into a value class (`@Composable () -> Color`: `invoke-<hash>` returns the `long`), with no factory call around it | `C` is created at one site of its unit and holds nothing but the captures | the typed method's body as a `@Composable` lambda, each result boxed by the bridge's `box-impl` (`origin` `KotlinClass`: the verifier lowers its creation as any lambda's) | none; a class that does not fold prints its typed method with the `Composer` parameter when that calls no composable |
| singleton holder | the plugin's `ComposableSingletons$<File>Kt` (prior art §15.1), by shape: a `k = 3` (`SyntheticClass`, not `k = 1` `object`) class in its own `UnitId` in the same package and `.kt` `SourceFile`, whose fields other than `INSTANCE` are each set once in its `<clinit>`, after `INSTANCE`, by `composableLambdaInstance(KEY, tracked, new C())` followed by `Op::CheckCast` to `FunctionN` before `sput-object` with `C` a lambda class of §4.3 that captures nothing, and whose methods other than `<clinit>` and its constructor each only return one of those fields (the *getters*) (settled in K3, §9) | every getter is called at exactly one site (`xrefs`, with `StagePlan::added_refs`), on `INSTANCE`, in a method of a unit of the holder's file group (§1.3) that the plan makes Kotlin; nothing else names the holder or its fields | each getter call prints as the composable lambda of its block class `C` (the previous row); the holder is hidden (`KotlinHide::ComposeSingletons`) and prints nothing, since the plugin writes it again from the printed lambdas, under the same name, for the same file; a unit holding only the holder prints no text | a getter called at no site or at several, a site in a Java unit or in another file group: the holder's unit and every unit naming it are Java (`compose: singletons`), since a printed holder would clash with the one the plugin writes |
| composable call | a call whose last arguments are `c`, the `$changed` mask expressions and, for a callee with defaults, its `$default` masks; or `invoke` of a `Function` family interface on a value whose Kotlin type is a function type the metadata annotates `@Composable` (`KmType::annotations` holds `androidx/compose/runtime/Composable`), with `c` and the boxed mask (`Integer.valueOf`) as its last arguments (`content()` for `content: @Composable () -> Unit` compiles so, checked) | the callee is a composable (by metadata, a program method in a unit the plan makes Kotlin or a `--kotlin-lib` declaration), or the value's type is such a function type; each `$default` mask is a constant (indexing value parameters only, skipping context parameters and extension receiver), and each omitted defaulted argument passes the zero value of its JVM type (settled in K3, §9) | the call without the Composer and masks and without the arguments whose `$default` bit is set (`KCall::composable`, its `args` the others; for a function value, the invocation `content()`, whose `KFunType::composable` is set) | a callee that is not a composable by metadata, or lies in a Java unit; a `$default` mask that is not a constant: the unit is Java |
| stability field | a `public static final int $stable` field, in a class with metadata, that the metadata does not name, never written or written once in `<clinit>` by a constant (or with that constant as its DEX static value); the plugin adds it to every public class of a module it compiles, composable or not (`class Model(val name: String)` gets `$stable` never written, `class Unstable(var x: Int)` gets `$stable = 8` in `<clinit>`, checked) | under elision (the default): the unit is compiled with the plugin, which writes the field again with the stability it infers | under elision: hidden (`KotlinHide::ComposeStability`), listed in the report as a Compose regeneration; the class's methods are not marked, since the field is not code. Under `--compose-plain` (no plugin): printed as `` const val `$stable`: Int = v `` in the class's companion object (one added when the class has none, an addition §5.2 allows), which kotlinc compiles to a `public static final int $stable` field of the class with that constant (checked) | under `--compose-plain`, a `$stable` written by anything but one constant: the unit is Java (reason `compose`) |

**Design decision (Compose 1.8+, closed 2026-12-08).** Inlined `@Composable inline`
UI functions (`Column`, `Row`, `Box`, `Layout`) emit direct non-boilerplate `Composer` calls
(`getInserting`, `getApplier`, `createNode`, `startReusableNode`, `useNode`, `endNode`,
`consume`, `apply`) in ~85% of mobywatel restart groups (`686` first-reason / `1,119`
multi-reason fallback units under §6.2(e) and `docs/VERIFY.md` §6.3 check 2), and
strong-skipping `remember(p)` emits 2/3-way boolean phis over `$dirty` (`173` first-reason /
`367` multi-reason fallback units). For v1, §6.2(e) and `docs/VERIFY.md` §6.3 stay strict
(Compose 1.7.x exact group-stack elision); extending to Compose 1.8+ group shapes is tracked
as a post-Phase-4 enhancement (`docs/ROADMAP.md`, Phase 4 item 7).

Verifier: canonicalise, with the checks of `docs/VERIFY.md` §6.3: `remember` keys, `key`
blocks and composable lambdas compare through the pseudo-instructions `RememberKeys`,
`MovableKeys` and `ComposableLambda`, and the restart lambdas and singleton holders are hidden
members accepted (canonical). The stability field is not code; the declarations oracle lists
it (§10.4). With `--compose-plain` no other Compose code reaches a Kotlin unit.

### 4.5 Default arguments

Volume: 1,778 `$default` bridges (139 still named so) and 1,472 `$default` constructors;
`copy$default` in 138 classes. hink has 3. Prior art §5.

| pass | shape | exact when | rewrite | refused |
|---|---|---|---|---|
| `$default` function | a static synthetic method whose parameters are `[receiver] [extension receiver] p_0..p_n-1 mask_0..mask_m-1 Object`, `m = ceil(n / 32)`, whose body is, in order of `i`, zero or more blocks `if ((mask_(i/32) & (1 << (i % 32))) != 0) p_i = e_i`, optionally preceded by `if (handler != null) throw new UnsupportedOperationException("Super calls with default arguments not supported in this target, function: <name>")`, then one call of a method `f` with the descriptor minus the masks and the handler, passing the receivers and the `p_i` in order, whose result it returns | each `e_i` reads only `p_j` with `j < i` (assigned or not), the receivers, constants, statics and calls of such, and is printable at `f`'s declaration; the super-call check is present exactly when `f` is a non-final member (kotlinc emits it then); `f` prints in a Kotlin unit | `f`'s declaration gets `p_i: T = e_i` for each block; the stub is hidden once no printed body calls it | an `e_i` reading a later parameter or a local; R8 output where the stub's body was merged or outlined |
| `$default` call | `f$default(args, mask, null)` where the stub is folded, each mask a constant, each argument at a set bit a constant `0`, `false` or `null` with no effect | the masks are constants; the placeholder arguments have no effect | `f(args)`: arguments at set bits omitted; when an omitted parameter precedes a passed one, the passed ones after it are written as named arguments in parameter order (Kotlin evaluates arguments in the order written, which is then the original order); a call of a `$default` constructor prints `[outer.]T(a, name = b)` through `KNew` (§8), which records the real constructor and the stub (on mobywatel 4,783 rewrites; the refusal `no AST form for named constructor default arguments` is gone) | a mask that is not a constant (left as the stub call, and the stub prints); a call whose placeholder has an effect |
| `$default` constructor | a synthetic constructor `(params.., int.., DefaultConstructorMarker)` whose body is the same default blocks followed by `this(params in order)` | as for functions; the marker is the role's type and every creation passes `null` for it | the defaults move into the target constructor's parameters; creations as the call row | as for functions |
| marker accessor | a synthetic constructor `(params.., DefaultConstructorMarker)` with no `int` before the marker, whose body only calls `this(params in order)` (kotlinc's accessor for a private constructor, prior art §5.3) | every creation passes `null` for the marker | creations call the target constructor; the accessor hidden | none |
| `@JvmOverloads` | public methods (or constructors) whose body only calls `f$default` (or the `$default` constructor) with their parameters and a constant mask selecting the parameters they omit | with `d` the number of defaulted parameters, there is exactly one overload for each `j` in `1..d`, omitting the last `j` defaulted parameters and keeping every parameter without a default (kotlinc removes defaulted parameters from the right: `ovf(a: Int = 1, b: Int, c: Int = 3)` gives `ovf(int, int)` and `ovf(int)`) | the overloads hidden; `@JvmOverloads` on `f`; on a primary constructor `class X @JvmOverloads constructor(a: Int = 1)` (`PrimaryCtor::jvm`, §8; mobywatel 113, which K2b refused for want of the form) | an overload missing or extra |

Composables' defaults are §4.4's. Verifier: regenerate (the stub from the printed defaults by
kotlinc's rule, compared with the stub's `ir_of`; each call to `f$default` with its mask and
placeholders).

### 4.6 `when`

Volume: 1,258 `$WhenMappings` classes (1,062 with metadata), 8,529 `[E.X.ordinal()]` index
uses and 7,678 `NoSuchFieldError` catches in their initialisers, 3,023 sealed types; hink 14
mappings. Prior art §6.

| pass | shape | exact when | rewrite | refused |
|---|---|---|---|---|
| enum `when` | `switch (M.$EnumSwitchMapping$n[e.ordinal()])` through a mapping class `M` (static synthetic `int[]` fields; `<clinit>` creates each with `E.values().length` and fills it with `try { map[E.X.ordinal()] = k } catch (NoSuchFieldError) {}` per entry), recognised by that shape and the k = 3 metadata or the synthetic flag, never by the `$WhenMappings` name | the map's `<clinit>` has that shape for every entry and every case key is mapped; `M` is read only by such switches; the subject `e` is read once; the subject prints with a non-null type, or as `e!!` (whose check is the dereference's, §3.3), so that a null `e` throws the same `NullPointerException` from `ordinal()` that the original raises, unless the original has kotlinc's null branch for a nullable subject (`e == null ? -1 : M.map[e.ordinal()]`), which then prints as the `null ->` arm | `when (e) { A, B -> .. null -> .. else -> .. }`; `M` hidden once no printed body reads it; a table that stays prints as an `object` (§5.2), `private` when only its enclosing class reads it | a key mapped by no entry; a map read elsewhere; a nullable printed subject without the `-1` branch that cannot print as `e!!` |
| enum `when`, raw | `switch (e.ordinal())` (R8's rewrite) | the `docs/DECOMPILE.md` §8 enum-switch row's condition (every key the ordinal of one constant) | as above | as that row |
| exhaustive `when` | an enum or sealed `when` whose `default`/`else` arm is only `throw new NoWhenBranchMatchedException()` (by the class's name, or a class extending `RuntimeException` whose every construction in the program is either without arguments in an exhaustive `when`'s default or the inlined lateinit throw of §2.2, since R8 merges the two exception classes when the stdlib is program input) | every constant, or every sealed subclass by metadata `sealedSubclasses`, has an arm | `else` dropped; the `when` prints as an expression where its value is used | a hierarchy closed in the program but not `sealed` (kotlinc rejects the `when` without `else`): the `else -> throw ..` arm stays |
| string `when` | kotlinc's single `hashCode()` switch whose buckets test `equals` against constants and jump to the arm bodies, with a null test before it when the subject is nullable, or an `equals` chain below three arms | every `equals` compares the same subject with a constant whose `hashCode()` is the bucket's key; the subject is evaluated once | `when (s) { "a" -> .. }` | a bucket comparing two subjects |
| type `when` | an `if (x instanceof A) .. else if (x instanceof B) ..` chain on one subject, or `areEqual(x, O.INSTANCE)` arms for objects | the subject is a stable value (§4.13) not assigned in the chain; each arm's tests are on the subject only | `when (x) { is A -> .., O -> .. else -> .. }` | a chain mixing subjects (prints as `if`/`else if`) |
| subject-less `when` | an `if .. else if ..` chain of three or more arms | always (a printing choice) | `when { c1 -> .. c2 -> .. else -> .. }` | none |
| `when` on Int | a `switch` on an `int`, or kotlinc's comparison chain on one subject | always | `when (i) { 1, 2 -> .. in 3..5 -> .. }`; keys print as a key list `3, 4, 5`, and as a range only where the original compares the range (`x >= a && x <= b`), since kotlinc compiles `in a..b` to that comparison pair, not to a switch | none |

Fallthrough between `when` arms does not exist in Kotlin; §5.5 handles a `switch` with
fallthrough. Verifier: regenerate (the mapping read, `ordinal()`, the hash switch and the
`NoWhenBranchMatchedException` default from the printed `when`).

### 4.7 String templates

Volume: about 79,364 literal `+` concatenations printed today in mobywatel (1,551 in hink);
the Java pipeline already folds 92% of the `StringBuilder` chains (survey §3.3); 14
`stringPlus` calls in hink.

| pass | shape | exact when | rewrite | refused |
|---|---|---|---|---|
| template | a `+` chain the `docs/DECOMPILE.md` §8 string-concat row produced, whose leftmost operand is a `String` | that row's conditions, and the operands are evaluated in the printed order (d8's hoisting of every operand before `new StringBuilder` is that order, prior art §7); the chain's shape is the unit's string-concat mode: every operand evaluated before `new StringBuilder` (`indy` mode, the default at `-jvm-target 9` and above, desugared by d8) or each operand appended as it is evaluated (`inline` mode, `-jvm-target 1.8`, common in Android modules), since the `toString` calls move with it (`"$a${b.append("y")}"` gives `"xxy"` inline and `"xyxy"` indy for `a = b = StringBuilder("x")`); the mode is recorded per Kotlin unit from the chains whose operands have effects, as the JVM-default mode is (§4.1); a unit with no deciding chain is recorded `Indy`, and one whose chains show both modes takes the mode of the majority of those chains, ties `Indy`; a chain of the other mode prints as its explicit `StringBuilder().append(..)` chain, which is exact in either; an operand whose Kotlin type is `Char` was appended with `append(C)`, a `Byte`/`Short` one with `append(I)` (no conversion is printed: the template appends the value as `Int`'s `toString`, which equals `Byte`'s) | `"text${expr}text"`, `$name` when the next literal character cannot continue an identifier; `$`, `"` and `\` in literal parts escaped | a `char[]` operand (as the Java row) |
| `stringPlus` | a call of the `stringPlus` role | always (`stringPlus` is `self + other`; kotlinc 2.4.21 compiles `a + b` to the concat chain, not to the call) | `a + b` with `a: String?` | none |

Verifier: regenerate (d8's desugared chain in the unit's mode, with the R8 variant's
first-constant fold as a canonical form, and a `stringPlus` role call equal to the chain of its
two operands, `docs/VERIFY.md` §3). In stage K1 `plan/languages.rs` defaults every unit's
`ConcatMode` to `ConcatMode::Indy`; stage K2b's template pass refines per-unit `Indy` vs
`Inline` detection from effectful concat chains.

### 4.8 Intrinsics

Volume: hink 529 intrinsics calls (205 `checkNotNullParameter`, 121
`checkNotNullExpressionValue`, 70 lateinit throws, 61 `checkNotNull`, 44 `areEqual`, 14 for the
pre-1.4 API, 14 `stringPlus`); mobywatel 0 null checks (R8 removed them, survey §3.1), 37,654
`areEqual` (30,587 inside `equals`, §4.11, and 7,067 elsewhere), 85 `compare`. R8's
replacement null checks: 2,039 unused `getClass()` calls in mobywatel and 363 in hink.

| pass | shape | exact when | rewrite | refused |
|---|---|---|---|---|
| parameter check | `checkNotNullParameter(p, "n")` (or `checkParameterIsNotNull`) of a parameter `p` at the start of the method, before any other effect, in parameter order | the declaration prints `p` non-null (by metadata) and is one kotlinc checks: not private (unless an operator), not synthetic, not a bridge or `@JvmStatic` proxy, not a suspend function (whose checks sit at the start of state 0 and are kept by the same row there), not an inline lambda, not an `-impl` method (prior art §3.2) | deleted; `"n"` names `p` (§2.4) | a check in a declaration kotlinc does not check: kept (it prints as the call) |
| R8 parameter check | an unused `p.getClass()` call on a parameter at the start, before any other effect | as the parameter-check row; the R8 build is shown by the runtime map (the `checkNotNullParameter` role is absent from the program) | deleted | as above |
| missing check | a parameter the declaration prints non-null where the original has no check (R8 removed it) | accepted and counted (§11, D6 (a)) | none needed: kotlinc adds a check the original lacks, which throws only when `null` reaches the parameter; counted as `param-check-added` | none |
| expression check | `checkNotNullExpressionValue(e, "..")` (or `checkExpressionValueIsNotNull`) directly after the call or field read that defines `e` | the printed expression has a platform type (a Java callee or field), is used in a position kotlinc checks (assigned to a declared non-null type, passed or returned as one), and the printer prints that position explicitly: a local as `val x: T = e` with the non-null type `T` (§5.3's untyped form is not used for it), an argument or a return directly; and kotlinc's message for the printed expression (the callee's name and `(...)`, trimmed to 50 characters by `trimForRuntimeAssertion`) equals the original string | deleted; kotlinc inserts it again for the printed platform-typed expression | a check after a Kotlin callee (a non-platform type): printed `e!!`; a message kotlinc would not write for the printed expression: kept as the call |
| `!!` | `checkNotNull(e)` (the one-argument role) | always | `e!!` | none |
| `areEqual` | a call of the `areEqual` role | the printed static types of the operands make kotlinc choose the role's `(Object, Object)` form (Kotlin's `==` on references compiles to it, prior art §3.2, but kotlinc picks the overload by the operands' static types): not both `Float`/`Float?` or both `Double`/`Double?` (otherwise one operand prints as `(a as Any?)`), and neither operand the `null` constant (the call is then kept, since `a.equals(null)` runs a user method, which a reference comparison with `null` would not); for two operands of one enum type `==` prints anyway and the verifier canonicalises (`docs/VERIFY.md` §3.14) | `a == b` (`a != b` for a negated test), an `ExprKind::StructEq` (§8); mobywatel 29,820 rewrites | an operand that is the `null` constant: kept as the call (`null constant operand`); operands that may both be floating point at run time: kept (`operands may be floating point`, 155 on mobywatel) |
| `areEqual` (IEEE) | a call of an IEEE `areEqual` overload (§2.2) | the printed operand types are the overload's (`Double?` or `Double`, `Float?` or `Float`) | `a == b` | operands printed with other types: kept as the call |
| non-null cast | `checkNotNull(x, "null cannot be cast to non-null type " + t)` (or R8's unused `x.getClass()` in its place, which keeps no message) directly followed by `check-cast T` of `x` | `t`, when the message survives, is kotlinc's rendering of the printed type `T` with its type arguments (`kotlin.collections.List<kotlin.String>`), and the printed `x` does not have a non-null Kotlin type (otherwise kotlinc emits no check) | `x as T`, an `ExprKind::NotNullCast` (§8; 0 candidates on mobywatel, whose `checkNotNull(Object, String)` is R8-renamed and unresolved); the check deleted (kotlinc's `TypeOperatorLowering.lowerCast` emits it again) | a message not of this form: kept as the call, the cast printed by §3.3 |
| `compare` | the `compare` role on `(II)` or `(JJ)` | always (kotlinc lowers `Int.compareTo` and `Long.compareTo` to it; checked with 2.4.21) | `a.compareTo(b)` | none |

lateinit throws are §4.9's. Verifier: regenerate (kotlinc's checks from the printed
declaration and expressions), with R8's conversions as canonical forms on the original side
(`docs/VERIFY.md` §3: a `getClass()` null check and the role call are the same check).

### 4.9 Properties and accessors

Volume: 75,269 properties in mobywatel's metadata, 282 lateinit, 1,693 const. Prior art §4.

| pass | shape | exact when | rewrite | refused |
|---|---|---|---|---|
| property | a `KmProperty` with its backing field and accessors resolved (§2.1), or, without a property in the metadata, a field with a getter `return this.f` (`return C.f` for static) and optionally a setter `[check;] this.f = p; return` | the accessors have the default shape (getter only reads, setter only stores, the parameter check of §4.8 allowed); the field is written only by the setter, the constructors and initialisers (and the class's own code when the property is private); in the class's own code every read and write uses the form kotlinc uses for the printed property (field access for a private property with default accessors, the accessor otherwise) | `val x: T` / `var x: T`; accessors and field hidden into the property; accessor calls print as property reads and writes (`o.x`, `o.x = v`); `private set` when the setter is private | a getter with any other code (it is a custom accessor, row below) |
| custom accessor | a `KmProperty` whose getter or setter has another body | the metadata marks the accessor non-default | `val x: T get() = ..` / `set(v) { .. }`, `field` for the backing field (`ExprKind::BackingField`, §8, valid only inside the property's own accessors) | a backing field that a constructor or initialiser also stores directly, where the printed store would run the custom setter (`backing field stored by a constructor`; checked by `verify_kotlin` as `BackingFieldAssignedInInit`); the remaining `custom getter references backing field` and `custom setter references backing field` refusals (14 and 44 on mobywatel); an accessor whose JVM name Kotlin cannot give (R8 renamed it and it is open or overrides), also where the class's own metadata omits the property |
| lateinit | a getter `if (this.f == null) throwUninitializedPropertyAccessException("x"); return this.f` (with R8's dead `return null` after the throw or not), or, where R8 inlined the role (§2.2), `if (f != null) return f; throw new X("lateinit property x has not been initialized")` with the message folded into one constant and `X` the role's inlined exception class, and a public field (kotlinc makes it so, prior art §3.2) | the metadata marks it lateinit, or the shape and the string `"x"` equal the property's name | `lateinit var x: T`; `this::x.isInitialized` (`::x.isInitialized` at top level; `ExprKind::IsInitialized`, §8) for a bare null test of the field in the class's own code outside its accessors | none |
| `const` | a static final field with a DEX static value and a `KmProperty` marked const | always | `const val X = v` in the object, companion or file; uses already inlined | none |
| `@JvmField` | a public field with no accessors and a `KmProperty` whose JVM flags mark it | always | `@JvmField val x` | none |
| top-level property | a facade's private static field with static accessors and its `<clinit>` initialisation | as the property row | top-level `val`/`var` with its initialiser | none |
| `$annotations` | a `static synthetic` method with an empty body named in the property's metadata as its annotations holder | always | hidden; its annotations print on the property | none |
| Java property syntax | a call `o.getX()` / `o.isX()` / `o.setX(v)` of a Java (non-Kotlin) method, or of a method of a unit the plan makes Java | kotlinc resolves `o.x` to it: a public instance getter without parameters returning non-void, named `get` + an uppercase letter (or `is` for boolean), and for a setter a `void` method with one parameter of the getter's type; no Kotlin member or extension named `x` in scope; and §5.6's field and name conditions (no accessible field `x` in the class of `o`'s printed type or its supertypes, which kotlinc would bind instead; `x` the name Kotlin derives) | `o.x`, `o.x = v` (a `PropertyRead` with `PropRef::JavaGetter`, §8) | a setter without a getter; a visible field of that name: printed as the call |

Verifier: regenerate (accessor calls from property syntax; the accessors from the property by
kotlinc's rule, compared with their `ir_of`).

### 4.10 Companions and objects

Volume: 1,783 companion objects, 7,845 objects and data objects by metadata (32 `Companion`
and 27 `INSTANCE` fields by name: R8 renamed the rest). Prior art §4.2.

| pass | shape | exact when | rewrite | refused |
|---|---|---|---|---|
| object | a class with metadata kind `object` (or a `static final` field of its own type set by `new Self()` first in `<clinit>`, its constructor private) | the self field is written only there | `object X { .. }`; `X.INSTANCE.m()` prints `X.m()`, `X.INSTANCE` as a value prints `X`; static backing fields of the object print as its properties; the private `()` constructor's `super(args)` prints as superclass delegation `object X : Super(a, b)` (`PrimaryCtor::delegation` printed with no constructor header, §8; also for data objects and companions) | a self field written elsewhere |
| companion | a nested class marked companion in the outer's metadata (or a nested final class whose constructors are only `()` private and `(DefaultConstructorMarker)` synthetic, held in a `public static final` field of the outer set by `new Companion(null)` in the outer's `<clinit>`) | the field is written only there; every backing field kotlinc moved to the outer class (prior art §4.2) is accessed only through the companion's accessors, through `access$get<X>$cp` accessors, or is a copied `const` | `companion object [Name] { .. }` inside the outer; moved fields print as its properties; `$cp` accessors and `@JvmStatic` proxies on the outer hidden; `Outer.Companion.f()` prints `Outer.f()` | a moved field read directly by another class (R8 inlined the accessor and publicised the field: printed `@JvmField` only when no accessor remains, otherwise refused) |
| `@JvmStatic` | in an object, a static method with a metadata function; in a companion, the instance method plus a static proxy on the outer whose body only reads the companion field and calls it | the proxy has exactly that body | `@JvmStatic fun`; proxy hidden | none |
| `init` | the `<clinit>` statements of an object after its property initialisers | they lie in `<clinit>` in source order | `init { .. }` blocks in place | none |

Verifier: regenerate (`INSTANCE` and `Companion` reads, proxies, `$cp` accessors from the
printed object).

### 4.11 Data and value classes

Volume: 12,428 data classes and 6,836 data objects; 12,662 classes with a data-class
`toString` literal; 255 value classes. Prior art §11, §12.

| pass | shape | exact when | rewrite | refused |
|---|---|---|---|---|
| data class | a class marked data in its metadata (or, without metadata, members of exactly kotlinc's generated shapes over the primary constructor's properties in order: `toString` `"C(a=" + a + ", b=" + b + ")"` with `Arrays.toString` for arrays, `hashCode` `h * 31 + ..` with `Integer.hashCode`, `Double.hashCode`, `x == null ? 0 : x.hashCode()`, `equals` identity, `instanceof`, fieldwise `areEqual`, `!=` or `Double.compare`; `componentN`; `copy` and `copy$default`) | every present generated member has exactly the generated shape over the primary constructor's properties in order; `componentN`, `copy` and `copy$default` may be absent (R8 removed them; kotlinc regenerates them, an addition no original caller can observe); `equals`, `hashCode` and `toString` may be absent only when the program creates no instance of the class (no `new` of it, no subclass), since otherwise the original uses `Object`'s and the regenerated structural ones are observable; a user-written member of a generated name stays printed | `data class C(val a: A, ..)`; the generated members hidden; property names from the `toString` strings when the metadata has none (§2.4) | a member of a generated name with another body |
| data object | an object marked data, with `toString` returning the constant name, `hashCode` a constant (`fqName.hashCode()`), `equals` `this == o \|\| o instanceof X` | those shapes | `data object X`; members hidden | other bodies |
| value class | the class marked value in the metadata with `@JvmInline`; one private final field; static `constructor-impl`, `box-impl`, `unbox-impl`, `equals-impl`, `equals-impl0`, `hashCode-impl`, `toString-impl`, virtual forwarders; members as statics with the unboxed receiver first, mangled `name-<hash>` | metadata types each mangled parameter as the value class, or the mangling hash recomputed for the candidate signature equals the name's suffix (prior art §11) | `@JvmInline value class M(val v: D)`; members as members; callers' `box-impl`/`unbox-impl` removed, `constructor-impl` calls as construction, mangled names demangled | a nullable value class over a primitive in a position that boxes it (stays boxed) |

Verifier: regenerate (the generated members from the printed declaration by kotlinc's rule,
compared with each present member's `ir_of`).

### 4.12 Delegated properties

Volume: 826 delegated properties in 429 classes; 212 property-reference strings. Prior art §9.

| pass | shape | exact when | rewrite | refused |
|---|---|---|---|---|
| delegated property | a `KmProperty` marked delegated, or a private final field `x$delegate` (by its use) with accessors forwarding to `getValue(this, $$delegatedProperties[i])` / `setValue(..)` (the array of `PropertyReference*Impl` creations in `<clinit>`), or to `Lazy.getValue()` | the delegate field is written once, in the initialiser or constructor; the accessors only forward and cast or unbox; the array entry `i` names the property (its name and getter signature strings) | `val x: T by <delegate expression>`; the field, the array entry (the array once empty) and `$delegate` helpers hidden | a delegate field written twice |
| local delegated property | a local `x$delegate` with accessor locals (candidates prefiltered in one charged pass by a call receiver or first argument or a `$delegate` name) | the same for the local; the delegate local is used only through its accessor calls; a `KmProperty` of the class supplies name and type only when its name is unique in the class and its erasure equals the accessor type | `val x: T by e` (`var` when the local is written): a `Stmt::Declare` whose initialiser is `ExprKind::LocalDelegate` (§8); mobywatel 61 | a delegate local that escapes |

Verifier: regenerate.

### 4.13 Safe calls, elvis, smart casts

kotlinc emits plain control flow here (prior art §13); the fixtures' `basics` set holds each.

| pass | shape | exact when | rewrite | refused |
|---|---|---|---|---|
| safe call | `a == null ? null : a.f(..)` (a phi of `null` and the call over a null test of `a`, with the box conversion between the call and the phi when the call's result is primitive: `s?.length` is `s != null ? Integer.valueOf(s.length()) : null`), and chains whose links share one null target | the receiver is evaluated once; each link's null branch yields `null` or flows to the same join | `a?.f()?.g()` | a null branch with an effect |
| elvis | a join of `x` (non-null branch) and `d` (null branch) after a null test of `x` | `x` is the tested value; when `x` is a safe-call result, every null exit of the chain reaches `d`, and the chain's last call's Kotlin type is non-null or is tested too | `x ?: d`; `d` may be `return`, `throw`, `break`, `continue` | a nullable last call not tested |
| `as?` | `x instanceof T ? (T) x : null` | `x` evaluated once | `x as? T` | none |
| smart cast | `check-cast T` of `v` dominated by `v instanceof T` (or `v != null` for a nullable type) | `v` is stable in Kotlin's sense between the test and the use: a `val` local, a `var` local not assigned in between and not captured by a lambda that assigns it, a `val` property of this module without a custom getter, not `open` | the cast omitted; otherwise `v as T` | a `var` captured and assigned in a lambda |

`!!` at a dereference is Kotlin legalise's (§3.3). The rows here and there assume that the
messages of `NullPointerException` are not part of the compared behaviour (ART's dereference
NPE has a message, `checkNotNull`'s has none; the oracle runs with
`-XX:-ShowCodeDetailsInExceptionMessages`, `docs/DECOMPILE.md` §13.3).

Verifier: regenerate; a `checkNotNull` directly before a dereference of its operand is the
dereference on both sides (`docs/VERIFY.md` §3).

### 4.14 Expression forms

| pass | shape | exact when | rewrite | refused |
|---|---|---|---|---|
| `if` expression | the structurer's conditional expression (`Cond`), and a phi at an `if` join whose arms only assign it | the arms have no other effect after the assignment | `if (c) a else b`, as a value | none |
| `when` expression | a `switch` whose arms only assign one variable | as above | `val v = when (..) { .. }` | none |
| `try` expression | a variable assigned last in a `try` body and last in each `catch` clause, read after the statement | the assignments are the last statements and nothing after them in the clause has an effect | `val v = try { .. a } catch (e: E) { .. b }` | a `finally` that assigns the variable |
| `is` | `x instanceof T` | always | `x is T`, `!(x is T)` as `x !is T` | none |
| range check | `x >= a && x <= b` (or `<`) on integral or `Char` operands | `x` and the bounds are evaluated once and have no effect | `x in a..b`, `x in a until b`, `x !in ..` for the negation | floating operands (NaN) |
| counted loop | kotlinc's `for (i in a..b)` shape (`if (a <= b) { i = a; while (true) { body; if (i == b) break; i++ } }`), `until`/`..<` (`while (i < b) { body; i++ }`), `downTo`, `step` | the loop variable is assigned only by the update; the bounds are evaluated once before the loop | `for (i in a..b)`, `for (i in a until b)`, `for (i in b downTo a step s)` | any other update |

### 4.15 R8 inversions

R8's own transformations, beyond the rows of `docs/DECOMPILE.md` §8 that already invert
lambda groups and access changes (prior art §16).

| pass | shape | exact when | rewrite | refused |
|---|---|---|---|---|
| merged continuation | a continuation or suspend-lambda class with a class-id field (an `int`, `short`, `char` or `byte` its constructor stores) whose `invokeSuspend` is one `switch` on the id, or the `when` on `Int` that §4.6 made of it (literal labels, no binding), each case of the §4.2 shape for one function | each function's creation passes a constant id that selects its case (checked at every reference to the constructor); every function sharing the class is inverted by §4.2; no statement but the id's declaration precedes the dispatch | each case is that function's continuation for §4.2; the class hidden when every function is inverted | one function not inverted: the unit falls back as §4.2 says; a creation with a non-constant id (`non-constant class id`); a statement before the dispatch; an exhausted budget stops the pass without a refusal |
| outline | a static call of a method of a class R8 synthesised for outlines (no metadata, synthetic, every method static, each called from several classes; `$$ExternalSyntheticOutline` names only confirm) | the callee's body is straight-line (at most 48 IR instructions in 16 blocks joined by gotos), reads only its parameters, has no `monitor` or handler, and calls no outline class; every member and type it names is accessible from the calling class, and declared by the class it is referenced through (an inherited program member is refused); the result nests no deeper than `MAX_DEPTH` | the body inlined at the call, its types from `dexrs_types::infer` on the callee's IR; an argument that is reused, reordered or preceded by an effect (the terminator's read of a parameter after an effect included) is first bound to a `val` temporary, in left-to-right order, and an effectful value is inlined only when it is the youngest pending one, at most once per consuming instruction; a discarded impure result is bound to an unused `val`; a throwing outline inlines only in statement position; each body is rewritten whole or restored | a body with control flow (`body has control flow`); one that reads other state (`reads non-parameter state`); a callee that calls an outline class (`outline calls another outline`); a throwing outline in a `val` declaration (`throwing outline in declaration`); a result deeper than `MAX_DEPTH` (`inlined body too deep`) |
| enum unboxing | `int` values in `0..n` flowing from `ordinal + 1` constants into R8's unboxing utility methods and switches (a `Stmt::Switch` or §4.6's `when`) | every value of the variable is a constant in `0..n`, or comes from such a flow, or is `0` for null; and no member signature the values flow through changes: the variable is defined and used inside one method body (a constant, a local, a switch, a utility call), since R8 unboxed whole signatures and retyping a parameter, return or field would change its JVM descriptor for every caller; each use is a sanctioned one (an assignment to the variable, `==`/`!=`, a direct utility argument, a `switch`/`when` subject); every non-last case of a switch ends in `break`, `return`, `throw`, `continue` or a labelled break, and no nested unlabelled `break` leaves it; the utilities are effect-free (no handler; constants, phis, `int` `+`/`-`, `Integer.valueOf`, `String` and `StringBuilder` operations, `NullPointerException`/`IllegalArgumentException` construction), their zero case throws `null` or a new `NullPointerException` (`valueOf`'s no-match case `IllegalArgumentException` or `NullPointerException`); `zeroCheck(c, msg)` only with a literal `msg`; the body is nested at most 100 levels | retyped to the enum; `0` as `null`; utility calls as the enum's members (`zeroCheck(c, msg)` as `c!!`); a nullable local prints its explicit `E?`; a partial `when` without a default gains `else -> {}` (kotlinc 2.4.21 requires an exhaustive enum `when`); the rewrite runs on a copy and is committed whole | any arithmetic on the value; `compareTo` with `0`; any other use; a value that crosses a parameter, return or field: kept `int`, printed with the constant names as a comment; a falling-through switch (`switch falls through`); a body deeper than 100 levels (`body too deep`) |
| inlined accessor | a direct read of a property's backing field from another class (R8 inlined the getter and publicised the field), where the getter still exists; writes and same-class reads are not candidates | the getter is final by its metadata and by its JVM flags and has the default shape on its lifted IR; a protected property is read through `this` or a receiver whose static type is a subtype of the reading class (a static protected read is refused); a cross-unit fold is a conservative subset of §4.9's (no custom accessor, delegated, `lateinit`, `const`, receiver or context property) | the read prints as the property read (`o.x`), never in Java property syntax when the owner is in a Kotlin unit; the canonicalisation of `docs/VERIFY.md` §3 equates the field read with the getter call | a getter with a body; a property §4.9 does not fold (`property not folded`) |

K4 measured the four rows on the `.r8` and `.r8o` fixtures and on mobywatel: 0 rewrites on the
fixtures (169 `.r8` and 22 `.r8o` replayed methods; positive cases come from synthetic test
data), and on mobywatel outline 12 (refused: `body has control flow` 24, `reads
non-parameter state` 4), inlined accessor 1, merged continuation 0, enum unboxing 0. R8
strips `InnerClass`/`EnclosingMethod` from an obfuscated merged suspend-lambda class
(`coroutines.r8o`'s `Lo;`), so it forms its own top-level unit without metadata (Java) instead
of joining its creator's; a unit-grouping rule for such classes is open.

## 5. The Kotlin printer

`dexrs-ast` gains `print_kotlin(unit: &UnitAst, ctx: &PrintContext<'_>) -> KotlinOutput {
package, imports, body, source_map, path, too_deep, obscured, qualified }` beside
`print_java(unit, ctx) -> JavaOutput`, over the same AST, `PrintContext` and alias table.
`imports` and `qualified` (the simple names the unit printed qualified) let `export` decide
whether a file group stays one file (§1.3); `source_map` is relative to `body`, so `export`
offsets it into the group's `.kt.map`. It owns
Kotlin's syntax, precedence, imports, names, escaping and formatting; every rule of
`docs/DECOMPILE.md` §7 not replaced below holds with Kotlin's syntax (names unique per scope,
source map in UTF-16 code units with the same ids, a hidden member's range attributed to
the member that absorbed it, four-space layout).

### 5.1 Names, keywords and escaping

- **Identifiers.** A name prints bare when it is a Kotlin identifier (a letter or `_`, then
  letters, digits or `_`, Unicode letters included) and not a hard keyword (`as`, `break`,
  `class`, `continue`, `do`, `else`, `false`, `for`, `fun`, `if`, `in`, `interface`, `is`,
  `null`, `object`, `package`, `return`, `super`, `this`, `throw`, `true`, `try`, `typealias`,
  `typeof`, `val`, `var`, `when`, `while`). Soft and modifier keywords (`data`, `open`,
  `value`, `field`, `it`, ...) print bare; `field` is renamed inside a property accessor and
  `it` inside a lambda that declares an implicit parameter. Every other name prints in
  backticks: `` `in` ``, `` `a-b` ``, `` `$x` ``, `` `1abc` `` (checked with kotlinc 2.4.21).
- **Unprintable names.** kotlinc rejects a JVM name containing `.`, `;`, `[`, `]`, `/`, `<`,
  `>`, `:` or `\` even in backticks (checked), and a name holding a backtick, CR or LF, or
  made only of underscores, cannot be written. Under `--target kotlin` the alias table
  (`docs/DECOMPILE.md` §2) also renames such names, by its own scheme (derived names, proposals
  allowed). This rule changes names in Java units of a Kotlin-target run too, which is
  allowed: the Java-unchanged rule concerns `--target java`.
- **JVM names.** A member prints so that kotlinc gives it its JVM name: a function its
  name, or `@JvmName("jvm")` when the printed name differs (an accessor of a property, a
  function whose metadata name differs); a property's accessors `get`/`set`/`is` + the name
  (prior art §4.1) or `@get:JvmName`/`@set:JvmName`; an `internal` member's `name$module`
  suffix from the unit's module name (§10.2); a value-class mangled name from its parameters
  (§4.11). R8-renamed property getters and setters whose JVM name is a valid Kotlin identifier
  (no forbidden JVM characters) print as plain `fun <jvm_name>(...)` (leaving the property
  unfolded, or folding a data class's backing field as `private val`) rather than falling back
  as an unproducible JVM name. A property whose accessor is native although the metadata does
  not say `external` (a packer moved the body out) prints the same way: its accessors as plain
  `external fun`s, its backing field as a `private val`/`var` with the property's name. An access to a property's backing field prints the property's name,
  in the declaring unit and in other Kotlin units (`dexrs_kotlin::field_property`,
  `NameEnv::add_kotlin_field_property`), so that it matches the declaration where the
  obfuscator renamed the field; a delegate field and the field of a property with custom
  accessors keep the JVM name, as does every access from a Java unit. A member whose JVM name none of these produces makes its class
  have no Kotlin form (§6.2). A private JVM-only `$lambda$` helper is renamed to `$lmb$`
  (`NameEnv::add_kotlin_method_rename`), because kotlinc generates `$lambda$` names of its own
  for the printed lambdas and would report a JVM declaration clash; the helper is private, so
  no caller outside the class sees the name.
- **Packages and imports.** `package` and `import` segments are escaped like names. Kotlin's
  default imports (`kotlin.*`, `kotlin.collections.*`, `kotlin.ranges.*`, `kotlin.sequences.*`,
  `kotlin.text.*`, `kotlin.io.*`, `kotlin.annotation.*`, `kotlin.comparisons.*`,
  `kotlin.jvm.*`, `java.lang.*`) shadow nothing a unit declares or imports; a simple name
  that two imports would bring is imported once and the other printed qualified, or imported
  with `as` under a name the name environment does not hold.

### 5.2 Declarations

Declarations print from the metadata when the class has it (kinds, modifiers, visibility,
type parameters with variance and bounds, supertypes with their type arguments, primary
constructor and its properties, functions with `suspend`, `inline`, `infix`, `operator`,
`tailrec`, `external`, parameter defaults by §4.5 and `vararg`, properties by §4.9, type
aliases, enum entries, sealed subclasses), checked against the JVM declarations: a metadata
declaration whose JVM signature does not match the member is not used (§2.1). A native method
prints `external` whatever its metadata says, without `inline`, `reified` and `tailrec`, which
Kotlin does not allow or which describe a body that is gone (`jvm_body_modifiers`): a packer
that moves bodies into native code leaves the metadata of the ordinary function.

A class without metadata in a Kotlin unit prints from its JVM declarations only in a
*JVM-faithful form*: a class whose every member has a Kotlin declaration that compiles to the
same JVM member, namely

- a non-final class `open class`, an abstract one `abstract class`, an interface
  `interface` (its default methods under the unit's JVM-default mode, §4.1);
- every supertype accessible from Kotlin source in another module: not `internal` by its
  metadata visibility and not synthetic (so a class extending `ContinuationImpl` or
  `SuspendLambda` has no such form, §4.2);
- an instance field `@JvmField val`/`var` with its visibility when public, a private field
  `private val`/`var` (a private property without custom accessors has no accessors);
- an instance method `fun` (with `open`, `abstract`, `override` from the hierarchy:
  `override` is required for every method that overrides or implements one, framework ones
  included);
- constructors as secondary constructors `constructor(..) : super(..)` / `: this(..)`;
- static members only in an `object` (`@JvmStatic`, static backing fields), a facade, or the
  class's companion (below).

A class with a package-private member that is not synthetic, a static member the plan finds
in a class without metadata that is no object or facade, a field with a JVM flag Kotlin cannot
set, or any other member outside this list has no Kotlin form. kotlinc adds members to some forms (`entries` to an enum, the
`Companion` field to a class with a companion); such additions are allowed, since no
original caller can observe them, and are listed by the declarations oracle (§10.4).

**Leftover statics** (`print/kotlin/statics.rs`). A static member no pass folded, in a class
that is no object (R8 merges lambda classes of several units into one and leaves the lambda
bodies and their synthetic forwarders on the classes they came from; a `private const` keeps
its field), prints in the class's companion object: its own, under whatever name R8 gave it, or
a `companion object` written for them at the end of the class. The AST keeps the member on its
class; only the text moves.

- A method prints `@JvmStatic fun`, a native one `@JvmStatic external fun`. kotlinc writes a
  static method with the same name, descriptor and visibility on the *outer* class, so Java
  callers and other Kotlin files calling `Outer.m(..)` bind as before (checked with 2.4.21).
- A `static final` field of a primitive type or `String` with a literal value prints
  `const val`, with its visibility; another field `private val`/`var` or `@JvmField val`/`var`.
  kotlinc keeps each as a static field of the outer class. The fields print before the
  companion's properties and `init` blocks. A `final` field that one `init` block stores
  exactly once, at its top level, prints without an initialiser and the store as
  `this.f = ..`, which is how Kotlin initialises it (`Outer.f = ..` would be a reassignment);
  no order between initialisers changes. A `final` field that only holds a fresh object or
  array prints `T`, every other reference field `T?`.
- References inside the unit name the class (`Outer.m(this)`, `Outer.f`): Kotlin prefers an
  instance member of the same name to a companion's for a bare name.
- In an interface a private static prints as a private companion function without
  `@JvmStatic` (which must be public there), and fields print only when all are `const`, or
  all are public and final and the interface has no companion of its own.
- A class without metadata, supertypes, constructors and instance members (a `$WhenMappings`
  table some use of which stayed) prints as an `object` with `@JvmField` arrays and an `init`
  block: no instance or subclass of it can exist.

An `inner`, local or anonymous class can hold no companion. There, and for a method with the
name of one of the companion's own that some call could take as well (every parameter pair has
an argument that fits both), a field with the name of the companion
or of one of its properties, a `final` field whose store is conditional, a field whose
initialiser ran among the companion properties' own, and a new companion where a member is
already called `Companion`, the member prints with a "no Kotlin form" marker; a method drops to
its bytecode tier. The plan sends the unit to Java before that where it can tell (§6.2).

**Annotations.** Runtime-visible and build-visible annotations print with Kotlin syntax
(`@A(x = 1, y = [1, 2])`, `X::class` for a class value) and a use-site target where Kotlin
needs one to put the annotation on the same JVM element (`@field:`, `@get:`, `@param:`,
`@setparam:`, `@file:`). JVM flags print as annotations: `ACC_SYNCHRONIZED` `@Synchronized`,
`ACC_VOLATILE` `@Volatile`, `ACC_TRANSIENT` `@Transient`, `ACC_STRICT` `@Strictfp`; a `Throws`
annotation `@Throws(X::class, ..)`; `@JvmStatic`, `@JvmField`, `@JvmOverloads`, `@JvmInline`,
`@JvmName`, `@file:JvmName`, `@file:JvmMultifileClass` where the rows above put them.

**Kotlin-only name facts** (`NameEnv`, fallback-reduction stage; none is read under
`--target java`). `add_kotlin_param_flags` records `crossinline` and `noinline` on a
parameter from its metadata, and the parameter prints with them. `add_kotlin_param_unsafe_variance`
marks a parameter typed by a covariant (`out`) type parameter of its class in a class method,
which prints `@UnsafeVariance` on the type (kotlinc accepts the declaration only with it;
the annotation has no JVM effect). `add_kotlin_external_nested` records an external class
`Outer$Inner` as a nested member class, so the printer imports `Outer` and writes
`Outer.Inner` rather than `` `Outer$Inner` ``. The rename of §5.1 is
`add_kotlin_method_rename`.

**Annotation classes.** An `annotation class` prints no member functions: the abstract JVM
element methods that its primary-constructor properties declare are hidden
(`KotlinHide::Accessor`), so `annotation class A(val x: String)` prints no `fun x()`.

### 5.3 Types and nullability

Types print in Kotlin: `int` `Int`, `Integer` `Int?` (or `Int` where only a non-null box is
possible, a type argument), `java.lang.Object` `Any`, `java.lang.String` `String`, `int[]`
`IntArray` (and the other primitive arrays), `T[]` `Array<T>`, `java.util.List` `List` or
`MutableList` (the metadata says which; without metadata `MutableList`, which can call every
`java.util.List` method), `Map.Entry` `Map.Entry`/`MutableMap.MutableEntry`, a raw type with
star projections `List<*>` (legalise casts where a raw use needs more, §3.3), wildcards as
`out`/`in` projections, `java.lang.Void` as `Void`; class literals by §5.6.

Nullability (§2.3) prints as follows.

- **Declarations from metadata** print the metadata's types exactly, `?` included. The
  exception is a value class: a parameter, result, receiver or property whose JVM type is the
  class's underlying type prints that type (`position: Long`), since the JVM code around it
  holds the value unboxed with no trace of the class, and a declaration typed by the class
  would get a mangled JVM name. A slot of the class itself (`Color?`, a type argument) prints
  the class.
- **Locals.** A `val`/`var` with an initialiser prints without a type when the
  initialiser's Kotlin type is the variable's (this keeps platform types, which Kotlin has
  no syntax for). A variable that needs an explicit type (declared before its first
  assignment, or assigned values of different types) prints `T?` when it can hold `null` or
  its nullability is `Unknown`, and `T` when every value is `NotNull`. A variable printed
  `T?` whose value is `Unknown` (or, in an inverted suspend body, known `Nullable`) gets `!!`
  at each dereference by Kotlin legalise's row (§3.3), which is exact there; a use in a
  non-null slot that is not a dereference (an argument, a store, a cast, a return) of such a
  variable makes the method drop a tier (`kotlin: platform value needs a type`), unless the
  variable can be restructured as a `val` with an initialiser (§4.14), or the value is a call
  of a surely-non-null JVM-only helper of the unit (§3.3), which prints `!!` in any slot.
  A local whose initialiser had an expression check deleted by §4.8 prints with its non-null
  type (`val x: T = e`), the position kotlinc checks; the expression-check row sets the
  explicit-type flag of `LocalDecl::kotlin` (§8), which the printer reads. `val` or `var` is `!LocalDecl::is_final`.
- **Parameters and returns without metadata** (classes in a JVM-faithful form): parameters of
  a method that overrides a Kotlin member take its types; otherwise `T?` for references, which
  compiles to the same JVM descriptor and adds no check. An override that a JVM-only class
  needs synthesised (`align_generic_super_overrides`, `align_raw_super_override_params`) may
  type a reference parameter non-null only when the body starts with the runtime-map
  parameter check for it or its first evaluated effect dereferences it (`body_first_derefs`);
  its types must erase to the method's own JVM descriptor (`erases_to`; a primitive return
  may be kotlinc's boxed generic-override return); the overridden function is matched by
  exact JVM signature, and `*` maps to `Any?`. Otherwise the method keeps its JVM-faithful
  form (an override whose `Object`-erased type-parameter parameters cannot be typed exactly,
  such as the `ObservableProperty` objects regenerated from `Delegates.observable`, then
  fails kotlinc with `NOTHING_TO_OVERRIDE`).
- **Members without metadata known never to hold `null`** (`check/param_null.rs`) print `T`
  instead of `T?`:
  - a parameter of a static method, a constructor, a private method or a method of a `final`
    class that overrides nothing, when only this unit's code calls the method and each call
    passes a value known to be non-null;
  - such a parameter when `null` cannot get past the start of the body: every run dereferences
    it (a call or field receiver, `!!`, an array length) or passes it to a parameter declared
    non-null, reading the IR in order up to the first call, creation, store, branch, handler or
    static read of another class and no further. A call of a static method or constructor counts
    only when no static initialiser can run before the callee sees its arguments, and a cast of
    another parameter ends the search, since it could throw first. No other Kotlin unit calls
    the method, no method handle names it, and every call in the unit passes a value known to be
    non-null or one that can take a check of its own (§3.3);
  - a `final` instance field whose every store, all in this unit, stores such a value, and which
    every constructor stores before it uses `this` otherwise; a `final` static field its class's
    `<clinit>` stores such a value in (a read of it proves nothing: an initialisation cycle can
    see it unset);
  - what a static method returns, when every `return` gives such a value.

  A value is known to be non-null by the type tables (§2.3), or because it comes from another of
  these. The parameter of a method printed without a Kotlin declaration counts only when it
  prints `T`, whatever a lambda class's metadata says, and a value the metadata declares with a
  type parameter never does: `fun <T> f(x: T)` takes `null` for a nullable `T`. All are assumed and those with a call,
  store or `return` that may give `null` are dropped until none is left to drop. The rule reads
  the IR and the declarations, never a body's AST, so every round of `finish` gives the same
  answer. Raw `FunctionN` types are left to `refine_private_r8_helpers`. The descriptor is
  unchanged; kotlinc adds a parameter check to a non-private function, which the verifier counts
  as `param-check-added` (`docs/VERIFY.md` §3.10).
- **Overrides without metadata**, such as the `Object`-erased bridge to a method R8 gave another
  name, take the nullability of the Kotlin function they override (`check/super_null.rs`: found
  by its JVM signature in the metadata of a supertype, or as a `FunctionN`'s function, with the
  class's type arguments put in): a parameter prints `T` when `null` cannot get past the start of
  the body by the rule above, a return type when every `return` is known to be non-null. When a
  non-null parameter has no such proof the override stays as it was. A Java supertype leaves
  both open.
- **Mapped collections in casts and type tests** print read-only (`as List<*>`,
  `is Collection<*>`), by §3.3's cast rule.

### 5.4 Literals and comments

- Integer literals as Kotlin writes them: `Int`, `Long` with `L`, `Int.MIN_VALUE` and
  `Long.MIN_VALUE` for the extremes; a `Byte` or `Short` as `(-12).toByte()`; `Float` with
  `f`; `Double` with a decimal point or exponent; `Double.NaN`, `Double.POSITIVE_INFINITY`;
  hex forms by the tidy printing rule, under §5.6's literal condition. A `Char` as `'a'`, with `\t \b \n \r \' \" \\ \$` and
  `\uXXXX` escapes. A string as `"..."` with the same escapes, `$` always written `\$` in a
  literal part; Kotlin reads no Unicode escapes outside literals, so text needs no other care.
- Kotlin block comments nest, so all comment text the printer emits has every `/*` written
  `/ *` as well as every `*/` written `* /`. A backslash stays single (a Java comment doubles
  it, against `\u` escapes Kotlin does not read there), and a comment of several lines keeps
  them. A method's `notes` (`docs/DEOBF.md` §12.2) print under the same rule.

### 5.5 Statements and expressions that differ from Java

| Java form | Kotlin form | condition, or what happens otherwise |
|---|---|---|
| `c ? a : b` | `if (c) a else b` | always |
| `x instanceof T`, `(T) x` | `x is T`, `x as T` | always |
| `new C(a)` | `C(a)` | always; `outer.new In(a)` prints `outer.In(a)` |
| `new int[n]`, `new T[n]`, `new int[]{..}` | `IntArray(n)`, `arrayOfNulls<T>(n)`, `intArrayOf(..)` | a multi-dimensional creation prints `Array(a) { IntArray(b) }` when the inner dimensions are constants; otherwise the method drops a tier (`no Kotlin form: multi-dimensional array`) |
| `a & b`, `\|`, `^`, `~a`, `<<`, `>>`, `>>>` | `a and b`, `or`, `xor`, `a.inv()`, `shl`, `shr`, `ushr` | infix calls bind weaker than arithmetic: the printer parenthesises by Kotlin's precedence |
| `a % b` | `a % b` (`rem`) | always |
| `x = y` as a value, `a[i] = v` as a value | hoisted (§3.3) | always |
| `x++` as a value | `x++` for a local | a field or array element as a value: hoisted |
| `for (init; c; u)` | `for (i in ..)` by §4.14, otherwise `init; while (c) { body; u }` | a `continue` in the body jumps to `u` in Java: the `while` form is used only when no `continue` targets the loop, else `while (true) { .. }` with the update before each `continue` duplicated when it is one statement, else a tier drop |
| `switch` | `when` | a case group falling into the next: the next group's body is duplicated into it when within the labeled-blocks row's limits (`docs/DECOMPILE.md` §8.1, (c): two statements, 48 nodes, 8 copies); else a tier drop (`no Kotlin form: switch fallthrough`). A `break` of the switch from a nested position becomes `break@L` of a label put on a `do { } while (false)` around the `when` |
| `L: { .. break L; .. }` (labeled block) | `L@ do { .. break@L .. } while (false)` | every `break` and `continue` inside that targets an enclosing loop is printed with its label, since an unlabeled one would bind to the `do` (checked with kotlinc 2.4.21) |
| `synchronized (x) { }` | `synchronized(x) { }` | the stdlib's inline function compiles to the monitor region (`docs/VERIFY.md` §3) |
| `throw`, `try`/`catch`/`finally` | the same | multi-catch `catch (A \| B e)` prints as two clauses with the same body |
| statements after one that cannot complete normally | not printed | the statement certainly cannot complete normally: a `return`, `throw`, `break` or `continue`, or an `if`/`else`, block or `try` made only of such statements (loops, `switch`, labels and constant conditions are left alone, where Java and kotlinc can disagree). The Java printer already drops them (`docs/DECOMPILE.md`, print flow). kotlinc checks definite assignment even in unreachable code, so a tidy-pass copy left after a `break` (e.g. `break@L; throw th` with `th` unassigned on that path) would not compile. Added in K4 (2026-11-28). |
| `assert` | `assert(c) { m }` | only with the `-Xassertions` mode the oracle sets (§10.2); otherwise as the `if`/`throw` it compiled to |
| try-with-resources | the expansion printed explicitly | Kotlin's `use { }` has another shape and is not printed for Java's |
| `this` qualified, `Outer.this`, `super` | `this@Outer`, `super@Outer`, `super<I>.m()` | always |
| `Object.class` | `Any::class.java` | always |

### 5.6 What the printed text binds to

The verifier and `check_kotlin` read the AST, not the text, so the printer must print text that
kotlinc binds to the AST's member, constant and type; a printed text that kotlinc binds to
something else would be accepted by both and be wrong (each case below was checked with
kotlinc 2.4.21). Each rule is a condition of printing, with a fallback form; `dexrs-ast` has
a test per rule and per table entry.

- **Calls.** A call prints as `recv.name(args)` only when Kotlin's resolution of that text,
  with the printed argument types, selects the AST's method: no other applicable member,
  synthetic property or extension of the receiver's printed type is more specific. Otherwise
  legalise casts the arguments to the parameter types (§3.3); when that cannot select it, the
  method drops a tier (`kotlin: overload`). JDK members that Kotlin maps to builtins print
  under their Kotlin name, from one table in `dexrs-ast`: `List.remove(int)` as `removeAt`
  (printed as `remove(0)` it binds to `remove(element)` and removes the value 0),
  `String.length()` as `length`, `Collection.size()` as `size`, `CharSequence.charAt` as
  `get`, `Number.intValue()` and the others as `toInt()` and the like,
  `Enum.ordinal()`/`name()` as `ordinal`/`name`, `Throwable.getMessage()`/`getCause()` as
  `message`/`cause`, `Object.getClass()` as `javaClass`, `Map.Entry.getKey()`/`getValue()`
  as `key`/`value`. A member of a mapped type that Kotlin does not expose (`Object.wait`,
  `notify`, `notifyAll`) prints on the receiver cast to the Java type,
  `(x as java.lang.Object).wait()`.
- **SAM arguments.** A lambda for a SAM parameter prints bare only when no other overload of
  the callee with the same arity accepts a lambda (a SAM or function type) at that position;
  otherwise it prints in the SAM-constructor form `Callable { .. }`, which fixes the
  interface (a bare `ex.submit { 42 }` binds to `submit(Runnable)`).
- **Java property syntax.** `o.x` for a getter only when the class of `o`'s printed type and
  its supertypes declare no field named `x` accessible at that point (kotlinc binds a visible
  Java field before the synthetic property), and `x` is the name Kotlin derives (`getURL`
  gives `url`, `isActive` gives `isActive`); otherwise the call prints.
- **Class literals.** `int.class` and the other primitive classes print as
  `java.lang.Integer.TYPE` and the like, a platform `Class` that compiles to the same
  `getstatic` (`Int::class.javaPrimitiveType` is nullable and would need a `!!` that adds a
  check); `Integer.class` and the other boxes as `Int::class.javaObjectType` and the like
  (`Int::class.java` compiles to `Integer.TYPE`); `X::class.java` only for a class that is
  neither a box nor a primitive.
- **Integer literals.** An `Int` constant prints in hex only when it lies in `0..0x7FFFFFFF`
  (in Kotlin a hex literal above `0x7FFFFFFF` is a `Long`: `-256 shl n` printed
  `0xFFFFFF00 shl n` compiles to `Long.shl`), a negative one as `-0x..` (Kotlin's `-0x100` is
  an `Int`; `Int.MIN_VALUE` by §5.4, since `0x80000000` is a `Long`) or in decimal; a `Long`
  alike with `L`.

## 6. Fallback tiers

### 6.1 Per method

The four tiers of `docs/STRUCTURE.md` §4 hold for Kotlin methods: expression, statement,
listing, bytecode, each taken when the previous one fails, with the reasons of
`docs/DECOMPILE.md` §11 plus the Kotlin ones (`kotlin: <condition>` from §3.3, §5.3, §5.5,
§5.6 (`kotlin: overload`) and §6.2 (`kotlin: plan mismatch`)).
Tiers 2 to 4 carry their marker comment. The stub bodies of tiers 3 and 4 in Kotlin:

- a function: `throw UnsupportedOperationException("dex-rs: <reason>")`, its return type
  printed as declared (`Nothing` is not used, so the declaration stays the same);
- a secondary constructor: `constructor(..) : super(<defaults cast as the Java stub casts
  them, with `as T`>) { throw .. }`; a class whose primary constructor fails prints all its
  constructors as secondary constructors, which is always possible;
- a property accessor: `get() = throw ..`, `set(value) { throw .. }`;
- an object's or companion's initialisation: `init { throw .. }`, and each of its properties
  without an initialiser gets `= throw UnsupportedOperationException("dex-rs: <reason>")`
  (kotlinc rejects an uninitialised `val` after a throwing `init`: "property must be
  initialized or be abstract", checked with 2.4.21);
- the body of a lambda or of a function a pass folded: the enclosing method falls back as a
  whole.

**The comment of a stub** starts with `dex-rs: Java form of this method:` and shows the method
as the Java pipeline prints it; when that fails too, it holds the IR listing (tier 3) or the
smali (tier 4) of `docs/DECOMPILE.md` §11. The method still counts as failed: its tier, its
reasons in `report.json` and its `throw` are the Kotlin ones.

- The first method of a unit that falls back runs the Java pipeline over the whole unit, once,
  under the ordinary budgets; a unit without one never runs it. The text is cut out of that
  unit by its source map, so the comment adds no span to the Kotlin source map or `--nav` data.
- A method printed at tier 2 says so in the first line (`(tier 2, statement)`).
- A constructor that calls `super(..)` is preceded by the instance fields whose initialisers
  the Java passes took from the constructors, and `<clinit>` by the enum constants and static
  fields it initialises, so no code of the method is left out.
- A method the Java pipeline prints nowhere (folded into its callers or into a lambda) has no
  Java form and keeps the listing or smali.
- Names are those of this export's alias table, which can differ from a `--target java`
  export's where a plugin names members by target (§7).
- The comment of a constructor stands in its body, after the header's `super(..)`.

### 6.2 Per unit: Java fallback

A Kotlin unit prints as Java, by the Java pipeline from the start (§1.2), when one of these
holds, each a report reason `kotlin: java fallback: <reason>`:

- a class of the unit has no Kotlin form (§1.2, §5.2); an object whose superclass delegation
  arguments §4.10's object row cannot print as `object X : Super(args)` still falls back as
  `no Kotlin form: <desc>: object superclass delegation` (34 units on mobywatel, 74 before
  the AST gained the form in Wave 3);
- a static method of a class with metadata is certain to stay and has no companion to go to
  (§5.2): the class is `inner` or local, or its companion declares a method with the same name
  that some call could take as well (`no Kotlin form: <desc>: static method <m> in an inner class`, `.. in a
  local class`, `.. clashing with a companion member`). A static stays for certain when the
  metadata does not declare it, it is no `$default` stub, and it is native or called from
  another unit; one only its own unit calls is most often a lambda body a pass folds, and
  does not refuse here;
- a member's JVM name cannot be produced (§5.1; R8-renamed property getters/setters whose JVM
  name is a valid Kotlin identifier print as plain `fun <jvm_name>(...)` instead of falling
  back);
- a coroutine machine of the unit is refused (§4.2, D3 (i)), a suspend call of a callee in a
  Java unit among the refusals (§1.2; reason `coroutine: ..`);
- a class's `<clinit>` holds a statement that no row of §4.1, §4.9, §4.10, §4.12 or the enum
  rows can place, so it would be left with no object to hold it (§4.1; reason `clinit: ..`);
- a unit declares or calls a composable that §4.4 does not elide completely, or that lies in
  a Java unit, or holds or names a singleton holder that §4.4's holder row refuses (reason
  `compose: <refusal>`), or declares or calls any composable under `--compose-plain` (reason
  `compose`);
- a facade belongs to a multi-file class whose parts lie in more than one package (§1.3);
- a facade's unit holds one of its parts (a synthetic class only the facade names): hiding the
  facade (§1.3) would hide the part's declarations as well;
- the plan's budget ran out before the unit's checks finished (reason `budget`, §2.1).

The decision is the plan's (§1.2). `dexrs_kotlin::languages` evaluates every condition above
on every candidate unit (§6.3), does not stop at the first that fails, and records each
failing one as a reason of the unit. It evaluates them before any unit is structured. The
conditions on Kotlin forms, JVM names and multi-file facades are plan facts already (§1.3,
§5.1, §5.2). The coroutine, `<clinit>` and Compose conditions are pure functions of `ir_of`
(read through `lift_other`), the plan's facts and the provisional languages of §1.2's
repetition, each `fn(cx: &PlanCx<'_>, x) -> Option<KotlinRefusal>`.
`PlanCx` (`dexrs-kotlin`, K1) gives the program, the `KotlinProgram`, the provisional
languages and `lift_other` under the plan's fuel. A unit's row that calls one of these
functions again (`compose::elision`, §4.4) builds a `PlanCx` over the final languages, with
`lift_other` charged to the method's `Budgets::kotlin` fuel; an answer that differs from the
plan's, an exhausted method budget included, is the `plan mismatch` below. `KotlinRefusal` is
a `dexrs-kotlin` newtype of `Box<str>` (workspace-unique name beside `dexrs_deobf::Refusal`,
paired with `FALLBACK_PREFIX`) holding the reason's text after `kotlin: java fallback: `.

- **Coroutines.** `coroutines::plan_check(cx, class)` for every state-machine class of the
  unit (§4.2) runs the coroutine step itself (§3.1) on the machine's function or
  `invokeSuspend` and refuses with the step's refusal (`coroutine: <refusal>`). A class a
  machine needs is judged by this check, not by §5.2's form test.
  `coroutines::suspend_fns_plan_check(cx, class)`, for every class of a candidate unit, runs
  the step on each metadata-suspend function (or renamed `$suspendImpl`) without a
  continuation class and requires of `kir_of(m)`: the completion and its casts only as the
  continuation argument of an (E6)-valid suspend call (a `$default` stub's continuation
  position included), as the receiver of the context getter, inside a `suspendCoroutine`
  body whose helpers all resolve, or inside a builder region §4.2's rows accept; and no
  surviving comparison with the sentinel. It refuses with `coroutine: kotlinx builder`,
  `coroutine: completion stored or passed elsewhere`, `coroutine: COROUTINE_SUSPENDED test
  not inverted`, a builder row's refusal, or (E6)'s. The units both checks read are suspend
  deps (§1.2). These two checks and the suspend deps are the only (E6) test; there is no
  separate bytecode suspend pre-pass (§1.2). Each runs on a `PlanCx` capped at
  `min(remaining, KotlinBudgets::method)` (§3.1).
- **Compose.** `compose::plan_check(cx, m)` for every composable `m` of the unit and every
  composable lambda's block method (§4.4). It holds when `compose::elision` (§4.4) computes
  the record of `m` and:
  (a) the record satisfies the conditions of `docs/VERIFY.md` §6.3 checks 1 to 5, which
  `pass/compose.rs` implements and the verifier implements again on its own;
  (b) every instruction outside `I_d` that has as an operand the Composer parameter, a mask
  parameter or a value an instruction of `I_d` defines is a composable call whose callee is a
  composable by metadata, in a unit the provisional languages make Kotlin or declared by a
  `--kotlin-lib` jar, or an `invoke` on a value of a `@Composable` function type (§4.4's
  composable-call row), and takes those values only as its Composer and mask arguments; or a
  composable-lambda call (§4.4) whose block is the creation, at that one site, of a class the
  plan's facts list as a lambda class (§4.3);
  (c) each `remember` shape's `invalid` is an OR of key tests of §4.4's `remember` row: keyed
  tests, and intrinsic tests of exactly the row's form whose slot is a real parameter without
  a default; no other operand reads `$dirty` or a mask (refusal `compose: remember: <what>`);
  (d) every default assignment reads only earlier parameters, constants, statics and
  composable calls;
  (e) every movable group satisfies §4.4's movable-group row (refusal `compose: key: <what>`),
  and `ir_of(m)` calls no Composer member other than the Compose roles `docs/VERIFY.md` §6.3
  check 2 lists.
  It refuses with `compose: <the first condition that fails>`. It also runs on every other
  method of the unit that calls a composable-lambda role (an `Activity` method passing
  `setContent` a composable lambda), where it requires only the composable-lambda row's
  condition at each such call. Under `--compose-plain` it refuses every composable and every
  composable call (`compose`).
  `compose::holder_plan_check(cx, holder)`, for every singleton holder (§4.4) that a unit holds
  or whose getters it calls, holds when §4.4's holder row's condition holds under the
  provisional languages, and refuses with `compose: singletons` otherwise; the refusal is a
  reason of the holder's unit and of every unit naming it. Holders are a program-wide pass
  fact of the plan (§2.1), each with its getters, their fields and block classes.
- **`<clinit>`.** `objects::clinit_plan_check(cx, class)` for every class of the unit with a
  `<clinit>`, except a class a fold hides with its members (a mapping class, a lambda class,
  a continuation class, a Compose singleton holder), whose `<clinit>` is regenerated or
  absorbed with it. It holds when
  (a) the class is an object (metadata kind `object`, or §4.10's object shape), a companion
  itself (including interface companions copying `Comp.$$INSTANCE`), or has a companion (by
  metadata, or §4.10's companion shape), and `<clinit>` creates the object or companion and
  stores it into its field as §4.10's rows recognise (for a companion `<clinit>`, outer
  `$$delegatedProperties`/`$stable`/static stores may precede `Companion = new Companion(null)`
  when `Companion` is unread before its store), so that the rest becomes, in order, property
  initialisers and `init` blocks of the object or companion (kotlinc compiles companion
  initialisers and `init` blocks into the outer class's `<clinit>`, §9); or
  (a2) the class is a `k = 3` (`SyntheticClass`) kotlinc 2.x SAM/class-lambda singleton whose
  `<clinit>` only creates and stores its `static final` self-typed `INSTANCE` field; or
  (b) `<clinit>` has no handler and no branch, and each of its instructions either stores a
  static field that a row places (the backing field of a `KmProperty` of the class or of the
  facade, §4.9; the `$$delegatedProperties` array, including `FilledNewArray` initialisers,
  and the `$delegate` fields, §4.12; `$VALUES`, `$ENTRIES` and the entry fields of an enum,
  §4.1 and the enum rows; `$stable`, including Compose `$stable` expressions such as
  `Other.$stable | 8`, §4.4) or defines a value used only by instructions up to and including
  the next such store, so that each stretch between two stores prints as one initialiser.
  Otherwise it refuses with `clinit: <the first instruction it cannot place>`. An initialiser
  with a branch (`val x = if (c) a else b` at top level) is refused by (b) in Phase 4.

Each AST row is required to succeed whenever its plan check held: a row that refuses after
its check held is a bug, counted `kotlin: plan mismatch`, and the method prints at the
bytecode tier. So the unit is Java from the start, and its Java text is `--target java`'s,
with the Kotlin-target names (§5.1). A Kotlin unit's method that drops a tier stays in the
Kotlin unit at that tier.

Under `--target kotlin` only, `report.json` gains a `kotlin` section, written after `stage`
and before `timings` (absent under `--target java`, as `stage` is absent without a stage):
`target`; the `--kotlin-lib` jars with their SHA-256 values; the counts of Kotlin and Java
units; `fallbacks` (units by reason); the runtime map, per role the member it resolved to (or
`ambiguous`, `unresolved`, `inlined`) and its call-site count; per pass, the number of
rewrites and of refusals by reason, aggregated from the AST's `kotlin_log` (§8); the
candidate units and, per construct of §4, the census over them (§6.3), which the measurement
rule of `docs/ROADMAP.md` Phase 4 reads; the coroutine step's counts (machines inverted,
refused by reason); and `param-check-added`, the parameters §4.8's missing-check row
accepted (D6). `fallbacks` counts each Java unit once, by its first reason in the order of
the list above. The verifier's section is its own (`docs/VERIFY.md` §8).

### 6.3 Candidate units and the census

A **candidate unit** is a unit whose top-level class passes §1.2's metadata test, before any
fallback of §6.2: every Kotlin unit, and every unit that falls back to Java. The candidates
depend on no pass and no plan check, so every stage counts the same candidates on the same
input. `dexrs_kotlin::languages` records, per candidate unit in `UnitId` order,
`UnitLanguage { kotlin: bool, reasons: Vec<KotlinRefusal> }`, `reasons` holding every failing test
of §6.2 in that list's order (empty for a Kotlin unit).

Each reason has an **owner**, a `KotlinStage` (`K1`, `K2a`, `K2b`, `K3`, `K4`), the stage whose
code decides it (`docs/ROADMAP.md` Phase 4):

| reason | owner |
|---|---|
| `no Kotlin form: ..`, a JVM name (§5.1), a multi-file facade (§1.3), `budget` | K1 |
| `clinit: ..` (`objects::clinit_plan_check`) | K2a |
| `compose`, `compose: ..` (`compose::plan_check`, `compose::holder_plan_check`, the composable-call row) | K3 |
| `coroutine: ..` (`coroutines::plan_check`, (E6)) | K4 |

A reason that §1.2's repetition propagates (a suspend or composable call into a Java unit, a
singleton holder named from a Java unit) has, besides its own owner, the owner set of the unit
it names. The *owner set* of a Java candidate unit is the union of its reasons' owners, taken
as the least fixpoint over all Java candidate units, since units can name each other in a
cycle.

The **census** counts the instances of each construct below in the candidate units. It is a
pure function of the program, its `xrefs` (with `StagePlan::added_refs`), the metadata index,
the runtime map and the plan's program-wide facts (§2.1). It lifts no code beyond what those
facts already read (the mapping classes' and singleton holders' `<clinit>`), and it reads no pass,
so its candidate counts are the same in every stage's report on the same input; a difference
between two reports is a bug the gate reports. `languages` computes it after the languages
are final (`dexrs-kotlin`'s `census.rs`, K1). An instance is a class, a method, a metadata
property, or a site `(MethodId, CodeUnit)` of an instruction.

At the end of finish, the unit's census entries (read from the Kotlin plan through `as_any`)
are judged against its final AST, in a Java candidate unit as in a Kotlin one, under
`--target kotlin` only. The judged entries travel with the unit's result (`UnitSummary` gains
them beside its method and class reports, `None` under `--target java`), so a unit carries its
own wherever it was decompiled, and `export` sums them in `UnitId` order. An instance is **rewritten** when its unit is
Kotlin and the test of its row holds. For a site, the test is that its method is not printed
at tier 3 or 4, and that no node of the unit's final AST whose provenance is the site still
has the construct's JVM form (a call of the role member, a `throw` of the string). A site in a
hidden regenerated method is rewritten; a site in an absorbed method is judged where its
nodes print. Every other instance is *not rewritten*.

| construct | instance | in the census when | rewritten when | measured by |
|---|---|---|---|---|
| `machine.continuation` | class | its superclass chain reaches a base the runtime map resolved to the `ContinuationImpl` role | hidden (`KotlinHide::Continuation`), and the owner function that hide names prints at tier 1 or 2 in the unit's final tiers, after finish's and the enforcing verifier's drops (`plan/judge.rs`; a continuation hidden with a tier-3 or tier-4 owner is not rewritten, §4.2) | K4 |
| `machine.suspend_lambda` | class | its superclass chain reaches a `SuspendLambda`-role base (restricted ones included) | folded (`LambdaOrigin::SuspendClass`) | K4 |
| `throw_on_failure` | site | a call of the `throwOnFailure` role's member | the site test | K4 |
| `resume_before_invoke` | site | a site of the string `call to 'resume' before 'invoke' with coroutine`; or a call of a static method that holds such a site and whose class lies in another unit (R8's outline, §4.2) | the site test | K4 |
| `compose.restart_group` | site | a call of the `startRestartGroup` role's member | the site test | K3 |
| `compose.trace` | site | a call of the `traceEventStart` role's member | the site test | K3 |
| `lambda.d8` | class | no metadata; synthetic and final; no `InnerClass` annotation; one interface; one constructor; only synthetic final instance fields; no method but the constructor, the methods implementing the interface's and their bridges (the part of `docs/DECOMPILE.md` §8's lambda-class shape that needs no code; R8's lambda groups pass it) | hidden by a fold whose node is a `KLambda` or `CallableRef` | K3 |
| `lambda.kotlin_class` | class | a subclass of the `Lambda` role | as `lambda.d8` | K3 |
| `function_reference` | class | a subclass of a `FunctionReferenceImpl`-role base | folded into a `CallableRef` | K3 |
| `data_class` | class | metadata kind class with the data flag | printed with `data` | K2a |
| `data_object` | class | metadata kind object with the data flag | printed `data object` | K2a |
| `object` | class | metadata kind object without the data flag | printed `object` | K2a |
| `companion` | class | metadata kind companion object | printed `companion object` | K2a |
| `delegated_property` | property | a `KmProperty` with the delegated flag | its `PropertyAst::delegate` is set | K2a |
| `default_stub` | method | static and synthetic; its parameters end in `m ≥ 1` `int`s and one `Object`; its code calls (by `xrefs`) a method `f` of its class whose parameters are its own without those `m + 1` (and without the first, for an instance `f`) | hidden (`KotlinHide::DefaultStub`) | K2b |
| `default_ctor` | method | a synthetic constructor whose parameters end in `m ≥ 1` `int`s and the `DefaultConstructorMarker` role type; its code calls another constructor of its class whose parameters are its own without those | hidden (`KotlinHide::DefaultStub`) | K2b |
| `when_mapping` | class | a mapping class of the plan's facts (§2.1, §4.6's shape) with metadata | hidden (`KotlinHide::WhenMapping`) | K2b |
| `are_equal` | site | a call of an `areEqual` role's member (both forms) | the site test | K2b |
| `param_check`, `expression_check`, `non_null_cast` | site | a call of the `checkNotNullParameter` (or pre-1.4), `checkNotNullExpressionValue` (or pre-1.4), `checkNotNull(Object, String)` role's member | the site test | K2b |

One count is not a census row, because its instances exist only after `COMMON` runs:
`concat`, the `+` chains on `String` that `COMMON`'s string-concat row forms in candidate
units. It is taken at the end of finish: in a Kotlin unit, each chain the template row
rewrote (rewritten) or refused (not rewritten), from `kotlin_log`; in a Java candidate unit,
each maximal `+` chain of type `String` in the final AST (not rewritten). It is written in
`census` as a row is, its `program` counting the chains of every unit's final AST the same
way; since `COMMON` forms the chains from each unit's IR, its counts can differ slightly
between a unit's two languages (an inverted machine's body is `kir_of`), and the gate reports
them as they are.

`report.json`'s `kotlin` section holds:

```json
"candidates": { "units": 0, "kotlin": 0, "java": 0 },
"census": {
  "<construct>": {
    "program": 0,
    "candidate": 0,
    "rewritten": 0,
    "kotlin_not_rewritten": 0,
    "java": { "<owner set, stages joined by '+', in stage order>": 0 }
  }
}
```

`program` is the same count over every unit, candidate or not, for comparison with the
survey's program-wide volumes. `candidate` = `rewritten` + `kotlin_not_rewritten` + the sum of
`java`. The refusals that kept an instance in a Kotlin unit are in the per-pass refusal counts
(§6.2) of the rows the construct's stage owns. A stage gate's deferred instances (§11, D11;
`docs/ROADMAP.md` Phase 4, Measurement) are the sum of `java` over the owner sets that hold
only stages the gated tree lacks, so the gate needs no other count. Constructs print in the table's order; owner
sets in `java` print in the order K1, K2a, K2b, K3, K4. The census is written under
`--target kotlin` only, as the whole section is. On `.r8o` and `.r8s` the library classes are
program code and count as candidates when they carry metadata; those variants have no census
threshold.

## 7. The plugins under the Kotlin target

The two plugins need no Kotlin code and do not depend on `dexrs-kotlin`.

- **smart-naming** (`docs/PLUGINS.md` §6). Member names come from the alias table, which both
  printers read, so a proposal reaches Kotlin units unchanged. Finish asks the
  `LocalNameProvider` for every local and parameter of a Kotlin body exactly as for Java
  (`docs/PLUGINS.md` §4.3), lambda and suspend-lambda parameters included, with the IR the
  local's values index (§3.1): `kir_of` in a Kotlin unit, which holds the original code
  minus the deletions of §4.2, so a provider reads the original instructions; values the
  inversion deleted belong to no local. The Kotlin namer accepts a
  proposal that is a Kotlin identifier and not a hard keyword (it is never backticked), and
  a name from §2.4 sources 2 to 6 comes before the proposal: a proposal fills only what those
  left. `number-duplicates` numbers bases as for Java. Accessor names (`docs/PLUGINS.md` §6.4) are aliases and
  print as function names; a renamed accessor of a Kotlin property no longer folds into the
  property (its JVM name is no longer kotlinc's), so the plugin's accessor rule is not applied
  to methods that §4.9 folds: under `--target kotlin`, the plan asks it only for methods that
  no `KmProperty` names. Under `--target java`, `plan.kotlin` is `None` and smart naming is
  as it is.
- **string-decrypt** (`docs/DEOBF.md`). The IR stage is target-independent: `ir_of` is the
  cleaned IR in both targets, the Kotlin IR step runs on it (§3.1), and the folds reach Kotlin
  output as they reach Java's. A `Text` constant prints as a Kotlin string literal (§5.4),
  `ExternCall` as a call of the class-set member (`Cls.m(..)` for a static), `ExternField` as
  `Cls.name`, and `MethodAst::notes` as a comment under §5.4's rule. The stage synthesises no
  member. Its references join the plan before units and languages are decided (`docs/DEOBF.md`
  §1.4).
- **Plugin passes.** `Pass` gains `fn targets(&self) -> &'static [IdiomTarget]` with a
  default of `&[IdiomTarget::Java]` (a `dexrs-idioms` change, which needs no dependency on
  `dexrs-structure`); `PassSets` filters `Hooks::passes` by it, and a plugin pass runs in a
  Kotlin unit only when it lists `Kotlin`, at the place §3.2 gives plugin passes. Built-in
  passes are placed by §3.2, not by this method. The two ports offer no pass.
- **Neutrality.** With the plugin crates compiled in and not enabled, Kotlin exports are
  byte-identical to a build without them, as for Java (`docs/PLUGINS.md` §7).

## 8. AST additions

`dexrs-ast` gains, in its own vocabulary (`docs/STRUCTURE.md` §3 reserved the expression
kinds), the definitions below. K1 lands all of them with their printing and their `verify`
checks, so no later stage edits the AST (`docs/ROADMAP.md` Phase 4); the one exception is
the fallback-reduction stage's additive forms, listed at the end of this section. `Box` and `Vec` are
left out where the shape is plain; every node carries provenance as today.

```
// Kotlin types as printed
KType      { ty: JType, nullable: bool, flexible: bool, mutable: bool /* MutableList vs List */,
             fun_type: Option<KFunType { receiver: Option<KType>, params: [KType], ret: KType, suspend: bool,
                                         composable: bool /* @Composable function type, §4.4 */ }> }
KNull      ::= NotNull | Nullable | Platform          // a local's or expression's nullability (§2.3, §5.3)

// expressions
ExprKind += SafeCall { recv, call }                                  // a?.f(..), a?.x
          | Elvis { value, default: ElvisDefault::{Expr(Expr), Return(Option<Expr>), Throw(Expr),
                                                  Break(Option<Label>), Continue(Option<Label>)} }
          | NotNull(Expr)                                            // e!!
          | StringTemplate([TemplatePart::{Text([u16]), Expr(Expr)}])
          | When { subject: Option<WhenSubject { e, binding: Option<LocalId> }>,
                   arms: [WhenArm { conds: [WhenCond::{Value(Expr), Null, In { range, negated },
                                                       Is { ty: KType, negated }}], body: Body }],
                   else_: Option<Body>,
                   origin: WhenOrigin::{EnumMap { map_class: ClassId, map_field: FieldId },
                                        EnumOrdinal, StringHash, IntSwitch, Chain},
                   exhaustive: Option<TypeId> }         // the dropped default's exception class (§4.6)
          | IfExpr { cond, then: Body, else_: Body } | TryExpr { body, catches, finally }
          | Run { body: Body, value }                   // run { x = e; x != null } (§3.3)
          | Range { from, to, kind: RangeKind::{Closed, Until, DownTo}, step: Option<Expr> }
          | In { e, range, negated } | SafeCast { e, ty: KType }
          | KCall { recv: Option<Expr>, target: MethodId, kind: InvokeKind,
                    args: [KArg { param: u32, name: Option<Box<str>>, value: Expr }],
                    suspend: bool,                      // the continuation argument omitted (§4.2)
                    composable: bool,                   // the Composer and mask arguments omitted, and the
                                                        // arguments whose $default bit is set (§4.4)
                    default: Option<DefaultCall { stub: MethodId, masks: [i32] }> }   // §4.5
          | KLambda { params: [LambdaParam { local: LocalId, typed: bool, it: bool }], body: Body,
                      suspend: bool, composable: bool /* a @Composable lambda, §4.4 */,
                      receiver: Option<KType>, sam_ctor: Option<TypeId>, origin: LambdaOrigin }
          | CallableRef { recv: Option<Expr>, target: RefTarget::{Method(MethodId), Ctor(MethodId),
                                                                  Property(PropRef)},
                          origin: Option<ClassId> }     // the reference class folded (§4.3)
          | PropertyRead { recv: Option<Expr>, prop: PropRef }   // a write is Assign to it
          | ObjectRef(TypeId)                           // X for X.INSTANCE, Outer for Outer.Companion
          | CoroutineContext                            // coroutineContext (§4.2 (E7))
          | Remember { keys: [Expr], calc: KBlock }     // remember(k_1, ..) { .. } (§4.4, §11 D10)
          // added in the fallback-reduction stage (Wave 3, k4p), each with plain Expr children only:
          | StructEq { l, r, negated: bool }            // l == r / l != r (areEqual, §4.8), at equality precedence
          | NotNullCast { ty: JType, e }                // e as T, T non-null (§4.8); its operand counts as non-null
          | KNew(KNew { outer: Option<Expr>, ty: JType, ctor: MethodId /* the real constructor */,
                        args: [KArg], default: Option<DefaultCall> })  // [outer.]T(a, name = b) (§4.5)
          | BackingField                                // field, only inside its property's accessors (§4.9)
          | IsInitialized { recv: Option<Expr>, prop: PropRef }  // this::p.isInitialized / ::p.isInitialized (§4.9)
          | LocalDelegate(Expr)                         // only as a Stmt::Declare init: val x: T by e (§4.12)
PropRef      ::= Kotlin(PropertyId) | JavaGetter { get: MethodId, set: Option<MethodId> }
LambdaOrigin ::= D8Class { class: ClassId, forwarder: Option<MethodId> } | KotlinClass(ClassId)
               | SuspendClass(ClassId) | Impl(MethodId) | InvokeCustom(CallSiteId)
ExprKind::Lambda gains `origin: LambdaOrigin` too (the Java fold records it; Java output unchanged)

// statements
Stmt += ForIn { var: LocalId, range: Expr, body: Body, label: Option<Label> }  // for (i in a..b)
        // `val`/`var` is !LocalDecl::is_final; `!is` is Unary { Not, InstanceOf } printed `x !is T`
      | ComposeKey { keys: [Expr], body: Body }          // key(k_1, ..) { body } (§4.4, §11 D12)
LocalDecl += kotlin: Option<(KType, KNull, bool /* explicit type: §4.8's checked position, §5.3 */)>
FieldAst  += kotlin_non_null: bool                   // prints `T` without metadata (§5.3)
MethodAst += kotlin_ret_non_null: bool               // returns `T` without metadata (§5.3)
NameHint  += Metadata(Box<str>) | DebugMetadata(Box<str>) | Intrinsic(Box<str>) | ToString(Box<str>)
                                                        // §2.4 sources 2, 4, 5, 6

// declarations
UnitAst  += kotlin: Option<KotlinUnit { group: GroupId, facade: Option<FacadeDecl>, module: Box<str>,
                                        jvm_default: JvmDefaultMode::{Enable, Disable, NoCompatibility},
                                        concat: ConcatMode::{Indy, Inline} }>
FacadeDecl { class: ClassId, kind: FacadeKind::{File, MultifilePart { facade: Box<str> }},
             jvm_name: Option<Box<str>> }
ClassAst += kotlin: Option<KotlinClassDecl {
                kind: KClassKind::{Class, Interface, FunInterface, Enum, Annotation, Object,
                                   Companion(Option<Box<str>>), DataObject},
                modifiers: KModifiers, type_params: [KTypeParam { name, variance, reified: bool, bounds: [KType] }],
                supertypes: [KType], primary: Option<PrimaryCtor>, properties: [PropertyAst],
                init_order: [KInit::{Property(u32), Block(Body)}],   // source order of initialisers and init blocks
                companion: Option<ClassId>,
                locals: [LocalDecl] }>                               // single local table for primary ctor params,
                                                                     // property inits/delegates, init blocks & delegation
         ,  kotlin_log: [(&'static str /* pass */, KLog::{Rewrite, Refused(Box<str>)})]
         ,  folds: [JavaFold::{CtorParams { ctor: MethodId, dropped: [u32], stores: [FieldId] },
                               FieldInit { field: FieldId, into: [MethodId] },
                               EnumConstant { field: FieldId, ctor: MethodId }}]
            // filled by COMMON's inner-classes, field-initialiser and enum passes in both targets;
            // the Java printer ignores it (docs/VERIFY.md §2.1)
KModifiers { visibility: KVisibility::{Public, Internal, Protected, Private},
             modality: Modality::{Final, Open, Abstract, Sealed},
             flags: KFlags /* data value inner fun inline suspend operator infix tailrec external
                              override lateinit const crossinline noinline composable */,
             jvm: [JvmAnnotation::{Static, Field, Overloads, Inline, Name(Box<str>), Synchronized,
                                   Volatile, Transient, Strictfp, Throws([TypeId])}] }
PrimaryCtor { ctor: MethodId, visibility: KVisibility, params: [KParam],
              property: [Option<u32>],                  // per parameter, the property it declares
              delegation: Option<[Expr]>,               // the super(..) or this(..) arguments; for an
                                                        // object, data object or companion it prints with
                                                        // no constructor header: object X : Super(a, b)
              jvm: [JvmAnnotation] }                    // @JvmOverloads, before `constructor` (Wave 3)
PropertyAst { name, ty: KType, mutable: bool, field: Option<FieldId>, getter: Option<MethodId>,
              setter: Option<MethodId>, setter_access: Option<KVisibility>, lateinit: bool,
              constant: bool, jvm_field: bool, init: Option<Expr>, delegate: Option<Expr>,
              get_body: Option<Body>, set_body: Option<Body>, annotations, modifiers: KModifiers }
MethodAst += kotlin: Option<KotlinFunDecl { name, modifiers: KModifiers, type_params,
                                            receiver: Option<KType>, receiver_local: Option<LocalId>,
                                            params: [KParam], ret: KType }>
          ,  kotlin_log: [(&'static str, KLog)]
          ,  compose: Option<ComposeElision>               // §4.4, docs/VERIFY.md §6.3
ComposeElision { deleted_edges: [(BlockId, EdgeKind)],      // ids of ir_of(m); an edge is its block and kind
                 deleted_blocks: [BlockId],
                 deleted_insts: [(InstId, ComposeRole)],
                 restart: [RestartTail { class: ClassId, implementation: Option<MethodId> }] }  // one per exit
ComposeRole ::= StartRestartGroup | EndRestartGroup | UpdateScope | RestartLambda /* new, <init> */
              | GetSkipping | SkipToGroupEnd | Changed | IsTraceInProgress | TraceEventStart | TraceEventEnd
              | StartDefaults | EndDefaults | GetDefaultsInvalid | RememberedValue | UpdateRememberedValue
              | RememberKey /* a keyed test changed(k) of a remember shape: replaced, docs/VERIFY.md §6.3 */
              | RememberParam { slot: u32 } /* the And of an intrinsic test ($dirty_w & (7 << s)): replaced */
              | Empty | StartReplaceGroup | EndReplaceGroup | UpdateChangedFlags
              | StartMovableGroup /* replaced by MovableKeys */ | EndMovableGroup | JoinKey
              | Mask /* integral arithmetic, compare or phi over $changed, $default, $dirty;
                        Integer.valueOf of a mask (a function value's boxed mask) */ | Const
KParam    { local: LocalId, name, ty: KType, default: Option<Expr>, vararg: bool }
HideKind += Kotlin(KotlinHide::{DefaultStub { target: MethodId }, JvmOverload { target: MethodId },
                                Accessor(PropertyId), DataMember, InterfaceDefault, JvmStaticProxy,
                                CompanionAccessor, Delegate(PropertyId), Annotations(PropertyId),
                                Entries, ForInline, Continuation { function: MethodId },
                                WhenMapping, LambdaClass, MarkerAccessor { target: MethodId },
                                ComposeRestart, ComposeStability, ComposeSingletons})  // the rule that regenerates or absorbs it
GroupId  // a dexrs-ast newtype, which dexrs-idioms' KotlinPlan uses (dexrs-ast is below dexrs-idioms)
```

`PropertyId` names a property by its declaring class and index in `KotlinClassDecl`. Every
node that replaces removed code records what the verifier needs to re-lower it (§4's
"Verifier" lines, `docs/VERIFY.md` §2): `KCall`'s stub and masks, `When`'s mapping class and
field and the exception class of a dropped default, `KLambda`'s and `Lambda`'s folded class
and forwarder, `CallableRef`'s class, `HideKind::Kotlin`'s rule for every hidden member. The
inner-classes, field-initialiser and enum passes of `COMMON` record what they removed in
`ClassAst::folds` (a dropped constructor parameter with the field stores it fed, a field
initialiser with the constructors or `<clinit>` it came from, an enum constant with its
constructor), so that the Java lowering of `docs/VERIFY.md` §2.1 has it too; Java output does
not change: a record is written only together with the rewrite it describes, so each pass's
answer to "changed" and the fixpoint's rounds are as today. `MethodAst::compose` is set by §4.4's rows on every method they change.
`kotlin_log` is appended by the `KOTLIN` rows, in the order the fixpoint runs them (so it is
deterministic); the report aggregates it per pass and reason (§6.2), and the Java printer
ignores it.

`dexrs_ast::verify_kotlin`, `verify_kotlin_method` and `verify_kotlin_class(class, facade: bool, symbols)`
check the new nodes (`break@L` labels, an `Elvis` default that jumps only inside a body, a
`KLambda` with `suspend` only inside a suspend context, a `KCall`'s `args` naming distinct
parameters of `target` in order, a `suspend` call only inside a suspend body, a `ComposeKey`
only inside a composable's body or a `@Composable` lambda, with no `return`, `break` or
`continue` leaving its body; `facade: bool` checks facade top-level initialisers as static code
and class initialisers as instance code). The Java printer rejects every new node as a raw node
(`no Java form: <node>`), so a Kotlin node cannot reach Java output.

**Wave 3 additions.** K1 landed the definitions above so that no stage would edit the AST;
the fallback-reduction stage (Wave 3, unit `k4p`) found nine Kotlin forms missing and added
them additively, with no field of an existing type changed and no new `Stmt` variant
(Wave 3 `k4p` AST forms): the six `ExprKind` variants marked above, `PrimaryCtor::jvm`, the
header-less printing of an object's `PrimaryCtor::delegation`, and the hiding of annotation
classes' element methods (§5.2). The new variants are visited by `Expr::for_each_child{,_mut}`,
so every existing `_ =>` walk reaches their children; `ExprKind::raw_name()` is unchanged for
them and `kotlin_name()` names them (`structural equality`, `non-null cast`, `constructor
call`, `backing field`, `isInitialized`, `local delegate`). `verify_kotlin` gains four
`BodyErrorKind` variants: `BackingFieldOutsideAccessor` (`field` outside the `get_body` or
`set_body` of a property with a backing field, tracked by `KotlinBodyCx::backing_field`),
`BackingFieldAssignedInInit`, `LocalDelegateOutsideDeclaration` (`LocalDelegate` anywhere but
a declaration's initialiser) and `ObjectPrimaryParams` (an object's `PrimaryCtor` with
parameters). `--target java` output is unchanged (192 fixtures and hink byte-identical to
`k4-base`).

## 9. Settled corpus facts

The rows below originally rested on facts outside the initial corpus and were settled across
Phase 4 stages K0, K3, K4, and Wave 3 against the Kotlin fixture sets (`docs/ROADMAP.md`):

| fact | where | stage |
|---|---|---|
| the `SafeContinuation`, `intercepted` and probe roles under renaming | §2.2, §4.2 | **Settled in K4** on `kotlin-coroutines.r8o.dex` (R8 9.5.28): `SafeContinuation` survives renamed (`Lr0;`) and resolves by shape; R8 inlines `SafeContinuation.getOrThrow` and `IntrinsicsKt.intercepted` (no member; `suspendCoroutine` builds `new SafeContinuation(completion)` with no `intercepted` call), and removes `DebugProbesKt.probeCoroutineSuspended` with its `if (r === COROUTINE_SUSPENDED)` probe block; `Continuation.getContext()` survives renamed (`Lc;->b()Lt;`, with `Ld;->b()Lt;` and `Ln0;->b()Lt;` on the bases) and resolves by shape. 0 false positives against the mappings. So the `suspendCoroutine` row and both builder rows refuse on `.r8o`. On mobywatel, `getCOROUTINE_SUSPENDED` resolves to the part class (`Luq/d;->e()`) while calls go through the facade (`Luq/b;->e()`), which the step resolves; the shape probe is ambiguous there (`Lvq/g;->b`, `Lvq/g;->c`). **Settled in the fallback-reduction stage (Wave 3)** by §2.2's shape resolvers: the tie-break resolves the probe to `Lvq/g;->c` and rejects `->b`; CCI is `Lju/p;` with `initCancellability` `Lju/p;->D()V` and `getResult` `Lju/p;->x()`, `CancellableContinuation` is `Lju/n;`, and `intercepted` is called as `Luq/b;->c`, which resolves to `Luq/c;->c` (the alias set). 0 false positives against the 20 `.r8o` mappings and against a hand-verified ProGuard mapping of mobywatel's coroutine runtime (ignored APK test `coroutine_helpers_match_synthetic_mobywatel_mapping`, 0 wrong, at least 9 roles resolved, a probe-swapped mapping detected); `coroutinesx.r8o` defines a renamed CCI (`Lz;`) with no full shape site (R8 removed the probe tests), and the resolver refuses it |
| merged continuations (`CoroutineStateMachineMergeCandidates`, R8 2026) in the R8 the corpus uses | §4.15 | **Confirmed in K0** (`fixtures/README.md`): R8 9.5.28 horizontally merges `SuspendLambda` subclasses via synthetic `byte $r8$classId` (renamed `e`) in `coroutines.r8o`, `coroutinesx.r8o` and `runtime.r8o` (no `ContinuationImpl` merged); **K4**: the row recognises the real `coroutines.r8o` class `Lo;`, whose `InnerClass`/`EnclosingMethod` R8 stripped, so it is its own Java unit (§4.15) |
| R8 `--classfile` with `-applymapping` reproducing the DEX variant's renaming | §10.1 | **Confirmed in K0** (`fixtures/README.md`): reproduces DEX renaming on 863/864 shared classes (1 exception: `kotlin.Pair` in `multifile`), 19/20 entry-class and `main()` parity |
| the `$changed` slot order of receivers and the intrinsic `remember` test's form for a receiver and for a slot of `$changed1` | §4.4, slots and `remember` row | **Confirmed in K3 (correction to §4.4 draft)** on kotlinc 2.4.21 + compose-compiler-plugin + runtime 1.7.6: slot order is `context parameters -> extension receiver -> value parameters -> dispatch receiver (this)` (`Int.Badge` slot 0, `Screen.Header` `level=0`/`this=1`, `Screen.Row` `ext=0`/`width=1`/`this=2`, `Twelve` `p12=11` in `$changed1`) |
| `key` with several keys passes a tree of `joinKey` calls whose leaves are the keys in order; a primitive key is boxed | §4.4 movable-group row | **Confirmed in K3**: 1 key passes boxed value directly; 2 keys pass `c.joinKey(a, b)`; 3+ keys pass left-nested `joinKey` tree with leaves left-to-right and primitives boxed; early `return` inside `key` emits `endMovableGroup()` before returning and is refused (`compose: key: ..`) |
| a composable call that omits a defaulted argument passes its JVM type's zero value with the `$default` bit set | §4.4 composable-call row | **Confirmed in K3**: `$default` bitmask indexes value parameters only (skipping context params and extension receiver); omitted defaulted arguments pass JVM zero values |
| the singleton holder's shape and unit placement (`docs/DECOMPILE.md` §2) | §4.4 holder row | **Confirmed in K3**: `ComposableSingletons$<File>Kt` carries `k = 3` (`SyntheticClass`, not `k = 1` `object`), initializes fields in `<clinit>` via `composableLambdaInstance(KEY, tracked, new Block())` + `Op::CheckCast` to `FunctionN` before `sput-object`, in its own `UnitId` in the same package and `.kt` `SourceFile` |

The design's verification (2026-11-18, kotlinc 2.4.21, the Compose plugin bundled with it
against runtime 1.7.6, R8 9.5.28 in the `.r8o` configuration) settled the others, and the rows
now state the results: `checkNotNull(Object, String)` is kotlinc's cast to a non-null type
(§2.2, §4.8's non-null-cast row); R8 9.5.28 does not inline `throwOnFailure` but moves it
into the class that holds `Intrinsics` (§2.2); `Intrinsics.compare` lowers `Int.compareTo`
and `Long.compareTo` (§4.8); kotlinc rejects uninitialised `val`s after a throwing `init`
(§6.1); companion initialisers and `init` blocks compile into the outer class's `<clinit>`
(§4.1, §4.10); R8 inlines `throwUninitializedPropertyAccessException` and `Boxing` and may
remove a continuation's constructor when the stdlib is program input (§2.2, §4.2, §4.9); the
1.7.6 Compose skip form (§4.4). The second verification round (same versions) settled more:
the bundled Compose plugin loads into `kotlin-compiler.jar` in process and not into the
embeddable compiler (§10.2); the plugin adds `$stable` to every public class of the module,
never written or set once in `<clinit>` by a constant, and `` const val `$stable` `` in a
companion compiles to the same field (§4.4); `remember` keyed on a stable parameter compiles
to the intrinsic form; a conditional composable call is bracketed by replace groups, `key` by
a movable group, an early return repeats the restart tail with its own lambda; a constant
default needs no defaults group; a composable lambda's block method has no restart group; a
`@Composable` function type is a type annotation in the metadata, and invoking such a value
passes the Composer and a boxed mask (§4.4). K0's corpus confirmed each of these on its own
files (`fixtures/README.md`), also noting that `ComposableSingletons$LambdasKt` carries
metadata kind `k = 3` (`SyntheticClass`) rather than `k = 1` (`Class`).

## 10. Oracles and acceptance

The oracles of `docs/DECOMPILE.md` §13 carry over to Kotlin units; this section says how.
Every oracle runs with `Hooks::none()` unless it says otherwise.

### 10.1 Corpus and variants

The Kotlin fixture sets (`fixtures/src/kotlin/<set>`, the 11 of survey §2 and the 9 new sets of
`docs/ROADMAP.md` Phase 4, K0 — 20 sets in all; `legacy` compiles with `-language-version 2.0
-api-version 2.0 -Xlambdas=class -Xsam-conversions=class`, writing metadata version `2.0.0`,
because kotlinc 2.4.21 rejects `-language-version 1.9`) are built in four variants:

- `kotlin-<set>.dex`: d8 `--debug`, as today;
- `kotlin-<set>.r8.dex`: R8 keep-all, `-dontobfuscate`, `-keepkotlinmetadata`, the stdlib on
  the class path only, as today;
- `kotlin-<set>.r8o.dex`: R8 with obfuscation, the stdlib (and, for the sets that use them,
  `kotlinx-coroutines-core-jvm` and the Compose runtime) as **program input**, keeping only the
  set's entry classes (`fixtures/src/kotlin/<set>/keep.cfg`: the public top-level API the
  harness calls), `-keepkotlinmetadata`, and `-printmapping` into
  `fixtures/ref/kotlin-<set>.r8o.mapping.txt`. This exposes the renamed runtime, inlined
  intrinsics, class merging and enum unboxing (prior art §18);
- `kotlin-<set>.r8s.dex`: the same without `-keepkotlinmetadata` (metadata stripped, as in
  hink).

In the d8 and `.r8` variants the stdlib and the set's class-path libraries (kotlinx, the
Compose runtime: the set's `classpath` file) are not program code. The runtime map resolves
their roles from the program's references to them (§2.2), and every oracle and test exports
these variants with one `--kotlin-lib` per jar (§2.1), so that library callees have their
metadata ((E6), nullability, composables). In `.r8o` and `.r8s` those libraries are program
code and no `--kotlin-lib` is given; the denominators below exclude the classes that come
from them (by their original names in the mapping file).

For the obfuscated variants the build also runs R8 in `--classfile` mode with the same
configuration and `-applymapping` of the DEX run, giving class files with the same renaming
(`kotlin-<set>.r8o.jar`), which the recompile oracle's final round and the execution oracle
use as the variant's original classes (confirmed in K0, §9). The mapping files check the runtime
map (§2.2): every role resolved on an obfuscated variant must be the member the mapping names
for it, and every role the mapping shows present must be resolved, apart from roles listed
as not resolvable with their reason.

**Denominator**, per variant: the methods with code of Kotlin units that are neither synthetic
nor bridge, constructors and `<clinit>` included; members a pass hid are reported and
excluded, as in `docs/DECOMPILE.md` §13.1. The test also reports the *Kotlin coverage*: the
denominator over the same count taken on every class with metadata (methods in units that
fell back to Java are the difference). On the `.r8s` variant no unit is Kotlin (§1.2), so its
Kotlin denominator is 0 and the Java oracles of `docs/DECOMPILE.md` §13 judge it.

### 10.2 The kotlinc recompile oracle

`tools/ktcheck` (Java, built like `tools/javacheck`) runs kotlinc in process. It is compiled
and run against kotlinc 2.4.21's own compiler, `/usr/share/kotlin/lib/kotlin-compiler.jar`,
whose manifest `Class-Path` brings in the jars beside it (`kotlin-stdlib.jar`,
`kotlin-reflect.jar`, `kotlin-script-runtime.jar`, `kotlinx-coroutines-core-jvm.jar`,
`annotations-13.0.jar`). That compiler's IntelliJ classes are not relocated, so the bundled
`compose-compiler-plugin.jar` loads into it. `kotlin-compiler-embeddable` relocates them to
`org.jetbrains.kotlin.com.intellij`, and the plugin then fails with `ClassNotFoundException:
com.intellij.psi.PsiElement`; no embeddable build of the plugin is installed (checked). The
jars beside the compiler are the compiler's own run-time class path: the 1.8.0 coroutines jar
among them never joins the class path a `compile` request gives. ktcheck calls
`K2JVMCompiler.exec` once per `compile` request; two composable compilations with the plugin
in one JVM both succeed (checked, about 7 s for both). It runs with the JVM options the
`kotlinc` launcher passes (`--enable-native-access=ALL-UNNAMED
--sun-misc-unsafe-memory-access=allow`), which only silence warnings. Its `serve` command
reads one JSON request per line on standard input and writes one response per line, so one
JVM (whose start-up is most of kotlinc's 13 to 18 s per call, survey §1) serves every round
of a test run. Commands: `version`; `parse` (the syntax errors of each file, from kotlinc's
parser); `compile` (one kotlinc invocation with the options of the request, every diagnostic
with its file, UTF-16 start and end offsets computed from kotlinc's line and column,
severity, factory name and message, and the classes written); `self-test`, which among its
cases compiles one `@Composable` function with the plugin against the Compose runtime's
`classes.jar`.

The protocol is `docs/DECOMPILE.md` §13.2's with these changes:

1. Export every set of the variant with `--target kotlin`, the platform-matched class set,
   the variant's `--kotlin-lib` jars (§10.1) and `--verify report` (every oracle runs the
   verifier in report mode, §11 D8, so it measures rejections without hiding them).
2. Round 0 parses each `.kt` file; a syntax error fails its whole file group and is a printer
   bug.
3. Round k compiles **every** Kotlin file of the variant, all sets together (their packages
   are distinct), in one `compile` call per module name, JVM-default mode and string-concat
   mode (§4.7), with `-jvm-target 17 -no-stdlib -no-reflect -nowarn -Xassertions=jvm
   -module-name <module> -jvm-default=<mode> [-Xstring-concat=inline] -classpath <android.jar>:kotlin-stdlib-2.4.21.jar:kotlinx-coroutines-core-jvm-1.10.2.jar[:compose runtime classes.jar]`
   (the jars of survey §1; the jadx distribution's `kotlinx-coroutines-core-jvm-1.10.2.jar`,
   not `/usr/share/kotlin/lib/kotlinx-coroutines-core-jvm.jar`, which is 1.8.0), the set's
   Java units given to kotlinc as Java sources it reads; then javac compiles the Java units
   with kotlinc's output on its class path (`docs/DECOMPILE.md` §13.2's options). A
   `compile` call whose files declare a `@Composable` (the default, §4.4) or hold a class
   whose `$stable` field §4.4's stability row hid adds
   `-Xplugin=/usr/share/kotlin/lib/compose-compiler-plugin.jar` (the plugin bundled with
   kotlinc 2.4.21) and the Compose runtime on the class path; under `--compose-plain` no
   Kotlin file has either. Diagnostics
   attribute through the `.kt.map` as through the `.java.map`; re-export with
   `--qualify-all` for import errors and `--erase-class` (printing a class's types with star
   projections and without annotations) for header errors; forced fallbacks otherwise; at most
   6 rounds plus one.
4. Final round: the remaining files compile with the variant's original classes on the class
   path: the kotlinc output of the fixture build for the d8 and `.r8` variants (the fixture
   sources compiled at test time with the build's command, cached under
   `target-shared/oracle/<key>`), the `.r8o.jar` for `.r8o`.
5. A method recompiles when it is in the denominator, printed at tier 1 or 2, never forced,
   in a file compiled in the error-free final round.

The `compose` set is also exported with `--compose-plain`, whose files compile without the
plugin (every unit that declares or calls a composable is then Java); both rates are
printed.

**Acceptance:** at least 70% of the denominator recompiles in the d8 variant and in the `.r8`
variant, each over all Kotlin sets together; at least 40% in every set of those variants; the
`.r8o` rate reported. The test prints per set and variant the methods recompiling over the
denominator, the Kotlin coverage, the tier counts, the Java-fallback units by reason, the
removed files, and the diagnostics grouped by kotlinc's factory name.

### 10.3 Execution equivalence

`docs/DECOMPILE.md` §13.3 runs unchanged on the recompiled class files, with:

- the stdlib, `kotlinx-coroutines-core-jvm` and the Compose runtime in one loader that is the
  parent of O1, O2 and R, so their values cross loaders and project as JDK values do;
  `kotlin.Unit` projects by name, `Pair`, `Triple` and `Result` by content;
- subjects as there, plus: a function of a facade is a static method of its facade class; an
  object's member is called on its `INSTANCE`; a suspend function (metadata) is driven by a
  harness completion (`startCoroutine` on `EmptyCoroutineContext` with a recording
  completion), and its outcome is the call's return value (`COROUTINE_SUSPENDED` projected as
  a token) and the completion's result after the call; `FunctionN` and `fun interface`
  parameters get the functional domain of §13.3;
- the `.r8o` variant run against `.r8o.jar`.

**Acceptance:** no difference at all on every variant; at least 60% of callable subjects
executed in the d8 and `.r8` variants; counts as in §13.3. Composables are not subjects (they
run only inside a composition); the `compose` set's other functions are.

### 10.4 Declarations, reference profile, determinism

- **Declarations** (`docs/DECOMPILE.md` §13.4) on classes that compile: no difference in JVM
  declarations, except members kotlinc adds that the original lacks (§5.2, §4.11), which are
  listed. The Kotlin metadata of the recompiled classes is compared with the original's
  through `tools/kmdump`'s JSON (kind, flags, names, types with nullability, parameters,
  properties, `suspend`): differences reported per class; on the d8 variant at most 5% of
  compiled classes differ. A `$stable` field (§4.4's stability row) is a regenerated member
  whose constant may differ, since the plugin infers stability again over the decompiled
  classes: a differing value is reported apart, not counted as a declaration difference.
- **Reference profile** (`docs/DECOMPILE.md` §13.5), the recompiled classes dexed again with
  the variant's d8 or R8 mode: at least 90% of recompiled methods have equal profiles in the
  d8 and `.r8` variants, after following the accessors and lambda classes of both sides.
  Methods changed by §4.4's elision are excluded and reported apart: the plugin's group keys
  are computed from source positions, which recompilation changes.
- **Determinism** (`docs/DECOMPILE.md` §13.7): `--target kotlin` exports at 1 and 16 threads
  are byte-identical (`.kt`, `.kt.map`, `.java`, `.java.map`, `report.json` without timings),
  with and without the plugins enabled.

### 10.5 Java unchanged

On every fixture variant and on both applications, `--target java` exports at the verifier's
Java default (`off`) are byte-identical to the Phase 4 base commit's, `report.json` included
(without timings), with and without `--no-tidy` and with each plugin enabled. With `--verify
report` (which the oracles and stage gates also run, §11 D8) every exported file other than
`report.json` is byte-identical to the `off` export, and `report.json` differs from it only by
its `verify` section. This runs at every Phase 4 stage gate.

### 10.6 Real applications (apk)

hink and mobywatel export with `--target kotlin` with no panic. Reported: Kotlin and Java
units, Java fallbacks by reason, the tier distribution, every pass's rewrite and refusal
counts beside the survey's volumes (§4), the coroutine step's inversions and refusals, the
verifier's section (`docs/VERIFY.md` §8), and the export time. Budgets: at least 90% of the
methods with code in Kotlin units at tier 1 or 2; the 151 MB application exports with
`--target kotlin` in under 90 s on 16 threads with `--verify off`, and the time at the Kotlin
default (`enforce`) and in `report` mode is reported.

## 11. Decisions (2026-11-18, 2026-11-19)

The user decided D1 to D9 on 2026-11-18 and D10 to D12 on 2026-11-19, after the second
verification. Each lists the options that were offered and the decision; the contract above
implements it. D5 differs from the design's first recommendation, and D8 states two points
the recommendation left open (how Java reporting is turned on, and the gates' mode), as
noted.

- **D1. Language selection granularity.** (a) Per unit, metadata-gated, Java for the rest
  (§1.2); (b) whole program: Kotlin only when every class has a Kotlin form, else all Java;
  (c) per class, printing Java classes nested in Kotlin files impossible, so (c) reduces to
  (a). *Decided: (a).* It is the only option that gives mobywatel Kotlin output at all
  (54,433 of its classes have no metadata).
- **D2. Code without metadata.** (a) Never Kotlin (§1.2); (b) Kotlin for a unit whose classes
  all have a JVM-faithful form and whose code shows kotlinc's runtime by the runtime map
  (hink would print largely as Kotlin, with declarations inferred: nullability from the
  intrinsics, no properties, no `data`); (c) (b) behind an option. *Decided: (a) in Phase 4;
  (c) may come later.* Without metadata, the declarations (nullability, properties, defaults,
  `suspend`) are guesses from shapes, and a guessed declaration changes what Kotlin callers
  compile to; the metadata gate keeps every declaration exact.
- **D3. How far coroutine inversion goes, and what a refused machine does.** Scope: (a)
  jadx's (no loops, no try/catch); (b) §4.2 (loops and try ranges, tail calls, suspend and
  restricted lambdas, `suspendCoroutine`, merged continuations); (c) (b) plus kotlinx
  builders (`suspendCancellableCoroutine`, `flow { }`, `launch`) recognised as library calls.
  A refused machine: (i) the unit falls back to Java; (ii) the method prints at the listing
  tier in the Kotlin unit and its continuation class is hidden. *Decided: (b) with (i)*: the
  full exact scope, no kotlinx builders, and a machine that cannot be inverted sends its unit
  to Java (decided by the plan, §1.2). (b) is what the construction allows exactly (prior art
  §2.4); (c)'s builders are ordinary calls once the lambdas they take are recovered, and need
  no row. (i) keeps the machine readable as Java where (ii) would leave an IR listing.
  *Amended 2026-11-27 (user decision, K4):* scope (c) is taken for exactly two builders, each
  by an exact §4.2 row: `suspendCoroutineUninterceptedOrReturn` (the stdlib intrinsic) and
  `suspendCancellableCoroutine` (kotlinx, mode 1 with `initCancellability`). D3 reads "(b)
  with (i), plus two exact builder rows". Every other kotlinx builder
  (`suspendCancellableCoroutineReusable`, `flow { }`, `launch`, ..), and every region that
  names the `CancellableContinuationImpl` or `SafeContinuation` role without matching a row
  exactly, stays refused (`coroutine: kotlinx builder`). (i) is unchanged: a refusal of either
  row sends its unit to Java. The cause: at K4's first gate, 88 of the 90 fixture machines not
  rewritten came from two functions that "(b) with (i)" refused, each taking its whole unit
  to Java (`coroutines`' `intrinsic()`, with `Fetcher` by cascade, and `coroutinesx`'
  `await()`).
  *Amended 2026-12-05 (user decision, fallback-reduction stage, W3-6):*
  a suspend call's result may be typed by the callee's metadata return type: a single-assigned
  `Object` local initialised by a suspend call whose metadata return type is a concrete class
  `T` is retyped to `T`, and a `check-cast` of it to `T` or a known supertype is removed
  (§4.2, "Suspend-call results"). The trust is the one (E6) and the `L_j` cast already place
  in the metadata; the printed code differs from the original only under heap pollution
  (a callee returning a non-`T`).
- **D4. Coroutines under the Java target.** (a) Unchanged (§4.2); (b) jadx's linearized
  pseudo-Java with an `await` marker, which does not compile; (c) a comment per suspension
  point, code unchanged. *Decided: (a).* Java output must not change unless a stage says so,
  and (b) breaks the recompile oracle; (c) is harmless and could be a later Java-target rule.
- **D5. Compose.** The design first offered (a) composables as plain Kotlin with their
  Composer and mask parameters, (b) elided `@Composable` functions by default, (c) (a) by
  default and (b) behind an option, and recommended (c). The verification showed that (a)
  does not compile: the metadata hides the Composer and mask parameters from every Kotlin
  caller (§4.4). *Decided: elided by default*: a composable prints as its `@Composable`
  source form, recompiled with the Compose plugin (§4.4, §10.2), verified by
  canonicalisation only and marked (`docs/VERIFY.md` §6.3); `--compose-plain` sends every
  unit that declares or calls a composable to Java, which is exact. A unit whose composables
  the rows cannot elide completely is Java in both modes (§6.2).
- **D6. Parameter checks R8 removed.** A parameter printed non-null from metadata gets a
  check from kotlinc that an R8 build no longer has (mobywatel has none). (a) Accept and
  count them (`param-check-added` in the report; the verifier accepts the check as a
  canonical difference, `docs/VERIFY.md` §3); (b) print such parameters `T?`, which adds no
  check but changes the declaration Kotlin callers see; (c) drop such methods a tier.
  *Decided: (a).* The difference shows only when `null` reaches a parameter the source
  declared non-null, and (b) and (c) make every method of an R8 build worse.
- **D7. `@Metadata` in Java output.** The annotation is 23.7% of mobywatel's Java bytes.
  (a) Keep (Java output unchanged); (b) a Java-target rule printing it as a one-line comment
  with the decoded kind; (c) hide it. *Decided: (a) in Phase 4*; (b) would be its own later
  stage, since it is a Java-target change.
- **D8. Verifier defaults.** (a) Off unless asked; (b) `report` (verify, record, change
  nothing); (c) `enforce` (a rejected method drops a tier). Per target. *Decided:* Kotlin
  `enforce`; Java `off` by default, so Java exports stay byte-identical, `report.json`
  included; `--verify report` turns the Java report on (`--verify off|report|enforce`,
  `docs/VERIFY.md` §7); the fixture oracles and the stage gates always run the verifier in
  `report` mode, so they measure rejections without hiding them. The design had assumed the
  same Java default; the decision was confirmed after the verification asked whether Java
  should report by default.
- **D9. What "isomorphic modulo names" admits.** (a) A strict bijection of blocks and values
  after canonicalisation, which rejects every method whose structuring duplicated a tail; (b)
  the simulation of `docs/VERIFY.md` §4, which lets several re-lowered blocks match one
  original block and is a bijection where nothing was duplicated. *Decided: (b).* Tail
  duplication is a recorded structuring rule (`docs/STRUCTURE.md` §2, step 3) that
  re-lowering cannot undo, and (b) is still exact: every execution of one side is one of the
  other.
- **D10. Intrinsic `remember`.** The 2.4.21 plugin compiles a `remember` key that is a stable
  parameter to a test of that parameter's `$dirty` bits, not to a `changed` call. (a) Refuse:
  the unit is Java (the conservative rule of the second revision); (b) map each tested bit
  group back to its parameter by slot (§4.4) and print `remember(p) { .. }`. *Decided: (b)*,
  under the canonical check `RememberKeys` of `docs/VERIFY.md` §6.3, which compares the printed
  keys, parameters included, with the reference's tests; not the strict Java fallback. A test
  of another form, of a slot that is no real parameter, or of a defaulted parameter is still
  refused (§4.4's `remember` row).
- **D11. Stage-gate counting.** A construct in a candidate unit that is Java only because a
  stage that owns its fallback (§6.3) has not merged: (a) count it as not rewritten at every
  gate, which makes K2a's, K2b's and K3's thresholds unreachable before K4 lands; (b) defer it.
  *Decided: (b)*: at the K2a, K2b and K3 gates such an instance is left out of the denominator
  and reported apart, and K5 reports every rate again with nothing deferred
  (`docs/ROADMAP.md` Phase 4, Measurement).
- **D12. `key(..) { }`.** (a) Refuse: a unit with a movable group is Java; (b) give the AST a
  key-block form. *Decided: (b)*: K1's AST gains `Stmt::ComposeKey` with its printing and
  `verify` check (§8), and K3's movable-group row (§4.4) recognises the group and builds it;
  the verifier compares the keys through `MovableKeys` (`docs/VERIFY.md` §6.3).
