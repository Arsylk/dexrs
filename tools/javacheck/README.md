# javacheck

The oracle tooling of `docs/DECOMPILE.md` §13 that needs a JDK but not the
decompiler: javac's parser and compiler with the §13.2 options, the
execution-equivalence harness of §13.3, and the fold probes of
`docs/DEOBF.md` §13.2. The Rust oracle drivers build the
inputs, run javacheck and read its results; `dexrs_testkit::javacheck()` builds
it once per test process and gives the command line.

javacheck is a few Java source files under `src/javacheck/` that use only the
`java.base` and `jdk.compiler` modules, so it needs nothing but a JDK 17 or
newer:

```
tools/javacheck/build.sh                     # javac --release 17 -Xlint:all -Werror into build/classes
java -cp tools/javacheck/build/classes javacheck.Main parse   input.json [-o output.json]
java -cp tools/javacheck/build/classes javacheck.Main compile input.json [-o output.json]
java -cp tools/javacheck/build/classes javacheck.Main exec    input.json [-o output.json]
java -cp tools/javacheck/build/classes javacheck.Main probe   input.json [-o output.json]
java -cp tools/javacheck/build/classes javacheck.Main version
java -cp tools/javacheck/build/classes javacheck.Main self-test
java -cp tools/javacheck/build/classes javacheck.Main serve
```

`build.sh` uses the `javac` on `PATH` (or `$JAVAC`) and takes the output
directory as an optional argument; `build/` is ignored by git. The input is a
file, or standard input for `-`. The result is one JSON document on standard
output, or written to `-o` (through a temporary file renamed into place).
JSON text is ASCII: every UTF-16 unit outside printable ASCII is written as
`\uXXXX`, lone surrogates included, and the reader accepts the same. Exit
status: 0 when the command ran (javac errors and execution differences are
results), 1 for input that cannot be read or has the wrong shape (the reason
on standard error), 2 for a usage error, 3 for a failed self-test or an
internal error.

`version` prints the running JDK as every result reports it under `java`:
`{"version", "feature", "vendor", "vm", "home"}`. `self-test` checks the JSON
reader and writer (the nesting bound on balanced documents at and past it),
the tuple generators (product and all-pairs coverage on several shapes,
determinism, the tuple budget's cap), the domains of the scalar types and of
sealed and unsealed one-method interfaces, the `jvm_options` rule, the
probe's refusals, value conversions, in-process runs and classification,
the classification of a tuple
(only an original that times out, exhausts the VM or dies diverges; a
`build-failed` original is compared with R like any other outcome), the
projection of scalars, collections, cycles, lambdas, throwables and JDK text,
message sanitising, the recognition of the fallback (in the cause chain,
during the projection, through failed class initialisation), the signature
reader and the diff, and prints `javacheck self-test: N of N checks passed`.

`serve` runs `parse`, `compile`, `exec` and `probe` requests in one
long-lived JVM; see [serve](#serve).

## parse

Round 0 of §13.2: `JavacTask.parse` over a source set.

```json
{"sources": ["/abs/A.java", "/abs/B.java"], "flags": ["-XDstringConcat=inline"], "classpath": []}
```

`flags` are the set's `javac.flags`, appended to the options below; `classpath`
is optional (empty means an empty user class path, never javac's default `.`).
The result:

```json
{
  "java": {"version": "25.0.3", "feature": 25, ...},
  "options": ["--release", "17", ...],
  "units": [{"source": "/abs/A.java", "ok": false, "errors": [<diagnostic>, ...]}, ...],
  "other": [<diagnostic>, ...]
}
```

One `units` entry per source in input order; `errors` holds the ERROR
diagnostics javac attributes to that source while parsing. `other` holds every
other diagnostic (warnings, notes, errors without a source).

## compile

One javac round of §13.2, in process, with exactly these options in this
order: `--release 17 -proc:none -encoding UTF-8 -parameters -implicit:none
-Xmaxerrs 1000000 -Xmaxwarns 0 -XDshould-stop.ifError=FLOW`, then `flags`,
then `-cp <classpath joined with the path separator>` (left out, with an empty
user class path, when `classpath` is empty), then `-d <output>`.

```json
{"sources": ["/abs/A.java"], "flags": [], "classpath": ["/opt/android-sdk/platforms/android-37.0/android.jar"],
 "output": "/abs/out"}
```

`output` is created when missing; javacheck never empties it.

```json
{
  "java": {...},
  "options": [...],
  "success": false,
  "errors": 2,
  "warnings": 0,
  "classes_written": false,
  "classes": ["fx.java.arith.Arith", ...],
  "diagnostics": [<diagnostic>, ...]
}
```

`classes` lists the binary names of the class files javac wrote in this round
(from its `GENERATE` task events), sorted; `classes_written` is whether there
is any. With FLOW as the stop policy javac reports definite-assignment,
unreachable-code, exception and capture errors (`compiler.err.var.might.not.have.been.initialized`,
`unreachable.stmt`, `missing.ret.stmt`, `unreported.exception.need.to.catch.or.throw`, ...)
alongside attribution errors such as `cant.resolve.location`, and writes no
class file when there is any error. `diagnostics` are in javac's order.

javac fails a round without reporting an error only when it ended abnormally:
it caught an error of its own (a `StackOverflowError` on deeply nested
source, an `OutOfMemoryError`, a broken class initialiser), printed its "An
exception has occurred in the compiler" banner on standard error and
returned. That is no result, so `compile` then fails as an internal error
(exit status 3, "javac compile ended abnormally"), never `"success": false`
with no error. `parse` does the same when javac returns fewer trees than
sources (recent JDKs rethrow the error from `parse`, which is an internal
error too).

A diagnostic, in both commands:

```json
{"code": "compiler.err.cant.resolve.location", "kind": "ERROR", "source": "/abs/A.java",
 "start": 24, "end": 36, "position": 24, "line": 2, "column": 20, "column_utf16": 13,
 "message": "cannot find symbol\n  symbol:   variable x\n  location: class A"}
```

`kind` is javac's `Diagnostic.Kind` (`ERROR`, `WARNING`, `MANDATORY_WARNING`,
`NOTE`, `OTHER`). `source` is the path as the input gave it, or null. `start`,
`end` and `position` are offsets in UTF-16 units into the source text as javac
decoded it (UTF-8), null where javac has none; attribution through a source
map uses them. `line` and `column` are javac's, 1-based: javac expands a tab to
the next multiple of 8 in `column`. `column_utf16` is the 1-based column in
UTF-16 units without tab expansion. `message` is javac's text in the root
locale.

## exec

The execution-equivalence harness of §13.3. One `exec` runs one variant: all
of its sets, one after the other, in one child JVM (restarted as described
below).

### Input

```json
{
  "variant": "d8-debug",
  "deadline_ms": 2000,
  "max_tuples": 512,
  "tuple_budget": 2048,
  "difference_limit": 32,
  "budget_ms": 0,
  "java": "/usr/lib/jvm/java-25/bin/java",
  "jvm_options": ["-Dfile.encoding=UTF-8", "-Dsun.jnu.encoding=UTF-8"],
  "stubs": ["/abs/run-stubs"],
  "sets": [{
    "name": "arith",
    "original": ["/abs/orig-classes"],
    "recompiled": ["/abs/final-round-classes"],
    "removed_units": ["fx.java.arith.Arith"],
    "drivers": ["/abs/harness-classes"],
    "stubs": ["/abs/set-stubs"],
    "fallback_tainted": [{"class": "fx.java.arith.Arith", "name": "intBinary", "descriptor": "(II)I"}],
    "nondeterministic": [{"class": "op.Guarded", "name": "notOpaque", "descriptor": "()Ljava/lang/String;"}],
    "methods": [{"class": "fx.java.arith.Arith", "name": "intLit8", "descriptor": "(I)I",
                 "ints": [7, 127, 16, 85, 3, -128], "chars": [97], "strings": ["x"],
                 "signature": "<T:Ljava/lang/Object;>(Ljava/util/List<TT;>;)V"}]
  }]
}
```

Everything but `sets` and each set's `name` and `original` is optional.
`deadline_ms` (default 2000) is the per-call deadline, `max_tuples` (512) the
largest full product, `tuple_budget` (4 × `max_tuples`, at least `max_tuples`)
the most tuples of one subject (see Domain), `difference_limit` (32; 0 for
none) how many differing calls are listed per subject (all are counted),
`budget_ms` (0: none) a wall-clock budget for the whole run (see Determinism,
deadlines and re-runs), `java` the child's `java` (default: the one running
javacheck), `jvm_options` options of the child JVM (see Environment and
loaders) and `stubs` class directories or JARs appended to every loader of
every set (each set's own `stubs` follow them). Paths are class directories
or JARs.

- `original`: the original classes of the set (javac output of the fixture
  sources with the fixture command).
- `recompiled`: the final round's recompiled classes (§13.2 step 4).
- `removed_units`: binary names of the top-level classes of units §13.2
  removed. R gets their original class files (every class whose outermost
  class is one of them) ahead of `recompiled`; their subjects are
  `unit-excluded`.
- `drivers`: compiled `harness/` drivers of the set, appended to all three
  loaders unchanged; their named classes are subjects too.
- `stubs`: oracle-only classes (the deobfuscation sets' `android.*` stand-ins,
  `docs/DEOBF.md` §13.1), appended after everything else to every loader the
  child makes: O1, O2, R, the constructor probes' fresh loaders and the
  reflection-only loader. Stub classes are never subjects, never counted and
  never `r_only_classes`; one run gives the same stubs to both sides.
- `fallback_tainted`: the subjects that can reach a forced or tier-3/4 method
  through the program model (§13.3); the Rust side computes the set.
- `nondeterministic`: subjects whose results the caller knows to depend on a
  varying source, such as the deobfuscation sets' clock stub
  (`docs/DEOBF.md` §13.1: values that depend on it are excluded from
  comparison). They run on every side, but none of their components is
  compared: each tuple whose sides complete counts as `nondeterministic`
  (not `executed`), whatever the two original runs gave. Two runs cannot
  always tell such a value apart: `(char) (uptimeMillis() % 7)` repeats one
  run in seven.
- `methods`: per method, the DEX constants that extend its domain: `ints`
  (every integer constant: switch keys and literal operands, as 64-bit
  integers), `chars` (UTF-16 units), `strings`, and `signature`, the method's
  generic signature (DEX `dalvik.annotation.Signature`, joined). Keys are
  binary class name, member name (`<init>`, `<clinit>`) and erased JVM
  descriptor. A method without an entry has the base domain, and a missing
  `signature` falls back to the original's reflected generic types. A
  `<clinit>` entry also says that the class has a static initialiser in the
  DEX, which puts its class initialisation in the coverage counts (see
  Output), so the drivers pass an entry for every method with code,
  constants or not.

### Environment and loaders

The child is `java -XX:+UnlockExperimentalVMOptions -XX:hashCode=2
-XX:-ShowCodeDetailsInExceptionMessages -Xmx512m -Xss4m <jvm_options> -cp
<javacheck> javacheck.Child`, started by javacheck with the `java` above;
`-XX:hashCode=2` makes every identity hash code 1. `jvm_options` (none by
default) follow the fixed flags, in the child that re-runs too: the
deobfuscation oracles pass `-Dfile.encoding=UTF-8 -Dsun.jnu.encoding=UTF-8`
and a locale (`-Duser.language=tr -Duser.country=TR`, `docs/DEOBF.md` §13.3).
Each is one argument, `-D<property>[=<value>]`, the property named with
`[A-Za-z0-9._-]` and outside the platform's own namespaces (`java.`, `jdk.`,
and `sun.` but `sun.jnu.encoding`), which the launcher and the VM read at
startup to choose the class path, the system class loader, the modules or the
security manager (`-Djava.system.class.loader=..`,
`-Djava.security.manager=allow` and `-Djdk.module.main=..` end the VM).
Anything else is an input error: VM options (`-Xinternalversion` and
`-XX:VMOptionsFile=..` end the VM before the child runs, `-Xbootclasspath/a:..`
puts classes ahead of every loader, and `-XX:hashCode=0` would override a fixed
flag, since the last setting wins), `-cp`, `-jar`, `--add-opens`, `-ea`, .... The output's `child_flags` lists the fixed
flags followed by them, and `jvm_options` lists them alone. No `android.jar` is on any path. It talks to
javacheck through request and answer lines on its standard input and output;
`System.out` and `System.err` are replaced inside it, so code under test
cannot reach that channel.

Per subject the child makes three fresh `URLClassLoader`s with the platform
class loader as parent: O1 and O2 over `original` plus `drivers`, R over the
removed units' original class files, `recompiled` and `drivers`. Calls run on
a thread named `javacheck-call` whose context class loader is the side's
loader. Static state lives per loader, so it carries from one tuple to the next
within a subject, the same way on every side.

### Subjects

Every class file of `original` and `drivers` is loaded in a reflection-only
loader without initialisation. A class is *named* unless it is synthetic,
hidden, anonymous or local. For each named class (top-level and member, of any
access, interfaces and annotations included) the subjects are: class
initialisation (`<clinit>`, `()V`, kind `class-init`: the static state right
after `Class.forName(name, true, loader)`), every non-synthetic constructor
(kind `constructor`) and every non-synthetic, non-bridge method (kind
`method`). They run sorted by class, name and descriptor. A subject is found in
R by binary name, member name and erased descriptor, whether or not the domain
can call it; one that is not there (or whose class cannot be loaded in R) is a
difference with the reason, unless it is unit-excluded. A class file the
reflection loader cannot load (its superclass is missing, say) is listed in
`class_errors` and has no subjects; the rest of the set runs. Classes of `recompiled` that the original lacks are listed
as `r_only_classes`, and are not a difference. Anonymous, local, lambda and
synthetic classes are never matched by name; their instances are observed
through the projection.

### Domain

Per parameter, by erased type:

| type | values, in order |
|------|------------------|
| `boolean` | `false`, `true` |
| `byte`, `short`, `int`, `long` | `0, 1, -1, 7, 42, MIN, MAX`, then for each of the method's `ints`: `c, c-1, c+1`, keeping those in the type's range |
| `char` | `'\0', 'a', 'x', ' ', '\n', 'é', '￿'`, then the method's `chars` |
| `float`, `double` | `0, -0.0, 1, -1, 1.5, MIN_VALUE, MAX_VALUE, NaN, +∞, -∞` |
| `String` | `null, "", "abc", "42", "-7", " 5 "`, then the method's `strings` |
| boxed types | `null`, then the primitive domain boxed |
| arrays whose innermost component is primitive, `String`, `Object` or boxed, any dimension | `null`, empty, and three elements: the component domain's values at positions 1, 2 and 3 (wrapping), so `int[]{1,-1,7}`, `boolean[]{true,false,true}` |
| `Object` | `null, "abc", Integer 7, int[]{1,2,3}` |
| `List`, `Collection`, `Iterable` | `null`, an empty `ArrayList`, an `ArrayList` of three elements (positions 1 to 3) of the element type's domain: the type argument from `signature` or the reflected generic type; the bound of a type variable or wildcard (the lower bound of `? super X`); `Integer` when raw, `?`, or a variable bounded by `Object`. No third value when the element type has no domain |
| enums of the set | `null`, then every constant by name, in declaration order |
| one-method interfaces (JDK or set; annotations excluded) | `null`, a `Proxy` returning a fixed value, a `Proxy` throwing `IllegalStateException("javacheck: throwing proxy of <interface>")` |
| sealed one-method interfaces (sealed in the original) | `null` |
| other set interfaces, abstract set classes | `null` |
| concrete set classes | `null`, then one instance per constructor (sorted by descriptor) whose parameters all have a domain, built with the first value of each parameter's domain (`0`, `false`, `'\0'`, `0.0` or `null`, so every set-class argument is null); a constructor is kept only when it builds an instance (probed once per set in a fresh loader under the deadline) |
| anything else (`Map`, `StringBuilder`, `Number`, arrays of set classes, ...) | none: the subject is not callable |

A one-method interface has exactly one abstract method that is not a public
method of `Object`; several abstract methods with one name and arity (a
generic method and its specialisation) count as one. The fixed value, by
return type: `void` nothing; `boolean` `true`; `byte`, `short`, `int`, `long`
`7`; `char` `'x'`; `float`, `double` `1.5`; boxes the boxed value; `String`,
`CharSequence`, `Object` `"abc"`; `List`, `Collection`, `Iterable` an empty
`ArrayList`; arrays an empty array; enums the first constant; anything else
`null`. Both proxies answer `hashCode` 1, `equals` by identity and `toString`
`javacheck-proxy:<interface>`, and run default methods.

No `Proxy` can implement a sealed interface (JDK 17 and newer refuse it), so
the original can never receive one, and the domain of a sealed interface is
`null` alone. The decision is the original's: below min-api 34 the DEX carries
no `PermittedSubclasses`, so the recompiled interface is an ordinary one
(`docs/DECOMPILE.md` §9), and the domain must not depend on that. Wherever a
domain is computed in a side's loader (a functional value applied in the
projection), the interface is looked up by name among the original classes,
so every side gets the same domain.

Receivers of an instance method: every constant of an enum (no `null`), or
the instances of the declaring class as above. Not callable: abstract methods,
instance methods of interfaces and abstract classes, instance methods without a
receiver, constructors of enums and abstract classes, and any member with a
parameter without a domain. Each subject's summary says why.

Tuples range over the receiver (first) and the parameters, as indices into
the domains: the full product in odometer order (last position fastest) when
it has at most `max_tuples` tuples, otherwise an all-pairs cover: IPOG over
the positions sorted by size, largest first, with a greedy horizontal step
(the value covering most uncovered pairs, the lowest on a tie) and a vertical
step, unset positions taking value 0. It holds every pair of values of every
two positions, so every value in every position, and has no randomness. A
single position over the bound takes every value.

The cover holds at least the product of the two largest domains, and an
integer domain grows by up to three values per constant of the method, so the
tuple count is quadratic in the constant count. `tuple_budget` (default 4 ×
`max_tuples`, 2048) bounds it: when the tuples above exceed the budget, every
domain is cut to its first `L` values (the base values first, then the
method's constants in the order given) for the largest `L` whose tuples fit,
and the tuples are built over the cut domains by the same rule. The subject's
summary gives `L` as `domain_cap`; `domain_sizes` stays the full sizes. Two
`int` parameters with 50 constants each (157 values) get `L` 45 and 2025
tuples instead of 24,649. Functional values are applied the same way within
512 applications.

### Observation

Per call and side, after building the receiver and arguments fresh in that
side's loader, the child records these components:

- `outcome`: `{"returned": <projection>}` (null for `void` and class
  initialisation, the new instance for a constructor), `{"threw":
  <throwable>}` (the cause of an `InvocationTargetException`, or an error such
  as `ExceptionInInitializerError` or `NoSuchMethodError`), or
  `{"build-failed": {"position": i, "threw": <throwable>}}` when a receiver or
  argument could not be built. It is compared like any other outcome, on every
  side: building a receiver or a set-class argument runs the set's
  constructors and static initialisers, so an original that refuses a second
  instance must be matched by an R that refuses it too.
- `receiver`: its state after the call (instance methods).
- `argument <i>`: the state after the call of every parameter declared as an
  array, `Object`, `List`/`Collection`/`Iterable` or a concrete set class.
- `static <class>.<field>`: every non-synthetic static field of the declaring
  class and, except for class initialisation, of its member classes at any
  depth (reading one initialises that class).
- `stdout`, `stderr`: what the call wrote to `System.out` and `System.err`,
  decoded as UTF-8, at most 64 KiB (then a byte count and CRC-32), with the
  line numbers of `\tat ...(File.java:N)` stack frames removed (recompiled
  classes have other line numbers) and `$$Lambda/0x...` suffixes removed.

### Projection

A loader-neutral JSON tree; two projections are equal when their compact JSON
texts are.

| value | projection |
|-------|------------|
| null | `null` |
| primitives and boxes | `"int:7"`, `"long:-1"`, `"boolean:true"`, `"char:U+0061"`, `"float:1.5#3fc00000"`, `"double:-0.0#8000000000000000"` (the hex is `floatToIntBits`/`doubleToLongBits`, which keeps -0.0 and canonicalises NaN) |
| `String` | `"String:<content>"` (cut at 65536 units, then the length and `hashCode`) |
| `Class` | `"Class:<designation>"` |
| enum constant | `"enum:<declaring class>.<name>#<ordinal>"` |
| `Throwable` | `{"throwable": <designation>, "message": <message>, "causes": [<designation>, ...]}`; the message without `@[0-9a-f]+`, without parenthesised text naming a `loader`, without `$$Lambda` suffixes |
| array | `{"array": <component designation>, "length": n, "elements": [...]}` |
| JDK `Map` | `{"map": <class>, "size": n, "entries": [[k, v], ...]}`, entries sorted by their JSON text (a multiset) |
| JDK `Set` | `{"set": <class>, "size": n, "elements": [...]}`, sorted likewise |
| other JDK `Collection` | `{"list": <class>, "size": n, "elements": [...]}` in iteration order |
| JDK `Optional` | `{"optional": <class>, "value": <projection> or "empty"}` |
| JDK `CharSequence`, `Number` | `{"jdk": <class>, "text": <toString>}`, the text compared as it is but for `$$Lambda` suffixes (identity hashes are already 1, so unlike a message it keeps `@` and hex digits and parenthesised text) |
| annotation | `{"annotation": <type>, "text": <toString>}` |
| functional value (an unnamed class or proxy implementing a one-method interface) | `{"function": <designation>, "applied": [{"args": [...], "returned" or "threw" or "build-failed": ...}, ...]}`: applied to the domain of its method (set-class parameters `null` only, interfaces sealed in the original without proxies), tuples as above; inside an application a functional value is `{"function": <designation>}` only (depth 1) |
| other proxy | `{"proxy": <designation>}` |
| set-class instance | `{"object": <designation>, "fields": {...}}`: every non-synthetic instance field, sorted by name per class from the object's own class up, inherited ones keyed `<declaring designation>.<name>`; a JDK superclass other than `Object`, `Record` and `Enum` adds `"super:<class>"` with its JDK projection; expanded to depth 3 (deeper: `"fields": "depth-limit"`) |
| any other JDK object | `{"jdk": <class>}` |
| a value already on the path | `{"cycle": <designation>}` |

A *designation* is the binary name; for a proxy class `proxy:<interfaces>`,
for a hidden, synthetic, anonymous or local class
`anonymous:<superclass designation>:<interface designations, sorted, comma-separated>`,
for an array `<component>[]`. Arrays and collections keep their first 256
elements (sets and maps are sorted over their first 4096 first), containers
nest at most 64 deep, and one call's projections hold at most 100,000 nodes
(then `"budget-exceeded"`).

### Determinism, deadlines and re-runs

Each tuple runs O1, then O2, then R. A component whose O1 and O2 projections
differ is nondeterministic and left out of that call's comparison; the
comparison covers the components the original (O1) has, so R-only static
fields of R-only classes do not count. Each side's call (building, the call,
the observation) runs under the deadline. A timeout or a `VirtualMachineError`
ends the child right after it is reported, since a thread cannot be stopped;
javacheck starts a new child, which continues the subject at the next tuple
with fresh loaders. A child that dies without a word (a `System.exit` in the
code under test, a crash) is treated the same way at the side that was
running, and one that answers nothing for twice the deadline plus 30 s is
killed. When the original (O1 or O2) fails so, the tuple is
`original-diverges`. When R fails so where the original completed, a child
with `-Xmx2048m` and ten times the deadline replays the subject's tuples from
the start of the current child's run up to that tuple (so static state is the
same) and the tuple counts only if R fails again; otherwise the re-run's
observations are compared. A probe that times out or exhausts the VM marks the
constructor as failing for the rest of the set and restarts the child after the
request. A child whose parent is gone stops at its next answer.

Each of these failures costs the deadline and a child start, and a re-run ten
times the deadline more, so a recompiled method that never returns (the shape
of an infinite loop from a structuring bug) is bounded per subject:

- R failures are re-run only until one persists through its re-run. After
  that, a later R failure of the subject is a difference as it stands, listed
  with `"rerun_skipped": true`. A re-run that clears the failure does not
  count as persisting, so a load-induced timeout is never a difference.
- At the fourth R failure of a subject (re-run or not, tainted subjects
  included), its remaining tuples are not run: they count as `abandoned`, and
  the subject's `reason` says so. A recompiled method that hangs on every
  tuple costs one re-run and four deadlines and child starts, whatever its
  tuple count.
- `budget_ms`, when set, bounds the whole run: once it has passed, the
  running subject stops after its current tuple (its remaining tuples count
  as `abandoned`), every later subject has status `unrun`, and the run and the
  sets concerned have `"budget_exhausted": true`. Such a result is incomplete:
  an oracle must not pass it. Without it, a run costs at most about
  `tuple_budget` × 3 calls per subject plus the bounded failures above.

Original-side failures are not bounded per subject beyond `tuple_budget`:
they come from the corpus, not from the decompiler, and cost the same for
every variant.

### Classification

Each tuple of a callable subject counts in exactly one of these, checked in
order: `unit_excluded` (the subject belongs to a removed unit: not run),
`abandoned` (not run: the subject reached the R failure limit or the time
budget ran out), `original_diverges` (O1 or O2 timed out, exhausted the VM or
died; an original that completed with `build-failed` does not diverge), a
difference when R still fails after
the re-run (or, once one has persisted, without one), `fallback_reached` (R
threw the dex-rs fallback, see below), `fallback_tainted` (the subject is in
`fallback_tainted`; these subjects run, but no R failure is re-run),
`nondeterministic` when the subject is listed in `nondeterministic`, then the
comparison: a call with a nondeterministic component also counts in
`nondeterministic`, a call with at least one deterministic component is
`executed`, and an executed call with a deterministic component that differs
between O1 and R is a difference. A subject missing in R is one difference;
its tuples count in `calls` only.

R threw the fallback when anything R's code threw during the call, while its
arguments were built, while its static fields were read, or while the
projection ran R's code (applying a returned or stored functional value,
iterating or printing a set class that extends a JDK collection, reading an
overridden `getMessage` or `getCause`) has in its cause chain

- an `UnsupportedOperationException` whose message starts with `dex-rs:`;
- an `ExceptionInInitializerError` whose message starts with `Exception
  java.lang.UnsupportedOperationException: dex-rs:` (HotSpot's record of a
  static initialiser that fell back, the cause of the `NoClassDefFoundError`
  of every later access to that class; checked on JDK 21 and 25); or
- a `NoClassDefFoundError` `Could not initialize class X` where, earlier in
  the same subject and loader, a fallback had X's static initialiser on its
  stack (a class whose initialiser failed because another class's fell back).

So when a nested class's static initialiser falls back in R, every tuple of
every subject that reads its statics is `fallback_reached`, not only the
first.

### Output

```json
{
  "java": {...}, "variant": "d8-debug", "child_flags": [...], "jvm_options": [...], "deadline_ms": 2000,
  "max_tuples": 512,
  "tuple_budget": 2048, "budget_ms": 0, "budget_exhausted": false,
  "totals": {"subjects": 744, "callable": 676, "subjects_executed": 675, "subjects_missing": 0,
             "subjects_unrun": 0, "coverage_callable": 600, "coverage_executed": 599,
             "calls": 13538, "executed": 13507, "nondeterministic": 57, "original_diverges": 31,
             "fallback_reached": 0, "fallback_tainted": 0, "unit_excluded": 0, "abandoned": 0,
             "differences": 0},
  "child": {"starts": 51, "restarts": 31, "reruns": 0},
  "sets": [{
    "name": "arith",
    "counts": {"subjects", "callable", "subjects_executed", "subjects_not_callable", "subjects_unit_excluded",
               "subjects_missing", "subjects_error", "subjects_tainted", "subjects_unrun",
               "coverage_callable", "coverage_executed",
               "calls", "executed", "nondeterministic", "original_diverges", "fallback_reached",
               "fallback_tainted", "unit_excluded", "abandoned", "differences"},
    "budget_exhausted": false,
    "by_kind": {"class-init": {"subjects", "callable", "subjects_executed"}, "constructor": {...}, "method": {...}},
    "differences": [...],
    "r_only_classes": ["fx.java.arith.Arith$Helper"],
    "removed_units_unknown": [],
    "class_errors": [{"class", "error"}],
    "failed_probes": ["fx.A.<init>(I)V"],
    "subjects": [{"class", "name", "descriptor", "kind", "status", "reason", "clinit", "domain_sizes",
                  "domain_cap", "tuples", "calls", "executed", "nondeterministic", "original_diverges",
                  "fallback_reached", "fallback_tainted", "unit_excluded", "abandoned", "differences"}],
    "elapsed_ms": 1128
  }],
  "elapsed_ms": 56303
}
```

`callable` counts the subjects the domain can call on the original (unit-excluded
ones included); `subjects_executed` those with at least one executed call.
Both include the class initialisation of every named class, also of classes
without a static initialiser (interfaces, annotations, plain classes), whose
one call almost always executes, and drivers' subjects; they are not §13.3's
coverage. **§13.3's coverage is `coverage_executed` over
`coverage_callable`**: the same counts over the methods and constructors of
the original classes (not drivers) and the class initialisation of the
classes that have a `<clinit>` in the DEX, which are those with a `<clinit>`
entry in `methods` (§13.1's denominator has `<clinit>` only where the DEX has
one). A class-init subject's summary says which in `clinit`. `by_kind` splits
the plain counts by kind.

A subject's `status` is `run`, `not-callable`, `unit-excluded`, `missing`,
`error` (the child failed outside a call; the reason says how) or `unrun`
(the time budget ran out first). `calls` and the other call counts are summed
over tuples; `tuples` is the subject's tuple count, `domain_cap` the cut that
kept it within `tuple_budget` (absent when none), and `abandoned` the tuples
not run, with the reason in `reason`. A set that cannot be enumerated has an
`error` instead of the rest.

A difference names the subject and either says why it is `missing` in R, or
gives the tuple's index and `arguments` (receiver first, rendered as
`int:7`, `String:abc`, `null`, `int[]{int:1,int:-1,int:7}`,
`ArrayList[...]`, `enum:fx.Color.RED`, `proxy-fixed:java.lang.Runnable`,
`new fx.Point(int:0,null)`), `rerun` when it was classified after a re-run
(an R failure that persisted, or the re-run's observations), `rerun_skipped`
when an R failure counted without a re-run because an earlier one of the
subject persisted, and the differing `components`, each with both projections
and a `diff`: one line per differing leaf, `path: original | recompiled`, at
most 40:

```json
{"subject": {"class": "fx.java.inner.Inner", "name": "lambda", "descriptor": "(I)Lfx/java/inner/Inner$Op;",
             "kind": "method"},
 "tuple": 0, "arguments": ["new fx.java.inner.Inner()", "int:0"],
 "components": [{"component": "outcome", "original": {...}, "recompiled": {...},
                 "diff": ["outcome.returned.applied[3].returned: int:14 | int:15"]}]}
```

### Decisions where §13.3 is silent

- Class initialisation is a subject of every named class, with one tuple.
- The observed arguments include `Object` and list parameters besides arrays
  and set classes, since the domain puts mutable values (`int[]`,
  `ArrayList`) there.
- Functional values are applied, not expanded field by field, whatever their
  class (lambda, anonymous, local or proxy), so a lambda and an anonymous class
  with the same behaviour project alike; the set-class parameters of their
  method take `null` only.
- Captured output loses stack-frame line numbers and lambda class suffixes;
  messages lose the same lambda suffixes besides identity hashes and loader
  descriptions.
- A failed argument or receiver construction is an outcome (`build-failed`),
  compared like any other on every side. The one harness-made value the JDK
  refuses the original, a `Proxy` of a sealed interface, is left out of the
  domain (next item); every other build failure of the original is the
  program's own behaviour (its constructors and static initialisers), which R
  must reproduce.
- Interfaces sealed in the original get no proxies (§13.3 offers them for every
  one-method interface, but the JDK refuses to proxy a sealed one).
- One child serves every set of the variant; its `set` request resets
  everything but the JVM, and each subject has fresh loaders anyway.
- The tuples of a subject are bounded by `tuple_budget` (default 2048), the
  domains cut to a common prefix past it; §13.3 bounds only the full
  product.
- A subject stops at its fourth recompiled-side failure (the rest
  `abandoned`), and only failures before the first that persists are re-run;
  §13.3 re-runs every one.
- §13.3's coverage counts methods, constructors and the class
  initialisation of classes with a DEX `<clinit>`, not drivers
  (`coverage_executed` / `coverage_callable`).
- The harness has been run on JDK 25 (`javac`/`java` on `PATH`) and JDK 21
  (`JAVACHECK_JAVA_HOME=/usr/lib/jvm/java-21-openjdk`).

## probe

The fold probes of `docs/DEOBF.md` §13.2. The deobfuscation tests write the
`root` and `value` of each fold record (`docs/DEOBF.md` §12.2, read through
`stage_records`), in the value form of `dexrs_plugin::json`
(`docs/PLUGINS.md` §4.4); `probe` runs what produced each value on the
original classes and reports the projection of §13.3 (see `exec`) of the
result next to the projection of the folded value.

```json
{
  "java": "/usr/lib/jvm/java-25/bin/java",
  "deadline_ms": 2000,
  "jvm_options": ["-Dfile.encoding=UTF-8", "-Dsun.jnu.encoding=UTF-8", "-Duser.language=en", "-Duser.country=US"],
  "classes": ["/abs/original-classes"],
  "stubs": ["/abs/stub-classes"],
  "records": [
    {"id": "Lov/Use;.hashMod()I@2",
     "root": {"kind": "call", "class": "Lov/Mix;", "name": "hashMod", "descriptor": "(I)I",
              "receiver": null, "args": [{"t": "int", "v": 12345}]},
     "value": {"t": "int", "v": -75}},
    {"id": "..", "root": {"kind": "static-element",
                          "field": {"class": "Lov/Tables;", "name": "KEY", "descriptor": "[I"}, "indices": [2]},
     "value": {"t": "int", "v": 7}},
    {"id": "..", "root": {"kind": "singleton-field",
                          "holder": {"class": "Lop/Sbox;", "name": "INSTANCE", "descriptor": "Lop/Sbox;"},
                          "field": {"class": "Lop/Sbox;", "name": "t", "descriptor": "[[I"}},
     "value": {"t": "[[I", "v": [{"t": "[I", "v": [7, 11, 13, 17]}, {"t": "[I", "v": [19, 23, 29, 31]}]}}
  ]
}
```

`classes` (required) are the original classes, `stubs` the oracle-only
classes appended after them, `jvm_options` and `java` as for `exec`,
`deadline_ms` (2000) the deadline of each run. `id` is any JSON value the
result repeats (the record's index when absent).

**Runs.** One child JVM (`exec`'s, with the fixed flags and `jvm_options`)
serves the run. Each record runs twice, `O1` and `O2`, each in a fresh
`URLClassLoader` over `classes` and `stubs` with the platform loader as
parent, on a thread of its own under the deadline:

- `call`: `Class.forName(class, true, loader)`, then the member found by name
  and erased descriptor (JVM method resolution: the class and its
  superclasses, then its superinterfaces; `<init>` a constructor of the
  class), `setAccessible(true)` where the module system allows it, and the
  call with the receiver and arguments converted below. An instance call
  needs a receiver; a static call ignores one. A call to a `void` method
  other than a constructor has no value and is refused (see Refusals).
- `static-element`: `Class.forName(class, true, loader)`, the static field
  (JVM field resolution: the class, its superinterfaces, its superclass),
  then each index in turn.
- `singleton-field`: the holder's class initialised, its static field read,
  then the named instance field of the object it holds.

**Values.** A value converts to the declared type of its position (a
parameter, the receiver, the result): an integral value to a primitive type
whose range holds it (a DEX register holds a `byte`, `char` or `boolean` as
an `int`), widening as `Method.invoke` widens; a primitive for a reference
type to its own box; `string`, `class` (a descriptor, primitives included),
typed `null` and arrays (`[B`, `[[I`, `[Ljava/lang/String;`, ..., elements
converted the same way, a primitive kind in a reference array standing for
its box) to what they name; `long` and `double` from their canonical
decimal strings, `float` and `double` from their bits. An `unknown`
argument is passed as `null` or zero, since the evaluation did not use it.
The folded value converts to the result type and is projected in the `O1`
loader; a value that does not convert (wrong kind, out of range) makes the
record `different`.

**Refusals.** Records the tests must not write (`docs/TESTING.md`) are
refused before anything runs, with the reason: a root of kind `other`
(covered by execution equivalence only), a call whose receiver is
`unknown`, an `unknown` argument with `"receiver": true`, a call to a `void`
method other than a constructor (the root of an out-param fold,
`docs/DEOBF.md` §10.1 and §12.2: the writer returns nothing and the record
does not name the slot it filled; covered by execution equivalence only), a
folded value that is `unknown`, an `object` (a JVM helper request's form) anywhere, a
record without a root, a kind or a value, a static element without indices
or with a negative one.

**Classification**, per record:

- `equal`: both runs returned, alike, and the result's projection is the
  folded value's;
- `different`: both runs gave the same outcome, and it is a throw (the fold
  claims a value where the original throws), or a result whose projection
  differs (with `diff` lines as `exec` writes them, `value: original |
  folded`), or the folded value does not convert to the result type;
- `nondeterministic`: the two runs differ (`original2` is the second), as
  for `exec`'s components. Unlike `exec`, a probe does not exclude it: one
  folded constant cannot equal both results, so the fold fails
  `docs/DEOBF.md` §13.3, and the deobfuscation tests count it as a problem
  (`DeobfProbeReport::problems`);
- `refused`: not run (`reason`);
- `failed`: the record could not be run as written (a class or member that is
  not there, an argument that does not convert to its parameter, a call
  that reflection refuses), or a run timed out, exhausted the VM or the
  child died (the child is restarted for the next record).

```json
{
  "java": {...}, "child_flags": [...], "jvm_options": [...], "deadline_ms": 2000,
  "totals": {"records": 10, "probed": 7, "equal": 3, "different": 3, "nondeterministic": 1,
             "refused": 2, "failed": 1},
  "child": {"starts": 1, "restarts": 0},
  "records": [{"id": "..", "status": "equal", "original": {"returned": "int:-75"}, "folded": "int:-75"},
              {"id": "..", "status": "different", "original": {"returned": "String:T\u0130TLE"},
               "folded": "String:TITLE", "diff": ["value: String:T\u0130TLE | String:TITLE"]}],
  "elapsed_ms": 912
}
```

`original` is `{"returned": <projection>}` or `{"threw": <throwable>}`. A
fold is checked under each environment of `docs/DEOBF.md` §13.3 by one run
per environment (`jvm_options` with each locale); a folded constant must
equal every result.

## serve

One JVM that runs `parse`, `compile`, `exec` and `probe` requests one after
another, so that a caller with many requests pays for JVM startup and javac's
warm-up once. `dexrs_testkit` keeps a pool of them (`docs/TESTING.md`).

It first writes `{"ready":true}` on standard output. Then it reads one
request per line on standard input:

```json
{"command": "compile", "input": "/abs/in.json", "stdout": "/abs/out", "stderr": "/abs/err"}
```

and runs `javacheck <command> <input>` as the one-shot command would, with
its standard output written to the file `stdout` (truncated first) and its
standard error appended to the file `stderr`; the child JVMs of `exec` and
`probe` append their standard error to the same file, as they would write it
to the one-shot process's standard error. Once both files are complete it
answers one line, `{"status": N}`, N being the exit status the one-shot
command would have had. A request it cannot read, or one for another command
or for input `-`, is answered `{"error": ".."}`. Nothing else goes to its
standard output.

The end of standard input ends the process at once, in the middle of a
request too, so that a server never outlives its caller; a child JVM still
running stops by itself when its own standard input closes. The thread that
reads standard input halts the process however it ends, an error of its own
included. After an internal error (status 3), javac ending abnormally among
them, the server answers and exits: the error may have left state behind
(a class whose initialiser failed) that no later request should meet.

Each request runs with state of its own, as a fresh process would:

- `parse` and `compile` make a new compiler task, diagnostic collector and
  standard file manager, and close the file manager after the result is
  built. javac's process-wide caches (the `ct.sym` file system of
  `--release`, the `jrt:` file system, name tables) hold JDK data only.
- `exec` and `probe` start their child JVMs per request, as before, and kill
  them before answering; each run has its own temporary directory. The
  parent side never loads the classes under test.
- `System.out` and `System.err` are set to the request's files for the
  request and reset after it; standard input is an empty stream. No command
  sets a system property, and none can change the working directory or the
  environment, which are those the server started with.
- A pending interrupt of the request thread is cleared before each request.
- The static fields of the parent side are constants (`List.of` lists,
  compiled patterns, `Domain.NULL`, `Consts.NONE`), except
  `Main.childStderr`, which each request sets and resets. The mutable
  statics of `Child` are only written in a child JVM.

The results are those of the one-shot command but for `elapsed_ms` and what
depends on time (`budget_ms`, a call that meets its deadline on one run and
not the other); the stack trace of an internal error has the frames of
`serve` beneath those of the command.
