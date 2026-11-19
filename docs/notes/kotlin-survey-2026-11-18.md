# Kotlin as dex-rs sees it: measurements for Phase 4 (2026-11-18)

Counts taken for the design of Phase 4 (Kotlin output, the `dexrs-kotlin` passes, the Kotlin
printer, `dexrs-verify`). Two kinds of count:

- **smali**: exact, from `dexrs disasm` of the APK, one record per class (super, interfaces,
  fields, methods, invoke targets, strings, `kotlin.Metadata` decoded from `d1`). Under R8 every
  Kotlin runtime class is renamed, so runtime classes are found by shape and strings, never by
  name (below).
- **Java**: text patterns over `dexrs export` output, i.e. what prints today. These drift a
  little from the smali counts: tidy's tail copying duplicates calls (`areEqual` 37,730 printed
  for 37,654 invokes). Treat smali as the truth and Java as the printed volume.

Corpora: mobywatel (`/home/arsylk/pl.nask.mobywatel.apk`, 10 DEX files, 112,887 classes, 45,379
units, 5.54 M lines and 224.2 MB of Java) and hink (`/opt/github/jadx/com.hddoc.hink.apk`, 4,368
classes, 2,651 units, 360 k lines). Both are obfuscated release builds (mobywatel's is R8; hink's
shows R8's class merging), under different regimes, see §3.1.

Commands (binary `target-shared/p5-base/dexrs`, scratch dir `target-orch/kotlin-survey/`):

```sh
nice -n 19 dexrs export --threads 4 -o hink-export /opt/github/jadx/com.hddoc.hink.apk   # 17.8 s
nice -n 19 dexrs export --threads 4 -o moby-export /home/arsylk/pl.nask.mobywatel.apk    # 5 min 49 s
nice -n 19 dexrs disasm --no-debug-info <apk> | python3 -I scripts/smali_index.py <app>.jsonl
nice -n 19 dexrs disasm --no-debug-info <apk> | python3 -I scripts/meta_flags.py > <app>-meta.tsv
python3 -I scripts/identify.py <app>.jsonl <app>-map.json        # runtime classes by shape, smali counts
python3 -I scripts/survey_java.py <app>-export <map>.json         # Java-text counts, Intrinsics calls
python3 -I scripts/extra_counts.py <app>-export '<json of extra regexes>'
```

The scripts are in `target-orch/kotlin-survey/scripts/`. That directory is scratch, not a durable
place like `.orchestration/`, so move them if the design wants them kept. The exports are deleted.
The indexes (`moby.jsonl` 181 MB, `moby-meta.tsv`, `hink.jsonl`, the `*-map.json` files) remain.

## 1. Tools

| what | where | version |
|---|---|---|
| kotlinc | `/usr/bin/kotlinc`, home `/usr/share/kotlin` | 2.4.21 (JRE 25.0.3) |
| kotlin-stdlib | `/opt/github/jadx/jadx-cli/build/install/jadx/lib/kotlin-stdlib-2.4.21.jar` (also `/usr/share/kotlin/lib/kotlin-stdlib.jar`) | 2.4.21 |
| kotlinx-coroutines-core-jvm | jadx lib `kotlinx-coroutines-core-jvm-1.10.2.jar`; `/usr/share/kotlin/lib/kotlinx-coroutines-core-jvm.jar` (version not checked); several in `~/.gradle` (1.5.0 to 1.10.1) | 1.10.2 (jadx lib) |
| compiler plugins | `/usr/share/kotlin/lib/compose-compiler-plugin.jar`, `kotlin-serialization-compiler-plugin.jar`, `parcelize-compiler.jar` + `parcelize-runtime.jar` | bundled with 2.4.21 |
| Compose runtime | `~/.gradle/caches/modules-2/files-2.1/androidx.compose.runtime/runtime-android/1.7.6/.../runtime-release.aar` (classes.jar inside) | 1.7.6 |
| android.jar | `/opt/android-sdk/platforms/android-37.0/android.jar` (also 32, 34, 35, 36) | |
| kotlin-metadata-jvm | jadx lib `kotlin-metadata-jvm-2.4.21.jar` (the `tools/kmdump` oracle) | 2.4.21 |

A recompile oracle against android.jar works today:

```sh
L=/opt/github/jadx/jadx-cli/build/install/jadx/lib
kotlinc -jvm-target 17 -nowarn -no-stdlib -no-reflect \
  -classpath /opt/android-sdk/platforms/android-37.0/android.jar:$L/kotlin-stdlib-2.4.21.jar:$L/kotlinx-coroutines-core-jvm-1.10.2.jar \
  -d out src/*.kt
```

A four-line file (a data class and a suspend function calling `kotlinx.coroutines.delay` and
`android.os.Bundle`) compiled in 17 s wall under load 60. JVM start-up is most of that, so the
oracle has to compile a whole fixture set (or a whole unit batch) per invocation, or keep a
compiler daemon. Compose code would need `-Xplugin=/usr/share/kotlin/lib/compose-compiler-plugin.jar`
and the runtime aar's classes.jar. I did not try that.

The fixtures build (`scripts/build-fixtures.sh`, `build_kotlin`) runs
`kotlinc -jvm-target 17 -nowarn -no-stdlib -classpath $KOTLIN_STDLIB`, so stdlib only, with no
android.jar and no kotlinx. Then `d8 --debug --min-api 26 --lib <android.jar> --classpath stdlib`
writes `kotlin-<set>.dex`, and R8 `--release --no-minification` with `fixtures/src/kotlin/r8-default.cfg`
(`-keep class ** { *; }`, `-dontobfuscate`, `-keepkotlinmetadata`) writes `kotlin-<set>.r8.dex`.
The R8 variant keeps every name and all metadata.

## 2. Fixtures

Metadata kinds per set, decoded from the DEX (identical in the d8 and R8 variants; `k` 1 class,
2 file facade, 3 synthetic class):

| set | lines | k=1 | k=2 | k=3 | constructs |
|---|---|---|---|---|---|
| basics | 96 | 1 | 1 | 0 | top-level val/var/const/computed property, expression bodies, `?.` `?:` `!!`, elvis with throw/return, smart casts, scope functions (let, also, apply, run, with), boxed nullable primitives, custom accessors with backing field, private set |
| classes | 160 | 26 | 1 | 1 | data classes (6) with defaults and nullable props, sealed class and sealed interface, objects, companion and named companion, nested and inner, interface with default members (`Named$DefaultImpls`), abstract/open/super calls, secondary constructors and init, enum with constructor and entry body, destructuring, `copy(y = 5)` |
| collections | 122 | 1 | 1 | 1 | factories, map/filter/groupBy/fold chains, destructuring in lambdas and for, Pair/Triple, sequences, windowed/chunked, mutation, null-safe ops |
| control | 176 | 6 | 1 | 1 | `when` on int (ranges, `!in`), enum (the k=3 is the WhenMappings), String, no subject, sealed, `when (val v = x)`; ranges with downTo/step/until/`..<`/reversed/char; withIndex; labeled break/continue; try as expression; elvis with continue |
| coroutines | 132 | 2 | 1 | 17 | suspend funs with 1 to n states, a loop and try/finally across suspensions, suspend lambdas, `suspendCoroutineUninterceptedOrReturn`, suspend member and extension, `sequence {}`/`iterator {}` (restricted suspend lambdas). Stdlib `kotlin.coroutines` only, driven by `startCoroutine` |
| delegation | 118 | 9 | 1 | 0 | class delegation `by`, custom ReadWriteProperty, ReadOnlyProperty from a lambda, lazy (two modes), observable, vetoable, notNull, delegate to a map, to another property (`this::newName`), local and top-level delegated properties |
| functions | 139 | 1 | 1 | 2 | `$default` with bitmask, named args, vararg and spread, extension fun/property, nullable receiver, infix, operators (plus..inc, get, invoke, contains, compareTo), local funs, tailrec, inline with noinline/crossinline, reified, higher-order, non-local return, function type with receiver, Nothing |
| generics | 137 | 15 | 1 | 0 | declaration- and use-site variance, bounds and where, star projection, recursive bound, `Maybe<Nothing>`, `@UnsafeVariance`, object expression implementing a generic interface, reified arrays |
| lambdas | 116 | 3 | 1 | 1 | fun interface SAM, lambdas in properties, closures over var (Ref), Java SAM (Runnable, Callable, Comparator), all reference kinds (top-level, bound, unbound, constructor, property, extension), curried lambdas, labeled return, anonymous functions. Kotlin 2 compiles lambdas through invokedynamic and d8 desugars them; dex-rs already prints `LambdasKt::square$lambda$0` |
| special | 122 | 6 | 1 | 0 | const, typealias, `@JvmInline value class`, lateinit and `isInitialized`, `@JvmStatic`/`@JvmField`/`@JvmOverloads`/`@JvmName`/`@Throws`, `@file:JvmName`, Nothing in expressions, Unit as a value |
| strings | 95 | 1 | 1 | 0 | templates (nested, every primitive, escapes), raw strings with trimIndent/trimMargin, buildString, `+` mixed with templates, Unicode with NUL and surrogates, `==` vs `===`, String ops, char ranges, format |

By class kind across all sets: 13 data classes, 3 sealed classes and 1 sealed interface, 5 plain
objects, 3 companions, 2 enums with 1 entry class, 1 value class, 1 fun interface, 2 inner classes.

Common in real apps and in no fixture:

- **kotlinx.coroutines proper.** `launch`, `async`, `withContext`, `delay`, `Flow`/`StateFlow`,
  `suspendCancellableCoroutine`, channels. The coroutines set never touches kotlinx. Mobywatel's
  11,263 state machines are mostly kotlinx-driven.
- **Compose.** Excluded on purpose ("Compose-free", `docs/TESTING.md`), but in mobywatel 19,975
  methods take a `Composer`.
- **`data object`.** Mobywatel has 6,836, more than its 1,009 plain objects. Fixtures have none.
- **Multi-file facades and parts** (`@JvmMultifileClass`, k=4 and k=5). There are 39 and 119 in
  mobywatel and none in any fixture.
- **JVM default methods without DefaultImpls.** kotlinc 2.4.21's default mode writes both, and
  the fixture `Named` gets a `Named$DefaultImpls`. Mobywatel has 266 interfaces with real default
  methods and no `DefaultImpls` class at all.
- **Older metadata.** Fixtures are all mv 2.4. Mobywatel has 2.2 (48,347 classes), 2.1 (7,313),
  2.0 (1,122), 2.3 (757) and 1.9 to 1.4 (915).
- **An obfuscating R8 build.** The R8 variant keeps names and metadata. Real apps rename the
  Kotlin runtime, merge it into other classes (hink's Intrinsics sits in a class with R.styleable
  arrays), strip the metadata (hink) or strip the null-check intrinsics (mobywatel).
- Not measured, also absent: kotlinx.serialization `$serializer` classes, Parcelize, `use {}`
  (`closeFinally`), `runCatching`/`Result`, `buildList`, context parameters.

A third fixture variant with an R8 that obfuscates (and one with metadata kept, one without)
would cover the gap between the fixtures and the apps.

## 3. Corpora

### 3.1 The two R8 regimes

| | hink | mobywatel |
|---|---|---|
| classes with `kotlin.Metadata` | 0 (stripped) | 58,454 of 112,887 |
| Kotlin runtime | renamed, Intrinsics merged into `q5.m` | renamed (`fr.*` = `kotlin.jvm.internal`, `vq.*` = coroutine runtime), not merged |
| null-check intrinsics | kept, 529 invokes | removed. `fr.t` (Intrinsics) keeps only `areEqual`, `compare` and two helpers |
| invokedynamic | none (`call_site_ids 0`) | none in any of the 10 DEX files |

The consequence for the design: identify Intrinsics methods one at a time by shape and strings,
never by class. `identify.py` does it this way. `checkNotNullParameter` is the (Object,String)V
method that calls the method holding "Parameter specified as non-null is null" and throws an NPE;
`checkParameterIsNotNull` does the same with an IAE; `checkNotNullExpressionValue` holds
" must not be null" and throws an NPE; `checkExpressionValueIsNotNull` the same with an ISE;
`throwUninitializedPropertyAccessException` holds "lateinit property "; `areEqual` is
(Object,Object)Z calling `Object.equals`. The coroutine runtime is found as in jadx's
`SuspendDetection`. Continuation is an interface with exactly `resumeWith(Object)V` and a
no-argument getter. The base is an abstract class implementing it, with a field of that type and
an abstract `Object(Object)`. The runtime's other classes are its abstract subclasses.

Names that R8 renames are worthless for counting. By name, mobywatel has 32 `Companion` fields and
27 `INSTANCE` fields. By metadata it has 1,783 companion objects and 7,845 objects.

### 3.2 kotlin.Metadata (mobywatel)

| kind | classes |
|---|---|
| k=1 class | 39,903 |
| k=2 file facade | 2,735 |
| k=3 synthetic class | 15,658 |
| k=4 multi-file facade | 39 |
| k=5 multi-file part | 119 |

k=1 by class flags: data class 12,428; plain final class 8,798; data object 6,836; interface 3,856;
sealed interface 2,474; companion object 1,783; enum class 1,215; object 1,009; sealed class 549;
abstract class 271; value class 255; open class 197; fun interface 109; inner 106; enum entry 9;
annotation 8.

k=3 by what they are: coroutine state machines 11,182; WhenMappings-shaped 1,062; Lambda
subclasses 628; FunctionReferenceImpl subclasses 260; lambda-like classes that implement one
interface and hold captures 2,021;
ComposableSingletons holders 250; the rest small.

Properties in class and package metadata: 75,269, of them 826 delegated (in 429 classes),
282 lateinit and 1,693 const.

Printed today: 56,808 `@Metadata(d1 = .., d2 = ..)` annotations, one line each, 53.2 MB of the
224.2 MB export (23.7%). They print because `kotlin.Metadata` is a class of the program in
mobywatel. In the fixtures it is on the classpath only and does not print.

### 3.3 Shapes

| shape | hink smali | hink Java | moby smali | moby Java |
|---|---|---|---|---|
| Intrinsics calls, all | 529 | 522 | 37,749 | 37,826 |
| `checkNotNullParameter` | 205 | 199 | 0 | 0 |
| `checkNotNullExpressionValue` | 121 | 117 | 0 | 0 |
| `throwUninitializedPropertyAccessException` | 70 | 70 | 0 | 0 |
| `checkNotNull(Object)` / `(Object,String)` | 50 / 11 | 54 / 10 | 0 | 0 |
| `areEqual` | 44 | 44 | 37,654 | 37,730 |
| `checkParameterIsNotNull` / `checkExpressionValueIsNotNull` (pre-1.4 API) | 11 / 3 | 11 / 3 | 0 | 0 |
| `stringPlus` | 14 | 14 | 0 | 0 |
| `compare(II)` / `compare(JJ)` | | | 47 / 38 | 47 / 38 |
| `Objects.requireNonNull` / `x.getClass();` (R8's null checks) | 1,044 / 363 | 1,046 / 37 | 740 / 2,039 | 678 / 794 |
| coroutine state-machine classes | 0 | | 11,263 | |
| of them SuspendLambda (`vq.k`) | | | 8,186 | |
| of them ContinuationImpl (`vq.d`), one per suspend fun with a state machine | | | 3,039 | 3,041 `h \|= 0x80000000` |
| RestrictedSuspendLambda / RestrictedContinuationImpl | | | 36 / 2 | |
| methods with a suspend signature and code (lambda `invoke`s included) | 0 | | 16,526 | |
| suspend call sites | 0 | | 26,920 | |
| anonymous classes placed as local classes | | 30 | | 11,124 |
| `call to 'resume' before 'invoke' with coroutine` | | 0 | | 11,252 |
| `ResultKt.throwOnFailure(obj)` (`C33526.b(..)`) | | | | 22,727 |
| `getCOROUTINE_SUSPENDED()` (`C35169.e()`) | | | | 12,788 |
| Composer (`m2.r`, found by shape) | none | | found | |
| methods taking a Composer | | | 19,975 | 11,649 with `(Composer, int)` last |
| invokes on Composer | | | 68,857 | |
| `startRestartGroup` (`h(I)Composer`) | | | 3,025 | |
| `traceEventStart` literals `"pkg.Fn (File.kt:N)"` | | | | 8,928 (7,787 of them `pl.gov.coi`) |
| `$changed` masks `(i & 6) ==/!= 0` / skip checks `(i & 3) != 2` | | | | 4,001 / 3,162 |
| `endRestartGroup()` then `updateScope` (`C6742 x = c.m();`) | | | | 3,028 |
| data classes (metadata) / data objects | | | 12,428 / 6,836 | |
| data-class `toString` literals `"Name(field="` | 3 classes | 3 | 12,662 classes | 12,664 |
| `component1` / `copy$default` left (R8 removes unused) | 0 | | 138 / 138 classes | |
| `areEqual` inside `equals(Object)` / of data types | | | 30,587 / 29,863 | |
| `areEqual` elsewhere | | | 7,067 | |
| `$default` bridges: static synthetic `(.., int, Object)` | 0 | 3 | 1,778 (139 still named `$default`) | 1,316 |
| `$default` constructors: synthetic, `(.., int, DefaultConstructorMarker)` | 0 | | 1,472 (marker `fr.k`) | |
| interfaces / with JVM default methods / `DefaultImpls` | 549 / 0 / 0 | | 8,697 / 266 / 0 | |
| companion objects / objects + data objects (metadata) | | | 1,783 / 7,845 | |
| WhenMappings (static `int[]`, `<clinit>` indexing by `ordinal()`) | 14 | | 1,258 | |
| `catch (NoSuchFieldError e)` / `[E.X.ordinal()]` index uses | | 164 / 114 | | 7,678 / 8,529 |
| delegated properties (metadata) | | | 826 | |
| property-reference strings `"getX()L..;"` | 0 | | 212 | |
| `kotlin.jvm.internal.Lambda` subclasses (`fr.w`) | | | 628 | |
| FunctionReference subclasses (`fr.p`) / all CallableReference (`fr.f`) | | | 278 / 332 | |
| one-method SAM-shaped classes, no metadata, synthetic (d8/R8 lambdas) | | | 24,103 | 22,275 `synthetic class of the unit, printed as a member` |
| lambdas printed as `->` / method references `::` | | | | 1,487 / 1,925 |
| StringBuilder constructions / `new StringBuilder(` left | 1,055 | 360 | 25,078 | 1,941 |
| string literal `+` concatenations | | 1,551 | | 79,364 |
| `throw dexrs$sneaky(..)` / whole-body `catch (Throwable)` wrappers | | 274 / 77 | | 21,296 / 16,007 |
| `throws Throwable` | | | | 7,815 |
| `kotlin.Unit.INSTANCE` reads (`C33509.a`) | | | | 35,705 |
| empty `static { }` blocks | | 14 | | 13,106 |

Notes on the table:

- The earlier count of 8,785 coroutine classes placed as local classes (`.orchestration/plugins/decisions-R1.md`)
  counted only the placed ones. The full machinery is 11,263 classes, and 11,124 anonymous
  classes are placed as local classes in total.
- My first split of state machines by method shape (a `create` method marks a lambda) said
  8,324 continuations and 2,939 lambdas. It was wrong because R8 removes or inlines `create`.
  Splitting by runtime parent is reliable: 8,186 suspend lambdas and 3,039 function continuations.
  The 3,041 `|= 0x80000000` re-entry stores in the Java agree with the second split.
- No invokedynamic anywhere, so every string template is a StringBuilder chain in the bytecode.
  The Java pipeline already folds 92% of mobywatel's chains into `+`. The Kotlin work is turning
  `+` chains into `"$x"` templates, not recovering StringBuilder.
- 79% of `areEqual` calls sit in `equals` of data classes and data objects. Eliding generated data
  members removes most of them. The other 7,067 become `==`.
- The checked-exception wrappers (`dexrs$sneaky`, `throws Throwable`) exist because Kotlin
  declares no checked exceptions. A Kotlin printer drops them, since Kotlin has none.
- hink is a light Kotlin app: no metadata, no state machines, Intrinsics null checks and a few
  WhenMappings. Mobywatel is the heavy case.

## 4. Excerpts (Java that dex-rs prints today)

A suspend function and its continuation (`pl.gov.mc.fringers.mobywatel.h`, `@Metadata` lines
dropped here and below; `C25955` is Continuation, `C35169.e()` is `getCOROUTINE_SUSPENDED`,
`C33526.b` is `throwOnFailure`):

```java
public Object a(Intent intent, C25955<? super Boolean> c25955) {
    /* anonymous class placed as a local class by dex-rs */
    /* renamed from: pl.gov.mc.fringers.mobywatel.h$a */
    final class C12833 extends vq.d {
        Object d;
        Object e;
        /* synthetic */
        Object f;
        int h;
        ..
        public final Object J(Object obj) {
            this.f = obj;
            this.h |= 0x80000000;
            return h.this.a(null, this);
        }
    }
    try {
        C12833 c12833;
        if (c25955 instanceof C12833) {
            c12833 = (C12833) c25955;
            int i = c12833.h;
            if ((i & 0x80000000) != 0) {
                c12833.h = i - Integer.MIN_VALUE;
            } else {
                c12833 = new C12833((C25955) c25955);
            }
        } else {
            c12833 = new C12833((C25955) c25955);
        }
        Object obj = c12833.f;
        Object obj2 = C35169.e();
        int i = c12833.h;
        if (i == 0) {
            C33526.b(obj);
            px.f.a.b("Handled by default launch intent handler.", c.a(this));
            ..
            c12833.d = vq.j.a(intent);
            c12833.e = vq.j.a(a2);
            c12833.h = 1;
            if (b2.c(a2, c12833) == obj2) {
                return obj2;
            }
        } else {
            if (i != 1) {
                throw new IllegalStateException("call to 'resume' before 'invoke' with coroutine");
            }
            ..
            C33526.b(obj);
        }
        return vq.b.a(true);
    } catch (Throwable e) {
        throw dexrs$sneaky(e);
    }
}
```

The source was about `suspend fun a(intent: Intent): Boolean { log(..); b.c(a2); return true }`.

A suspend lambda passed to `launch` (`pl.gov.coi.common.network.g0`):

```java
final class C44414 extends vq.k implements er.p<ju.p0, C25955<? super C33509>, Object> {
    int e;
    ..
    public final Object J(Object obj) {
        try {
            Object obj2 = C35169.e();
            int i2 = this.e;
            if (i2 == 0) {
                C33526.b(obj);
                a0 a02 = g0.this.a;
                Boolean bool = vq.b.a(z);
                this.e = 1;
                if (a02.C(bool, this) == obj2) {
                    return obj2;
                }
            } else {
                if (i2 != 1) {
                    throw new IllegalStateException("call to 'resume' before 'invoke' with coroutine");
                }
                C33526.b(obj);
            }
            return C33509.a;
        } ..
    }
    public final Object M(ju.p0 p02, C25955<? super C33509> c25955) {
        return ((C44414) v(p02, c25955)).J(C33509.a);
    }
    public final C25955<C33509> v(Object obj, C25955<?> c25955) {
        return (C25955) new C44414((C25955) c25955);
    }
}
return ju.i.d(this.b, null, null, new C44414(null), 3, null);
```

That is `scope.launch { flow.emit(z) }`, with `launch$default` called directly.

A composable (`cq1.e`; `C6754` is Composer, `C6916.k()` is `isTraceInProgress`):

```java
public static final void b(a<C33509> a2, C6754 c6754, int i2) {
    C6754 c67542 = c6754.h(-68924969);
    int i3 = (i2 & 6) != 0 ? i2 : (!c67542.G(a2) ? 2 : 4) | i2;
    if (c67542.r((i3 & 3) != 2, i3 & 1)) {
        if (C6916.k()) {
            C6916.o(-68924969, i3, -1, "pl.gov.coi.mobywatel.feature.developer.view.screens.ds.timelineunmapped.DeveloperTimelineScreen (DeveloperTimelineScreen.kt:25)");
        }
        s.r(new m50.a(null, new i.c(..), ..), null, null, 0, 0L, ..., c67542, m50.a.g, 196608, 32766);
        if (C6916.k()) {
            C6916.n();
        }
    } else {
        c67542.O();
    }
    C6742 c6742 = c67542.m();
    if (c6742 != null) {
        c6742.a(new d(a2, i2));
    }
}
/* synthetic class of the unit, printed as a member */
public static final class d implements p { .. return e.c(this.a, this.b, (C6754) obj, (Integer) obj2); }
```

The source is about three lines, `@Composable fun DeveloperTimelineScreen(onBack: () -> Unit) { Scaffold(..) }`.

A data class that kept its generated members (`EncryptedScope`, `@Keep`; `C30508` is Intrinsics):

```java
/* synthetic */
public static EncryptedScope copy$default(EncryptedScope encryptedScope, String str, String str2, int i, Object obj) {
    return encryptedScope.copy((i & 1) == 0 ? str : encryptedScope.id, (i & 2) == 0 ? str2 : encryptedScope.content);
}
public final String component1() { return this.id; }
..
public boolean equals(Object obj) {
    ..
    if (!C30508.c(this.id, encryptedScope.id)) {
        return false;
    }
    return C30508.c(this.content, encryptedScope.content);
}
public String toString() {
    return "EncryptedScope(id=" + this.id + ", content=" + this.content + ')';
}
```

The usual R8 case keeps only `equals`/`hashCode`/`toString` and a `$default` constructor
(`hz.b$c`, `k` is DefaultConstructorMarker):

```java
/* synthetic */
public c(mx.a a2, int i, k k2) {
    this((i & 1) == 0 ? a2 : mx.a.c.c());
}
..
public String toString() {
    return "Invalid(message=" + this.c + ")";
}
```

A data object (`vx0.d$a`):

```java
final class a implements d {
    public static final d.a a = new d.a();
    private a() { }
    public boolean equals(Object obj) { if (this == obj) { return true; } return obj instanceof d.a; }
    public int hashCode() { return -1448308652; }
    public String toString() { return "Initial"; }
}
```

A switch map and its use (`pl.gov.coi.mobywatel.feature.legacy.storage.k`; javac's `$SwitchMap`
and kotlinc's `$WhenMappings` print the same):

```java
int i = C80573.a[d2.ordinal()];
if (i == 1) {
    return Base64.decode(sharedPreferences.getString("NSalt1", ""), 2);
}
..
static class C80573 {
    static final int[] a = new int[pl.gov.coi.mobywatel.feature.legacy.storage.d.values().length];
    static {
        try {
            C80573.a[pl.gov.coi.mobywatel.feature.legacy.storage.d.USER.ordinal()] = 1;
        } catch (NoSuchFieldError e) {
        }
        ..
```

A `kotlin.jvm.internal.Lambda` subclass (`VectorPainter`) and a property reference (`sa.g`):

```java
final class C1625 extends w implements er.a<C33509> {
    C1625() { super(0); }
    /* bridge */ /* synthetic */
    public C33509 a() { c(); return C33509.a; }
    public final void c() { VectorPainter.this.t(C33509.a); }
}
m4.o(new C1625());

final class C23822 extends h0 {
    public static final C23822 j = new C23822();
    C23822() { super(za.c.class, "path", "getPath()Ljava/lang/String;", 0); }
    public Object get(Object obj) { return ((za.c) obj).W(); }
}
return (String) this.a.h(C23822.j);
```

hink's null checks through the merged Intrinsics (`q5.m`):

```java
public static final void a(Bundle bundle, String str, IBinder iBinder) {
    m.k(bundle, "bundle");
    m.k(str, "key");
    bundle.putBinder(str, iBinder);
}

public final e6.d w() {
    e6.d d2 = this.w;
    if (d2 == null) {
        m.C("binding");
        throw null;
    }
    return d2;
}

m.i(c3, "lifecycle.currentState");
```

## 5. Volume, for ordering the stages

On mobywatel, by how much printed text or how many sites a pass touches:

1. **Metadata and generated-member elision.** 56,808 `@Metadata` lines are 24% of the bytes, and
   eliding them is trivial. Data classes and data objects (19,264) carry `equals`/`hashCode`/
   `toString`, and their `equals` holds 79% of the `areEqual` calls. Unit reads (35,705) and empty
   static blocks (13,106) belong here too. This is cheap and the reader sees it on every page.
2. **Coroutines.** 11,263 classes (10% of all classes), 26,920 suspend call sites, 11,124 local
   classes, and for each machine the prologue (instanceof, `|= 0x80000000`), `throwOnFailure`,
   the `COROUTINE_SUSPENDED` test and the resume-before-invoke throw. This is the biggest
   structural payoff and the hardest pass. The verifier has to re-lower it. jadx's linearizer
   (§6) is the reference for the shapes, including R8 if-chain dispatch.
3. **Lambdas.** 24,103 d8/R8 lambda classes print as nested member classes (22,275) instead of
   lambdas, plus 628 Lambda subclasses, 278 function references and 2,021 lambda-like
   classes with metadata. For Kotlin these become `{ .. }` and `::f`. Compose's recomposition lambdas
   (`updateScope { .. }`) are part of this set.
4. **Compose.** 19,975 composable methods. The boilerplate is regular (8,928 trace blocks, 3,025
   restart groups, about 4,000 `$changed` mask computations, 3,028 `updateScope` tails) and
   regular boilerplate collapses well. It only pays on Compose apps, and it needs the Composer
   found by shape.
5. **Checked-exception wrappers.** 16,007 `catch (Throwable) { throw dexrs$sneaky }` bodies and
   7,815 `throws Throwable` vanish in Kotlin output for free. Kotlin's printer must simply not
   synthesise them.
6. **Default arguments.** 1,778 `$default` bridges and 1,472 `$default` constructors to fold into
   default parameters and plain calls.
7. **`when` on enums.** 1,258 WhenMappings classes (1,062 with metadata, 196 without) and 8,529
   `ordinal()` index uses.
8. **String templates.** About 79 k literal `+` concatenations, and the StringBuilder work is done.
9. **Intrinsics removal.** Zero on mobywatel and 529 on hink. It matters only on builds that keep
   the null checks, but it is the simplest pass and doubles as the nullability source for
   parameters when there is no metadata.
10. Smaller: delegated properties (826), sealed `when` exhaustiveness (3,023 sealed types),
    companions (1,783), value classes (255), file facades (2,735), multi-file facades (39).

## 6. jadx

`/opt/github/jadx` (this fork, branch `feature/kotlin-suspend-p1`) handles Kotlin only for Java
output. It has no Kotlin printer.

- **jadx-kotlin-metadata plugin.** Reads `kotlin.Metadata` and renames from it: class and
  package (from the metadata's class name), method parameters, fields, the companion object
  (to `Companion`, field to `INSTANCE`, optionally hidden), simple getters to property names, and
  class and field names parsed out of a data class's `toString` string. It also sets the data
  class flag. All of these are renames and flags, with no code rewriting.
- **jadx-kotlin-source-debug-extension plugin.** Renames classes and packages from the
  `SourceDebugExtension` SMAP of inlined code.
- **ProcessKotlinInternals** (upstream jadx-core). Finds the Intrinsics class, renamed or not,
  through its class alias, and names variables from the string argument of the
  `(Object, String)` check methods. Optionally it hides those calls.
- **Kotlin lambdas** (upstream). `ProcessAnonymous` inlines `kotlin.jvm.internal.Lambda`
  subclasses as anonymous classes. `EnumVisitor` knows the Kotlin 1.9 `$ENTRIES` pattern.
- **Suspend functions** (this fork's own commits, not upstream). `SuspendDetection` finds
  Continuation and the state-machine base by name, or by shape under R8 (the rule `identify.py`
  copies), and renames them. `MarkSuspendVisitor` comments suspend functions, suspension points
  and continuation classes. `SuspendMachineLinearizer` keeps the case-0 path of a state machine
  and drops the dispatch, the prologue, the sentinel exits and the spill and label stores, for
  suspend functions and for `invokeSuspend` of suspend lambdas. It handles the if-chain dispatch
  R8 produces, runs before SSA, and bails out on any shape it does not recognise, including
  methods with exception handlers.
