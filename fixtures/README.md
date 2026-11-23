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
fixtures/src/deobf/<set>/     -> fixtures/dex/deobf-<set>.dex, deobf-<set>.release.dex,
                                 deobf-<set>.r8.dex
fixtures/src/kotlin/<set>/    -> fixtures/dex/kotlin-<set>.dex, kotlin-<set>.r8.dex,
                                 kotlin-<set>.r8o.dex, kotlin-<set>.r8s.dex,
                                 fixtures/dex/kotlin-<set>.r8o.jar
fixtures/src/smali/<set>/     -> fixtures/dex/smali-<set>.dex
fixtures/external/<name>.dex  -> fixtures/dex/external-<name>.dex
fixtures/external/<name>.apk  -> fixtures/dex/external-<name>.apk
fixtures/ref/<name>.dexdump.txt      dexdump -d -f  (gzipped for the external set)
fixtures/ref/<name>.baksmali/        one .smali per class (gzipped for the external set)
fixtures/ref/<name>.refdump.txt      tools/refdump listing of the whole fixture file
                                     (gzipped for the external set)
fixtures/ref/<name>.refmodel.txt     tools/refmodel listing (gzipped for the external set)
fixtures/ref/<name>.kotlin-metadata.json
                                     tools/kmdump JSON (gzipped for the external set)
fixtures/ref/kotlin-<set>.r8o.mapping.txt
                                     R8 ProGuard mapping of the .r8o variant
fixtures/ref/kotlin-<set>.classpath  Maven coordinates and SHA-256 of the set's jars
```

Corpus size: 191 DEX files, 1 APK and 20 `.r8o.jar` class-file archives (7.0 MiB content,
7.5 MB on disk in `fixtures/dex/`) with 193 dexdump/baksmali reference pairs, 192 refdump
listings, 192 refmodel listings, 192 Kotlin metadata files, 20 R8 mapping files and 20
recorded class-path files (65.5 MiB content, 77 MB on disk in `fixtures/ref/`), 72.5 MiB of
content (85 MB on disk) in all. The 20 Kotlin sets account for 80 DEX files (1.88 MiB) and
20 `.r8o.jar` archives (1.31 MiB); rebuilding all Kotlin sets (`ONLY=kotlin`) takes about
5.5 minutes on a loaded machine.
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
kotlinc -jvm-target 17 -nowarn -no-stdlib -classpath $KT_CP [plugins] [kotlinc.flags] \
        -d classes fixtures/src/kotlin/<set>/**/*.kt
d8 [jvm.flags] --debug --min-api 26 --lib $ANDROID_JAR [--classpath $jar ...] \
   [d8.flags] --output debug classes/**/*.class
java [jvm.flags] -cp r8-9.5.28.jar com.android.tools.r8.R8 --release --min-api 26 --no-minification \
     --lib $ANDROID_JAR [--classpath $jar ...] \
     --pg-conf fixtures/src/kotlin/r8-default.cfg --output r8 classes/**/*.class
java [jvm.flags] -cp r8-9.5.28.jar com.android.tools.r8.R8 --release --min-api 26 \
     --lib $ANDROID_JAR --pg-conf fixtures/src/kotlin/r8o-default.cfg \
     --pg-conf fixtures/src/kotlin/<set>/keep.cfg --pg-conf metadata.cfg \
     --pg-map-output r8o.mapping.txt --output r8o classes/**/*.class $KT_JARS
java [jvm.flags] -cp r8-9.5.28.jar com.android.tools.r8.R8 --release --min-api 26 \
     --lib $ANDROID_JAR --pg-conf fixtures/src/kotlin/r8o-default.cfg \
     --pg-conf fixtures/src/kotlin/<set>/keep.cfg \
     --pg-map-output r8s.mapping.txt --output r8s classes/**/*.class $KT_JARS
java [jvm.flags] -cp r8-9.5.28.jar com.android.tools.r8.R8 --release --classfile \
     --lib $JDK_HOME --lib $ANDROID_JAR --pg-conf fixtures/src/kotlin/r8o-default.cfg \
     --pg-conf fixtures/src/kotlin/<set>/keep.cfg --pg-conf metadata.cfg \
     --pg-conf applymapping.cfg --output r8o.jar classes/**/*.class $KT_JARS
cp debug/classes.dex fixtures/dex/kotlin-<set>.dex
cp r8/classes.dex    fixtures/dex/kotlin-<set>.r8.dex
cp r8o/classes.dex   fixtures/dex/kotlin-<set>.r8o.dex
cp r8s/classes.dex   fixtures/dex/kotlin-<set>.r8s.dex
cp r8o.jar           fixtures/dex/kotlin-<set>.r8o.jar
cp r8o.mapping.txt   fixtures/ref/kotlin-<set>.r8o.mapping.txt
```

`r8-default.cfg` keeps every class and member under its own name
(`-keep class ** { *; }`, `-dontobfuscate`, `-keepattributes *`,
`-keepkotlinmetadata`) so that R8 only optimises method bodies; a set can
replace it with its own `proguard.cfg`. For the d8 and `.r8` variants the stdlib
and any extra libraries named in the set's `classpath` file stay on the class
path only, so no library class enters the DEX. For `.r8o` and `.r8s` those jars
are passed as program input alongside the set's classes, with `r8o-default.cfg`
plus the set's `keep.cfg` (keeping only the entry-point facade APIs); `.r8o` adds
`-keepkotlinmetadata` and records `fixtures/ref/kotlin-<set>.r8o.mapping.txt`,
while `.r8s` strips metadata. The `.r8o.jar` archive is built with R8
`--classfile` under `-applymapping` of the `.r8o` mapping (`--lib $JDK_HOME`
first so JVM bootstrap types like `LambdaMetafactory` and `StringConcatFactory`
resolve, then `android.jar` for Android library types). Every set's exact jar
coordinates and SHA-256 digests are recorded in `fixtures/ref/kotlin-<set>.classpath`.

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
| `keep.cfg`      | Kotlin sets: entry-point keep rules for `.r8o` and `.r8s` (with `r8o-default.cfg`) |
| `classpath`     | Kotlin sets: extra Maven library coordinates (`group:artifact:version[@aar]`) added after `kotlin-stdlib` |
| `plugins`       | Kotlin sets: compiler plugin jar names under `$KOTLIN_HOME/lib` passed via `-Xplugin=` |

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

## Kotlin sets (kotlinc + d8 debug, R8 keep-all, R8 obfuscated `.r8o`/`.r8s` and `.r8o.jar`)

| set          | exercises                                                                                     |
|--------------|-----------------------------------------------------------------------------------------------|
| basics       | top-level functions and properties (val, var, computed getter, `const`), a class with custom accessors and a private setter, nullable types, safe calls, elvis with throw/return, `!!`, smart casts, scope functions, nullable primitives, `Unit` |
| classes      | data classes (equals/hashCode/toString/copy/componentN), sealed class and sealed interface hierarchies with `when`, enum with properties and a constant-specific override, `object`, companion objects (named and with `const`), nested and inner classes, interface with default members, abstract class, secondary constructors and init blocks, equals/hashCode/toString overrides |
| collections  | `listOf`/`mapOf`/`setOf`/mutable factories and typed arrays, `map`/`filter`/`sortedBy`/`groupBy`/`flatMap`/`fold`/`joinToString`/`forEachIndexed` chains, destructuring of data classes, `Pair`, `Triple`, map entries and lists, `partition`, `zip`/`unzip`/`associate`, sequences and windows, iterator mutation, null-safe lookups |
| compose      | Compose runtime 1.7.6 (`runtime-android:1.7.6@aar`, `kotlinx-coroutines-core-jvm:1.10.2`, `collection-jvm:1.4.4`) with bundled `compose-compiler-plugin.jar`: composables with constant and computed defaults (`Label`, `Labels` omitting defaulted args), `remember` plain/keyed/mixed/defaulted/intrinsic (`Remembers`, `Intrinsic`, `Defaulted`, `Mixed`), intrinsic `remember` on member composable (`Screen.Header`), extension receiver (`Int.Badge`), member extension (`Screen.String.Row`), and 12th parameter in `$changed1` (`Twelve`), `key(a)`/`key(a, b)`/`key(a, b, c)` (`Keys`), `key` in a loop (`KeyedList`) and returning early (`KeyReturn`), conditional composable call (`Conditional`), early return (`Early`), composable lambdas capturing (`Capturing`, `Each`, `Card`) and non-capturing in one file (`Singletons`, `Other` -> `ComposableSingletons$LambdasKt`), non-composable `Activity`-like `Host.onCreate` passing a composable lambda, public classes without composables (`Theme`, `Item`, `Sink` carrying `$stable`), and a composition driver (`Run.kt`) so R8 keeps composable bodies in `.r8o`/`.r8s` |
| concat18     | `-jvm-target 1.8` (`kotlinc.flags`): inline `StringBuilder` string templates (instead of `invokedynamic` `StringConcatFactory`) with effectful operands, increments, all primitives, nested templates, loop accumulators and throwing operands |
| control      | `when` with int/enum/string subjects, ranges and `!in`, without a subject, on a sealed class, with `val` subject and type checks; `for` over ranges (`..`, `downTo`, `step`, `until`, `..<`, `reversed`, char ranges), collections with index and destructuring; while/do-while; labeled break/continue; infinite loop with return; `try` as an expression; elvis with `continue` |
| coroutines   | `suspend` functions calling each other (state machines with several suspension points), suspension inside a loop with live locals, `try`/`catch`/`finally` around suspension points, suspend lambdas and function types, `suspendCoroutineUninterceptedOrReturn`, suspending members and extensions, `sequence { yield; yieldAll }` and `iterator {}` builders, driven by a hand-written `Continuation` through `startCoroutine` (stdlib only, no kotlinx) |
| coroutinesx  | `kotlinx-coroutines-core-jvm:1.10.2`: `delay`, `launch`, `async`/`awaitAll`, `withContext`, `flow { }`, `StateFlow`/`MutableStateFlow`, `Channel`/`produce`, `suspendCancellableCoroutine`, `withTimeoutOrNull`, `CoroutineScope` extension helpers, driven by `runBlocking` |
| delegation   | class delegation (`by` an interface instance with one override), `by lazy` (both modes), `Delegates.observable`/`vetoable`/`notNull`, a custom `ReadWriteProperty`, a `ReadOnlyProperty` lambda, map delegation, delegation to another property, local and top-level delegated properties |
| functions    | default arguments (`$default` bridges), named arguments, vararg and spread, extension functions and properties (including nullable receiver), infix, operator overloading (`plus`, `get`, `invoke`, `compareTo`, `contains`, `inc`, `unaryMinus`), local functions, `tailrec`, `inline` with `noinline`/`crossinline`, `reified`, higher-order functions, non-local return, function types with receivers, `Nothing` |
| generics     | declaration-site variance (`out`, `in`), use-site projections, star projection, bounded and recursive bounds, `where` clauses, generic extension functions, `Nothing` as a bottom type in a sealed `Maybe`, generic interface implementations and composition, reified typed array creation |
| jvmdefault   | `-jvm-default=no-compatibility` (`kotlinc.flags`, mobywatel's interface shape): default interface methods and property getters, generic interfaces, diamond `super<I>`, `fun interface` with default, private interface helpers and default arguments, with no `DefaultImpls` classes |
| jvmdisable   | `-jvm-default=disable` (`kotlinc.flags`): the same interfaces compiled to `DefaultImpls` static classes and implementing-class forwarders |
| lambdas      | lambdas stored in properties and passed as arguments, closures capturing a `var` (`Ref.IntRef`/`LongRef`), SAM conversion to `Runnable`, `Callable`, `Thread`, `Comparator` and a Kotlin `fun interface`, function references (top-level, bound, unbound, extension, constructor, property), labeled returns, anonymous functions, lambdas capturing `this` |
| legacy       | `-language-version 2.0 -api-version 2.0 -Xlambdas=class -Xsam-conversions=class` (`kotlinc.flags`; kotlinc 2.4.21 refuses `-language-version 1.9`, so 2.0 is the oldest accepted version and writes metadata version `2.0.0`): class-based lambdas (`kotlin.jvm.internal.Lambda`), SAM conversion classes, `FunctionReference` classes, enum `WhenMappings`, anonymous objects and local functions |
| multifile    | `@file:JvmMultifileClass` + `@file:JvmName("Multi")` over two files (`PartA.kt`, `PartB.kt`: metadata kind `k = 4` `MultiFileClassFacade` on `Multi` and `k = 5` `MultiFileClassPart` on `Multi__PartAKt` and `Multi__PartBKt`) plus `@file:JvmName("Renamed")` (`Renamed.kt`, `k = 2` `FileFacade`) |
| objects      | `data object`, sealed interface and sealed class hierarchies of data objects and data classes, companions with `@JvmStatic`, `const`, moved static fields and `<clinit>` `init` blocks, named companion implementing an interface, `@JvmField`, `object` with multiple `init` blocks, interface companions |
| runtime      | `use { }` (`closeFinally`, suppressed exception, non-local return), `runCatching` and `Result`, `buildList`/`buildMap`/`buildSet`/`buildString`, `lateinit` with `isInitialized`, `@JvmInline value class` (primitive and reference, nullable boxing), `inline fun <reified T>`, casts to non-null types (`as String`), `suspend inline` functions (`retry$$forInline`), `coroutineContext`, suspend lambdas using a parameter after suspension and with a receiver |
| special      | `lateinit` with `isInitialized`, `const val`, `@JvmStatic`, `@JvmField`, `@JvmOverloads` on a constructor and a method, `@JvmName` on functions and the file, `@Throws`, an inline value class (mangled member names, boxing), `typealias`, `Nothing`-returning functions, `Unit` as a value, platform-type interop |
| strings      | templates with expressions and nested templates, every primitive in a template, escapes, raw strings with `trimIndent`/`trimMargin`, `buildString`, concatenation, a `const val` with multi-byte and surrogate content, `repeat`, comparisons and common operations, `when` on string predicates, char iteration, `format` |

The `.r8` variants keep every class and member under its own name while
inlining, folding constants and removing dead code; `.r8o` obfuscates and
optimises the set with its stdlib/library jars as program input while keeping
`@kotlin.Metadata` and recording `fixtures/ref/kotlin-<set>.r8o.mapping.txt`;
`.r8s` is the same with `@kotlin.Metadata` stripped (`{}` in
`.kotlin-metadata.json`). Every set's `main()` runs cleanly on the JVM from
both its original compiled classes and its `.r8o.jar`.

### Phase 4 Kotlin facts confirmed on the corpus (`docs/KOTLIN.md` §9)

#### R8 `--classfile` with `-applymapping` vs `.r8o.dex` (K0)

Across all 20 Kotlin sets, running R8 9.5.28 `--release --classfile` with
`-applymapping` of the DEX run's `r8o.mapping.txt` (`--lib $JDK_HOME --lib $ANDROID_JAR`):

- **Shared classes reproduce the DEX renaming:** 864 classes survive in both
  `kotlin-<set>.r8o.dex` and `kotlin-<set>.r8o.jar`; every shared class keeps
  the exact obfuscated name from `r8o.mapping.txt` except one case
  (`kotlin.Pair` in `kotlin-multifile`, renamed to `e` in `.r8o.dex` and left
  as `kotlin.Pair` in `.r8o.jar` because `timed` was not inlined the same way).
- **The surviving class sets differ between DEX and class-file mode:** 74
  classes exist only in `.r8o.dex` (primarily DEX-desugared `invokedynamic`
  lambda classes such as `fx.kotlin.lambdas.LambdasKt$0` -> `g` in
  `kotlin-lambdas.r8o.dex` and `fx.kotlin.compose.ComposeKt$0` -> `i0` in
  `kotlin-compose.r8o.dex`), while 302 classes exist only in `.r8o.jar`
  (classes that R8's DEX pipeline removed or merged, listed as
  `R8$$REMOVED$$CLASS$$*` in `r8o.mapping.txt`, such as
  `fx.kotlin.basics.Account` in `kotlin-basics.r8o.jar` as `a.a` and
  `androidx.collection.*` in `kotlin-compose.r8o.jar`).
- **Entry-point parity:** the kept `fx.kotlin.<set>.*` entry classes match on
  19 of 20 sets (all except `multifile`, which adds the DEX-only desugared
  lambda `fx.kotlin.multifile.Multi__PartBKt$0` -> `fx.kotlin.multifile.a`).
  Executing `main()` from `.r8o.jar` prints byte-identical output to the
  original classes on 19 of 20 sets (only `functions` differs, by 2 characters,
  where reflective `::class.simpleName` observes an obfuscated class name).

#### Continuation class merging in R8 9.5.28 (K0)

**Confirmed: R8 9.5.28 horizontally merges `SuspendLambda` subclasses** using a
synthetic `byte $r8$classId` discriminator field (renamed to `e` in the
corpus), dispatching across the merged lambdas in `invoke`, `create`, and
`invokeSuspend` (and narrowing single-suspension `int label` to `boolean`):

- `fixtures/dex/kotlin-coroutines.r8o.dex` (`fixtures/ref/kotlin-coroutines.r8o.mapping.txt`,
  `fixtures/ref/kotlin-coroutines.r8o.baksmali/o.smali`): class `o` merges five
  `SuspendLambda` classes (`CoroutinesKt$useAll$a$1`, `b$1`, `c$1`, `c$2`, `d$1`)
  with `byte $r8$classId -> e`, constructor `(ILc;B)V`, and `int label -> f`
  narrowed to `Z`.
- `fixtures/dex/kotlin-coroutinesx.r8o.dex` (`fixtures/ref/kotlin-coroutinesx.r8o.mapping.txt`):
  four merged `SuspendLambda` classes with `byte $r8$classId -> e`: `b2`
  (`CoroutinesXKt$asyncs$2$many$1$1`, `Model$awaitAtLeast$2`,
  `CoroutinesXKt$switched$off$1`, `CoroutinesXKt$flows$first$1`), `c2`
  (`CoroutinesXKt$asyncs$2$one$1`, `timeouts$fast$1`, `timeouts$slow$1`), `f2`
  (`CoroutinesXKt$channels$2$1`, `channels$2$squares$1`), and `r2`
  (`CoroutinesXKt$launches$2$a$1`, `launches$2$b$1`, `stateFlows$2$waiter$1`).
- `fixtures/dex/kotlin-runtime.r8o.dex` (`fixtures/ref/kotlin-runtime.r8o.mapping.txt`,
  `fixtures/ref/kotlin-runtime.r8o.baksmali/r0.smali`): class `r0` merges four
  `SuspendLambda` classes (`RuntimeKt$coroutines$a$1`, `b$1`, `c$1`, `d$1`)
  with `byte $r8$classId -> e` and constructor `(ILf;B)V`.
- No named-function `ContinuationImpl` subclass is merged by R8 9.5.28 in any
  of the three sets.

#### Design-verification facts confirmed on K0's corpus (`docs/KOTLIN.md` §9)

- **`checkNotNull(Object, String)` for casts to non-null types:**
  `fixtures/ref/kotlin-runtime.baksmali/fx/kotlin/runtime/RuntimeKt.smali`
  (`castNonNull`, `castList`, `castGeneric`).
- **R8 moves `ResultKt.throwOnFailure` rather than inlining it:** moved into
  the class holding `Intrinsics` in `kotlin-coroutinesx.r8o` (`w5.o`) and
  `kotlin-runtime.r8o` (`v.f`), and into `w0.c`
  (`kotlin.sequences.SequencesKt__SequencesJVMKt`) in `kotlin-coroutines.r8o`
  where `Intrinsics` itself was eliminated.
- **Companion initialisers and `init` blocks compile into the outer class's
  `<clinit>`:** `fixtures/ref/kotlin-objects.baksmali/fx/kotlin/objects/Holder.smali`
  and `Counter.smali` hold `<clinit>` and the static fields; `Holder$Companion.smali`
  and `Counter$Companion.smali` have neither `<clinit>` nor static fields.
- **R8 inlines `Boxing` and `throwUninitializedPropertyAccessException` and
  removes continuation constructors when stdlib is program input:**
  `fixtures/ref/kotlin-runtime.r8o.mapping.txt` (`kotlin.coroutines.jvm.internal.Boxing -> R8$$REMOVED$$CLASS$$14`,
  `boxInt` inlined into `lambdaParam`/`retried`/`retry`,
  `throwUninitializedPropertyAccessException` inlined/merged into `v.g`), and
  `fixtures/ref/kotlin-coroutines.r8o.baksmali/{f,k,l,m,n,p,q}.smali` (zero
  `<init>` methods on seven continuation classes).
- **Compose plugin facts on `kotlin-compose.dex`** (`fixtures/ref/kotlin-compose.baksmali/fx/kotlin/compose/`):
  - Bundled `compose-compiler-plugin.jar` loads in process into
    `/usr/share/kotlin/lib/kotlin-compiler.jar` (`tools/ktcheck` `self-test`
    compiles two `@Composable` rounds in one JVM; `ktcheck serve` compiles all
    20 sets cleanly in 14.4 s total, `compose` in 1.3 s).
  - `$stable:I` added to every public class of the module, including classes
    with no composables (`Theme.smali`, `Item.smali`, `Sink.smali`,
    `Host.smali`, `NoNodes.smali`, `Screen.smali`, `ComposableSingletons$LambdasKt.smali`,
    `ComposableSingletons$RunKt.smali`).
  - 1.7.6 restart/skip form (`startRestartGroup`/`endRestartGroup`) on every
    composable; `Conditional` uses two `startReplaceGroup` branches; `Early`
    and `KeyReturn` repeat `endRestartGroup` (2 each) for early returns;
    `Defaulted` (constant default only) has `startDefaults=0`, while `Label`
    (computed default `text.take(1)`) has `startDefaults=1`.
  - Intrinsic `remember` with `$changed` bit tests (`and-int/lit*`) appears on
    `Intrinsic`, `Defaulted`, `Mixed`, `Badge` (extension receiver),
    `Twelve` (12th parameter in `$changed1`), `Screen.Header` (member), and
    `Screen.Row` (member extension).
  - `Keys` emits three `startMovableGroup` blocks and three `joinKey` calls
    (1, 2 and 3 keys); `KeyedList` emits `startMovableGroup` inside its loop.
  - `ComposableSingletons$LambdasKt.smali` has `INSTANCE`, three static
    `Function2` fields and three `getLambda$...` getters, and carries metadata
    kind `SyntheticClass` (`k = 3`), not `Class` (`k = 1`).
  - `@Composable` function types (`Card`, `Each`) appear as
    `androidx/compose/runtime/Composable` type annotations in
    `fixtures/ref/kotlin-compose.kotlin-metadata.json`.
- **Metadata kinds `k = 4`, `k = 5`, and `legacy` metadata version `2.0.0`:**
  `fixtures/ref/kotlin-multifile.kotlin-metadata.json` records `Multi` as
  `MultiFileClassFacade` (`k = 4`) and `Multi__PartAKt`/`Multi__PartBKt` as
  `MultiFileClassPart` (`k = 5`); `fixtures/ref/kotlin-legacy.kotlin-metadata.json`
  records metadata version `2.0.0` across all 24 classes (kotlinc 2.4.21 refuses
  `-language-version 1.9`).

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
