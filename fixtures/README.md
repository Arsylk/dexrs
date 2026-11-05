# Fixture corpus

Every DEX under `fixtures/dex/` is built from a source set under `fixtures/src/`
by `scripts/build-fixtures.sh`, or copied from `fixtures/external/`. For every
DEX there is a `dexdump -d -f` listing and a `baksmali` disassembly under
`fixtures/ref/`, and for every fixture file a listing of the Go reference
dumper `tools/refdump`. Built files and references are committed so that the
tests run without the toolchain; rerun the script after changing a source set.

```
fixtures/src/java/<set>/      -> fixtures/dex/java-<set>.dex, java-<set>.release.dex,
                                 java-<set>.r8.dex
fixtures/src/kotlin/<set>/    -> fixtures/dex/kotlin-<set>.dex, kotlin-<set>.r8.dex
fixtures/src/smali/<set>/     -> fixtures/dex/smali-<set>.dex
fixtures/external/<name>.dex  -> fixtures/dex/external-<name>.dex
fixtures/external/<name>.apk  -> fixtures/dex/external-<name>.apk
fixtures/ref/<name>.dexdump.txt      dexdump -d -f  (gzipped for the external set)
fixtures/ref/<name>.baksmali/        one .smali per class (gzipped for the external set)
fixtures/ref/<name>.refdump.txt      tools/refdump listing of the whole fixture file
                                     (gzipped for the external set)
```

Corpus size: 99 DEX files and 1 APK (4.2 MB) with 101 reference pairs
(16.0 MB), 100 refdump listings (2.3 MB), 100 refmodel listings (0.5 MB) and
100 Kotlin metadata files (0.6 MB), 23.6 MB of content (27 MB on disk) in all.
The references of the external set are gzip-compressed (`gzip -n -9`, so they
are reproducible) because they are about 70 MB plain;
`EXTERNAL_REF_GZIP=0 scripts/build-fixtures.sh` writes them plain. All other
references are plain text.

The dexdump and baksmali references of an APK are recorded per DEX entry, for
the entries `dexrs-container` loads (`Artifact::dex_entries`): the top-level
`classes.dex`, `classes2.dex`, ... in numeric order (`classesN.dex` for `N` of
2 or more without a leading zero), or, only when there is none at the top
level, the same names in subdirectories, by directory and then number. An
entry's references are named after the APK and the entry's path without `.dex`,
every `/` replaced by `.`, as `dexrs_testkit::Fixture::entry_ref_name` names
them: the entries of `external-multidex.apk` are `external-multidex.classes`
and `external-multidex.classes2`, and an entry `base/dex/classes.dex` would be
`<apk>.base.dex.classes`. The refdump listing of an APK covers all of its DEX
entries, one `dex` line each.

Package names are `fx.java.<set>`, `fx.kotlin.<set>` and `fx.smali.<set>`, so a
class name says which set it came from.

## Toolchain and command lines

Versions used for the committed files: javac 25.0.3 (JetBrains Runtime) with
`--release 17`, kotlinc 2.4.21, d8 9.2.4 (Android build-tools 37.0.0), R8 9.5.28,
smali/baksmali 3.0.10, dexdump from build-tools 37.0.0, `android.jar` of the
newest installed platform as the library for d8 and R8 (the JDK is used when no
SDK is found). `MIN_API` defaults to 26, which selects DEX version 038; the smali
`opcodes` set asks for API 28 (DEX 039) and the smali `v040` set for API 30
(DEX 040, which smali 3.0.10 writes from API 30 on; d8 9.2.4 writes 039 for every
API level from 28). The script locates the jars in a jadx
distribution (`JADX_LIB`, default `/opt/github/jadx/jadx-cli/build/install/jadx/lib`);
`SMALI_CP`, `R8_JAR`, `KOTLIN_STDLIB`, `ANDROID_JAR` and the tool names can all
be overridden through the environment.

Java (`fixtures/build/java-<set>/` is scratch space, ignored by git):

```
javac -g -parameters --release 17 -encoding UTF-8 -Xlint:none [javac.flags] \
      -d classes @sources.txt
d8 [jvm.flags] --debug   --min-api 26 --lib $ANDROID_JAR [d8.flags] --output debug   classes/**/*.class
d8 [jvm.flags] --release --min-api 26 --lib $ANDROID_JAR [d8.flags] --output release classes/**/*.class
java [jvm.flags] -cp r8-9.5.28.jar com.android.tools.r8.R8 --release --min-api 26 --no-minification \
     --lib $ANDROID_JAR --pg-conf fixtures/src/java/r8-default.cfg [d8.flags] \
     --output r8 classes/**/*.class
cp debug/classes.dex   fixtures/dex/java-<set>.dex
cp release/classes.dex fixtures/dex/java-<set>.release.dex
cp r8/classes.dex      fixtures/dex/java-<set>.r8.dex
```

The R8 variant is the one `docs/DECOMPILE.md` §13.1 specifies: the set's
`d8.flags` go to R8 as well, and `fixtures/src/java/r8-default.cfg` holds
exactly `-keep class ** { *; }`, `-dontobfuscate` and `-keepattributes *`, so
that R8 optimises method bodies while every class and member keeps its name
and attributes. `sources.txt` lists the set's `.java` files except those under
`harness/`, the directory where a set may keep drivers of the execution oracle
(`docs/DECOMPILE.md` §13.3), which are compiled against the set's classes at
test time and are not part of the fixture. The options of `jvm.flags` reach
d8 through the `-J` prefix of the SDK's d8 launcher (`-Dname=value` is passed
as `-JDname=value`, ahead of every other argument) and the java that runs R8
as they are.

Kotlin:

```
kotlinc -jvm-target 17 -nowarn -no-stdlib -classpath kotlin-stdlib-2.4.21.jar [kotlinc.flags] \
        -d classes fixtures/src/kotlin/<set>/**/*.kt
d8 [jvm.flags] --debug --min-api 26 --lib $ANDROID_JAR --classpath kotlin-stdlib-2.4.21.jar \
   [d8.flags] --output debug classes/**/*.class
java [jvm.flags] -cp r8-9.5.28.jar com.android.tools.r8.R8 --release --min-api 26 --no-minification \
     --lib $ANDROID_JAR --classpath kotlin-stdlib-2.4.21.jar \
     --pg-conf fixtures/src/kotlin/r8-default.cfg --output r8 classes/**/*.class
cp debug/classes.dex fixtures/dex/kotlin-<set>.dex
cp r8/classes.dex    fixtures/dex/kotlin-<set>.r8.dex
```

`r8-default.cfg` keeps every class and member under its own name
(`-keep class ** { *; }`, `-dontobfuscate`, `-keepattributes *`,
`-keepkotlinmetadata`) so that R8 only optimises method bodies; a set can
replace it with its own `proguard.cfg`. The stdlib stays on the classpath, so
no stdlib class is in the DEX.

smali:

```
java -cp $SMALI_CP com.android.tools.smali.smali.Main assemble --api 26 \
     -o fixtures/dex/smali-<set>.dex fixtures/src/smali/<set>/**/*.smali
```

References, for every DEX and for every DEX entry of an APK (extracted under
`fixtures/build/<apk>/` first):

```
dexdump -d -f fixtures/dex/<name>.dex > fixtures/ref/<name>.dexdump.txt
java -cp $SMALI_CP com.android.tools.smali.baksmali.Main d --sequential-labels \
     -o fixtures/ref/<name>.baksmali fixtures/dex/<name>.dex
```

and for every fixture file, with Go 1.27.1 or newer
(`tools/refdump/regen-fixtures.sh`, which vets and tests the tool first):

```
tools/refdump/bin/refdump -q -o fixtures/ref/<name>.refdump.txt fixtures/dex/<name>.dex
```

Per-set override files, all optional, in `fixtures/src/<lang>/<set>/`:

| file            | effect                                                              |
|-----------------|---------------------------------------------------------------------|
| `api`           | API level for `d8`/R8 `--min-api` or smali `--api` (default 26)     |
| `javac.flags`   | extra javac arguments, one per line                                 |
| `kotlinc.flags` | extra kotlinc arguments, one per line                               |
| `d8.flags`      | extra d8 arguments, one per line: Java sets pass them to both d8 variants and to R8, Kotlin sets to the d8 variant |
| `jvm.flags`     | options of the JVM that runs d8 and R8, one per line, for every variant |
| `proguard.cfg`  | R8 configuration replacing `fixtures/src/<lang>/r8-default.cfg`     |

`ONLY="java/arith smali external" scripts/build-fixtures.sh` rebuilds only the
named sets in place. A full run wipes `fixtures/dex`, `fixtures/ref` and
`fixtures/build` first. Either run then rewrites the refdump listings of the
fixture files it built, through `tools/refdump/regen-fixtures.sh`, when a `go`
is on `PATH`; without one, a full run keeps the listings it found across the
wipe, and either run warns that those of the rebuilt fixtures may be stale. The
script ends by checking that every source set produced its DEX, that every DEX
and every DEX entry of an APK has both references, that every fixture file has
its refdump listing, and that the DEX entries it took from each APK are the
`dex` lines of that APK's refdump listing (which the `refdump_diff` test in
turn compares with what `dexrs-container` loads). Two full runs produce
identical trees: no absolute path, timestamp or other machine-specific detail
reaches the output (dexdump is always given the repository-relative path).

## Java sets (javac, then d8 debug, d8 release and R8)

| set            | exercises                                                                                     |
|----------------|-----------------------------------------------------------------------------------------------|
| arith          | every int/long/float/double operator; literal forms that select `/lit8`, `/lit16`, `rsub-int` and plain `const` operands; compound assignment for `/2addr`; shifts, negation, `not`; `cmp-long`, `cmpl/cmpg-float`, `cmpl/cmpg-double` from `<`, `>`, `==` |
| arrays         | `new-array` of every element type; `filled-new-array` and `/range` (7 elements); `fill-array-data` for widths 1, 2, 4, 8 and odd counts; multi-dimensional and jagged arrays; `aget`/`aput` of every type; `array-length`; clone and `System.arraycopy` |
| conditions     | every `if-*` and `if-*z`; null checks; ternaries, nested ternaries; `&&`/`||` short circuit; eager boolean operators; nested if/else chains; comparisons of long, float, double, char, byte |
| loops          | for, while, do-while; break/continue with and without labels; infinite loop with a return inside; enhanced for over arrays and `Iterable`; side effects in conditions; multi-exit loops |
| switches       | packed (dense, negative start, small holes), sparse, single-case, two-case, default-only; string switch with colliding hash codes (`Aa`/`BB`); enum switch via `$SwitchMap$`; char/byte/short switches; fallthrough; nested; switch inside a loop; arrow-form switch expressions |
| trycatch       | nested try; finally on normal and exceptional paths; nested finally; multi-catch; two ranges with equal handlers; ordered catch clauses; catch-all; try around a loop and inside a loop; rethrow, wrap, throw inside finally and inside a handler; try-with-resources with one and two resources; synchronized plus try; four-level nesting |
| synchronize    | synchronized blocks on a field, `this`, a class literal and an expression; synchronized instance and static methods (flag only); nested monitors; early return and exceptions inside the block; wait/notify |
| invoke         | `invoke-static`, `-virtual`, `-interface`, `-super` (class and interface default), `-direct` (constructors, private); all five `/range` forms through six-argument and wide-mixed signatures; constructor chaining; varargs with 0, 1, n and array arguments; chained calls; recursion |
| inner          | static nested, nested-in-nested, inner with private outer access (`-$$Nest$` accessors synthesised by d8), `Inner.this`, `outer.new Inner()`, anonymous classes, a local class capturing a local, capturing and non-capturing lambdas, method references of every kind, all desugared by d8 into synthetic classes |
| invokedynamic  | the same lambda and method-reference shapes compiled with `d8 --no-desugaring` (`d8.flags`) and `-XDstringConcat=inline` (`javac.flags`): 13 `invoke-custom` call sites with `LambdaMetafactory`/`altMetafactory` bootstraps, `call_site_ids`, `method_handle_ids` of the static, instance and constructor kinds, a serializable lambda with flag arguments |
| generics       | generic class, inner class using the outer parameter, bounded and recursive bounds, generic superclass and interface, wildcards (`?`, `? extends`, `? super`), intersection bound, generic arrays, generic throws, raw types, generic varargs: `Signature` annotations on classes, fields and methods |
| annotations    | runtime-visible annotations on class, field, method, constructor, parameter, enum constant and annotation element; every value kind Java can express (byte, short, char, int, long, float, double, boolean, string, type, enum, arrays of each, nested annotation, arrays of annotations); annotation defaults (`AnnotationDefault`); `Throws`, `Signature`, `EnclosingClass`, `EnclosingMethod`, `InnerClass`, `MemberClasses` system annotations; `@Deprecated`, `@FunctionalInterface`. The `@BuildOnly` (CLASS retention) and `@SourceOnly` annotations are in the source but d8 9.x drops both; build-visible annotations are in the smali `misc` set |
| enums          | simple, empty and single-constant enums; fields and constructors; constant-specific bodies (abstract method); enum implementing an interface with a static initializer; `$SwitchMap$` switches over two enums; `values`, `valueOf`, `name`, `ordinal`, `compareTo`; `EnumSet`/`EnumMap` |
| types          | instance and static fields of every width with `iget/iput/sget/sput` of every type; every conversion opcode (`int-to-byte` ... `double-to-float`) including chains; narrow-type arithmetic; compound assignment on narrow fields; boolean operators as int ops; `instance-of` and `check-cast` with class, interface, primitive-array and object-array types; class literals (primitive `TYPE` fields vs `const-class`); wide values in odd registers; boxing and unboxing |
| debuginfo      | named parameters of every type; nested scopes with the same name and register reused for int, String and long; many simultaneously live locals; line numbers across if/loop/switch/try blocks and multi-line expressions; `this`; late-starting and early-ending locals; a generic local with a signature; an empty method; a lambda |
| interfaces     | interface constants (static values on an interface), abstract, default, static, private and private static interface methods; `Iface.super.m()`; diamond default resolution; abstract class overriding a default; a functional interface with a default combinator; marker, generic and nested interfaces |
| strings        | MUTF-8 two-byte, three-byte and surrogate-pair sequences, lone surrogates, embedded NUL, control characters, `￿`, the empty string, a 2 KB literal; string concatenation of every primitive (StringBuilder chains after desugaring); every `StringBuilder.append` overload; a string switch with colliding hash codes and non-ASCII cases; code-point iteration; formatting and conversions |
| statics        | compile-time constants of every type (`static_values` of every primitive kind, strings including NUL and empty, `NaN`, infinity, `￿`); a reference field left null ahead of initialised fields so the encoded array spells out `VALUE_NULL`; values that need `<clinit>` (class literal, arrays, objects, `nanoTime`, enum); a static block; interface constants; instance initializer block and constructor chaining; non-final statics of every type written and read |
| java17         | the Java 17 constructs the other sets lack, each reachable from static methods with primitive or `String` parameters that the execution oracle can call. Records below API 34, which d8 and R8 desugar into subclasses of the synthetic `com.android.tools.r8.RecordTag` (d8 adds `$record$equals` and `$record$getFieldsAsObjects` methods and `D8$$SyntheticClass` helpers such as `Records$Mixed$0`, R8 inlines them): components of every primitive kind and a reference, a static field, compact, explicit and non-canonical constructors, an overridden accessor, a generic record, an array component, an empty record implementing an interface, a local record. Sealed hierarchies: a sealed interface with `permits`, a sealed abstract class and a top-level sealed interface whose permitted subclasses javac infers, with final, `non-sealed` and record subtypes (at API 26 d8 and R8 write no `dalvik.annotation.PermittedSubclasses`, so they reach the DEX without their lists of permitted subclasses). Pattern-matching `instanceof` in if chains, conjunctions, negated tests whose binding outlives the if, conditional expressions, loop conditions and an `equals`. Switch expressions with `yield` in old-style and arrow arms, several labels per arm, string, char and enum subjects, an exhaustive enum switch without `default`, throwing arms, nesting, a switch as an argument, and `yield` after a loop and from a try and its catch. Text blocks with incidental indentation, `\s`, a line continuation, quotes, non-ASCII text and a surrogate pair. `assert` with messages of several types (each selects another `AssertionError` constructor), in a loop, in a constructor and a nested class; d8 and R8 remove assertion code by default, so `d8.flags` keeps it with `--force-passthrough-assertions` |
| records34      | API 34 (`api`) and `-Dcom.android.tools.r8.emitRecordAnnotationsInDex=true` (`jvm.flags`): d8 9.2.4 and R8 9.5.28 desugar records at every API level by default (below 35 into `RecordTag` subclasses, from 35 into `java.lang.Record` subclasses with generated `equals`, `hashCode` and `toString` and no annotation), and this property of both keeps them as records. Two records with a `java.lang.Record` superclass and a `dalvik.annotation.Record` annotation (`componentNames`, `componentTypes`, `componentSignatures` with a `VALUE_NULL` element for the non-generic component, `componentAnnotations`, `componentAnnotationVisibilities`), whose `equals`, `hashCode` and `toString` are `invoke-custom` call sites of `java.lang.runtime.ObjectMethods.bootstrap` with `instance-get` method handles; a compact constructor, a generic record with a bounded type variable, a runtime-visible annotation on a component, and a sealed interface carrying `dalvik.annotation.PermittedSubclasses`, which d8 and R8 write from API 34 |

The release variants (`d8 --release`) drop local-variable debug info and let d8
optimise, so the same source appears with and without `.local` entries and with
different register allocation. The R8 variants keep every class and member
under its own name but inline, fold constants, remove dead code and merge or
drop synthetic classes, so `java-<set>.r8.dex` may hold fewer classes than the
d8 builds (R8's desugared records, for example, have no `$record$` helper
methods and no helper classes).

## Kotlin sets (kotlinc + d8 debug, and R8 release)

| set          | exercises                                                                                     |
|--------------|-----------------------------------------------------------------------------------------------|
| basics       | top-level functions and properties (val, var, computed getter, `const`), a class with custom accessors and a private setter, nullable types, safe calls, elvis with throw/return, `!!`, smart casts, scope functions, nullable primitives, `Unit` |
| classes      | data classes (equals/hashCode/toString/copy/componentN), sealed class and sealed interface hierarchies with `when`, enum with properties and a constant-specific override, `object`, companion objects (named and with `const`), nested and inner classes, interface with default members, abstract class, secondary constructors and init blocks, equals/hashCode/toString overrides |
| functions    | default arguments (`$default` bridges), named arguments, vararg and spread, extension functions and properties (including nullable receiver), infix, operator overloading (`plus`, `get`, `invoke`, `compareTo`, `contains`, `inc`, `unaryMinus`), local functions, `tailrec`, `inline` with `noinline`/`crossinline`, `reified`, higher-order functions, non-local return, function types with receivers, `Nothing` |
| lambdas      | lambdas stored in properties and passed as arguments, closures capturing a `var` (`Ref.IntRef`/`LongRef`), SAM conversion to `Runnable`, `Callable`, `Thread`, `Comparator` and a Kotlin `fun interface`, function references (top-level, bound, unbound, extension, constructor, property), labeled returns, anonymous functions, lambdas capturing `this` |
| control      | `when` with int/enum/string subjects, ranges and `!in`, without a subject, on a sealed class, with `val` subject and type checks; `for` over ranges (`..`, `downTo`, `step`, `until`, `..<`, `reversed`, char ranges), collections with index and destructuring; while/do-while; labeled break/continue; infinite loop with return; `try` as an expression; elvis with `continue` |
| strings      | templates with expressions and nested templates, every primitive in a template, escapes, raw strings with `trimIndent`/`trimMargin`, `buildString`, concatenation, a `const val` with multi-byte and surrogate content, `repeat`, comparisons and common operations, `when` on string predicates, char iteration, `format` |
| collections  | `listOf`/`mapOf`/`setOf`/mutable factories and typed arrays, `map`/`filter`/`sortedBy`/`groupBy`/`flatMap`/`fold`/`joinToString`/`forEachIndexed` chains, destructuring of data classes, `Pair`, `Triple`, map entries and lists, `partition`, `zip`/`unzip`/`associate`, sequences and windows, iterator mutation, null-safe lookups |
| coroutines   | `suspend` functions calling each other (state machines with several suspension points), suspension inside a loop with live locals, `try`/`catch`/`finally` around suspension points, suspend lambdas and function types, `suspendCoroutineUninterceptedOrReturn`, suspending members and extensions, `sequence { yield; yieldAll }` and `iterator {}` builders, driven by a hand-written `Continuation` through `startCoroutine` (stdlib only, no kotlinx) |
| delegation   | class delegation (`by` an interface instance with one override), `by lazy` (both modes), `Delegates.observable`/`vetoable`/`notNull`, a custom `ReadWriteProperty`, a `ReadOnlyProperty` lambda, map delegation, delegation to another property, local and top-level delegated properties |
| generics     | declaration-site variance (`out`, `in`), use-site projections, star projection, bounded and recursive bounds, `where` clauses, generic extension functions, `Nothing` as a bottom type in a sealed `Maybe`, generic interface implementations and composition, reified typed array creation |
| special      | `lateinit` with `isInitialized`, `const val`, `@JvmStatic`, `@JvmField`, `@JvmOverloads` on a constructor and a method, `@JvmName` on functions and the file, `@Throws`, an inline value class (mangled member names, boxing), `typealias`, `Nothing`-returning functions, `Unit` as a value, platform-type interop |

The R8 variants keep every class and member but inline, fold constants and
remove dead code, so the same program appears in its unoptimised and its
optimised shape. All variants carry `@kotlin.Metadata` on every class.

## smali sets (smali assembler)

| set       | api | exercises                                                                                    |
|-----------|-----|----------------------------------------------------------------------------------------------|
| opcodes   | 28  | every one of the 224 defined opcodes at least once, grouped by family in `Opcodes.smali`: all move forms including `/from16` and `/16` for the three kinds, every const form (`const/4`, `/16`, plain, `/high16`, `const-wide/16`, `/32`, plain, `/high16`, `const-string`, `const-string/jumbo`, `const-class`, `const-method-handle` of every handle kind, `const-method-type`), monitor ops, every array, field and invoke form (including `/range`), every unary, binary, `/2addr`, `/lit16` and `/lit8` operator, every branch, `invoke-polymorphic` and `/range`, `invoke-custom` and `/range` with call sites carrying int, long, float, double, string, type, method type and method handle extra arguments (`Bootstrap.smali`); `Base.smali` and `Iface.smali` are the super and interface targets |
| payloads  | 26  | `packed-switch` with a negative first key and with a single entry; `sparse-switch` with keys spanning the int range and an empty one; `fill-array-data` for widths 1, 2, 4 and 8 with odd element counts, a one-element and an empty table; payloads placed between instructions; a 65-element wide table |
| registers | 26  | v15/v16 boundary of the 4-bit forms, v255/v256 boundary of the 8-bit forms, v65534 in a 65535-register frame through every 16-bit register form, wide pairs straddling both boundaries, six- and seven-argument `/range` invokes, a `/range` invoke starting above v255, field access at v15, wide parameters at odd registers |
| control   | 26  | explicit `goto`, `goto/16`, `goto/32`; a backward `goto/16` that needs 16 bits (a 64-element payload in between) and forward and backward `goto/32` that need 32 bits (an 8200-element eight-byte payload, 32800 code units, in between); unreachable code after `return`, `goto` and `throw`; a branch from outside into the middle of a try range; loops with three exits; nested loops sharing an exit with a switch inside; do-while; a loop whose only exit is a throw; empty if arms |
| trycatch  | 26  | four nested try ranges with distinct handlers; one range with three typed handlers and a catch-all; two ranges with identical handler lists; catch-all only; a handler inside another try whose handler is inside a third; a try range ending exactly at a payload; rethrow with a nested range over the handler; a try covering the whole body including a loop; adjacent small ranges; the javac shape of `synchronized` |
| strings   | 26  | MUTF-8 edge cases as `const-string`, `const-string/jumbo`, static field values and annotation elements: the empty string, embedded and lone NUL, two-byte and three-byte sequences, surrogate pairs including the highest and lowest, lone and reversed surrogates, control characters, a 320-character string, non-ASCII member names, a hand-written string switch with colliding hash codes |
| debug     | 26  | `.source`, `.param` with and without names and with a signature, `.prologue`/`.epilogue`, `.line` with small and large forward jumps and backward jumps, `.local` with and without a signature, `.end local`, `.restart local`, one register holding int/String/long locals in sequence, a method with no debug info, native method, `.local` on parameter registers |
| misc      | 26  | annotations with every encoded value kind written by hand, including `null`, field, method, method handle and method type values, nested arrays and sub-annotations; `AnnotationDefault`, `MemberClasses`, `EnclosingClass`, `InnerClass`, `Signature`, `Throws` system annotations; a build-visibility annotation; static field initial values of every kind the DEX verifier accepts (primitives, null, string, type); access flags: `synthetic`, `bridge`, `varargs`, `declared-synchronized`, `strictfp`, `native`, `volatile`, `transient`, `final`, `abstract`, `enum`; an interface with a constant, two annotation classes, an enum written by hand with `$VALUES`/`values()`/`valueOf()`, an abstract class |
| v040      | 30  | a DEX version 040 file, and the characters version 040 added to SimpleName, in member names: the space U+0020, the no-break space U+00A0, each of the spaces U+2000 to U+200A and the narrow no-break space U+202F, between letters, as the whole name (a single space) and at both ends (` x `); fields and methods with these names read, written and called, so that the names appear in `field@` and `method@` operands too. Class names keep to plain ASCII, since the baksmali comparison of `dexrs-format` writes descriptors without the backticks baksmali puts around such segments |

Limits of the toolchain that shaped these sets: smali cannot emit two switch
instructions sharing one payload and insists on a `.super` directive; the DEX
verifier in dexdump rejects enum, method-handle and method-type static field
values (they are legal in annotations); `.registers` is at most 65535, so
v65534 is the highest register; the conditional branches have 16-bit offsets, so
the far backward jump in `control` goes through `goto/32`.

## External set

`fixtures/external/` is the Go `dexfile` fixture set with its own dexdump
oracles: `v035.dex`, `v037.dex`, `v038.dex`, `v039.dex`, `v041.dex` (one program
at each of the DEX versions 035, 037, 038, 039 and 041; version 040 is the smali
`v040` set), `container041.dex` (DEX 041 container with several
sections), `release.dex`, `tiny.dex`, `multidex.apk` (`classes.dex`,
`classes2.dex`, a manifest, resources and junk entries), plus `malformed/` inputs
for the robustness tests, which the script leaves alone. The script copies the
DEX and APK files to `fixtures/dex/external-<name>` and records gzipped
references. baksmali 3.0.10 reads only the first section of the 041 container,
so `external-container041.baksmali` covers 13 classes while the dexdump
reference lists every section.
