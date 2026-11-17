# Deobfuscation fixtures

The fixture sets of `docs/DEOBF.md` §13.1: the Java sources of the
jadx-string-decrypt plugin's test samples
(`/opt/github/jadx/jadx-plugins/jadx-string-decrypt/src/test/resources/test-samples`),
copied unchanged with their package names; the set `trust` of plugin run P4,
which exercises §4.1's fifth assumption (`trust-statics`) from both sides; the
sets `forward` (§9) and `appkey` (§11.2) of plugin run P5; and the manifest of
the plugin's fixture tests and of those sets. `dexrs-testkit` lists them (`deobf_sets`, `deobf_manifest`) and
drives the oracles over them (`deobf_probe`, `deobf_exec`).

| set | plugin sample | classes | stubs |
|---|---|---|---|
| `overhaul` | `overhaul-src/ov` | `ov.Base`, `FinalBase`, `Mix`, `Refl`, `Sub`, `Tables`, `Use`, `Xor` | none |
| `opaque` | `opaque-src/op` | `op.Guarded`, `Leaky`, `Sbox` | the plugin's `opaque-src/stubs/android/**` |
| `seedpool` | `seed-pool-src/pool` | `pool.Fog`, `Use` | none |
| `scratch` | `scratch-object-src/obf` | `obf.Api`, `Codec`, `HexSink`, `Unfog`, `Use` | none |
| `stringfog` | `stringfog-src` | `com.github.megatronking.stringfog.IStringFog`, `.xor.StringFogImpl`, `com.yausername.youtubedl_android.StringFog`, `sf.fixture.Use` | none |
| `crypto` | `crypto-decryptor-src/crypto` | `crypto.fixture.Dec`, `Use` | an AOSP port of `android.util.Base64` |
| `trust` | written for §13.1 (plugin run P4; `ri` in plugin run P4c) | `gs.*`, `pb.*`, `at.*`, `mj.*`, `tp.Tamper`, `ri.*` | none: it runs on the JDK alone |
| `forward` | written for §9 (plugin run P5), from `Eval.markForwardingWrappers:731` | `fw.Dec`, `W`, `Late`, `Use`, `Neg` | none |
| `appkey` | written for §11.2 (plugin run P5), from `CryptoDecryptorTest`, `Eval.isDecryptorMethod:1384` and `Eval.tryDecrypt:73` | `ak.Dec`, `Use`, `Pipe` | none |

## The trust set

Each package holds a static key table that only one of the strict rules of
`docs/DEOBF.md` §4.2 to §4.4 blocks, with readers in another class (or in an
override, for the callback rule), so that each rule's effect stays on its own
table; with `trust-statics` (the default) every table folds, with
`trust-statics=false` each is refused, and `tp.Tamper` violates the
assumption on purpose:

- `gs` (gson's reflective binding): `Binder.bind` sets, by reflection, every
  declared field of `target.getClass()` whose name is in its argument, the
  target being a `Bean`. The facts cannot name the field, so the write may
  reach every field of `Bean` and its subclasses (§4.3; `getClass()` on a value
  of static type T names T and its subclasses), `Settings.K` included, and the
  lookup makes `K` mutable (§4.4). Readers `gs.Use.port` (8443) and `host`
  (`"cfg.local"`, built from the table in a local `char[]`).
- `pb` (protobuf-lite): `Schema` looks `Msg`'s fields up by names read from
  its argument (`reflectField`) and writes them through `sun.misc.Unsafe`
  offsets; the lookup may obtain `Msg.K` (§4.4), while the Unsafe write
  reaches instance fields only (§4.3, §3.6 P18). `Wire` is written through the
  offset of a `Field` its caller passes and nothing looks it up: its table is
  the one of the set the strict rules do not block (when P18 holds). Readers
  `pb.Use.limit` (4096, `Msg.K`) and `window` (512, `Wire.K`). Nothing names
  `staticFieldOffset` or `staticFieldBase`, and no method takes an offset as an
  argument, so execution equivalence never writes through an offset it made
  up.
- `at` (an `AtomicReferenceFieldUpdater` held in a static, as kotlinx.atomicfu
  and guava's `AbstractFuture` hold theirs): `Links.STATE` is built for the
  first volatile field `Node.class.getDeclaredFields()` lists. The updater
  writes volatile instance fields only (§4.3, P18); the lookup may obtain
  `Node.K` (§4.4). Reader `at.Use.retries` (1999).
- `mj` (the com.mistral.jon shape, `z.bdh.a([B)`): `Dec.a` decrypts
  AES/ECB/PKCS5Padding with the key cut from the end of its argument, its
  constants masked by its own non-final table; `Screen` and `Upload` fill a
  non-final `long[] a` in their static initialisers and then decrypt their
  `TITLE` from bytes computed from it (`"Screen recorder"`, `"Upload
  endpoint"`). `Dec.a` hands `Cipher.init` a key that `Dec.key` returns as a
  `java.security.Key`, an interface a program class may implement, so that call
  is a framework call that may run any override (§4.2), the only one `Dec.a`
  makes (a failure returns null rather than constructing an exception): under
  the strict rules `Screen.hashCode` (1080) may run while `Screen` initialises
  and its read is refused (§4.6 rule 2), the report's `during(D)` enlargement
  naming the `Cipher.init` (`Dec.a` at 0x2c in every variant);
  the reads inside the static initialisers fold in both modes (§4.6's
  in-`<clinit>` reads), and the titles fold with the JVM helper.
- `tp.Tamper`, the deliberate violation: its static initialiser fills a decoy
  table, which `install` replaces through a `Field.set` whose name `installed`
  computes. `secret` returns 1234 with the decoy and 5678 once `installed` ran:
  with `trust-statics` the stage folds the decoy, wrong by design, which
  execution equivalence shows (`installed` returns 1234 recompiled, 5678 in
  the original); with `trust-statics=false` nothing of `Tamper` folds. The
  table is not final: the JVM refuses `Field.set` of a static final field even
  after `setAccessible(true)`.

The package `ri` (plugin run P4c) holds no static table and no manifest row: it
holds the shapes of the rules P4c added, which `dexrs-deobf`'s tests
`deindirect_init.rs` and `crackme_rules.rs` check the stage's decisions on and
the oracles execute in every variant and locale with the rest of the set:

- `ri.Use`, de-indirection and class initialisation (`docs/DEOBF.md` §8.2 (3),
  decision D2): `Target`, `Iface` and `Impl` have static initialisers that add
  to `Use.log`, which execution equivalence observes after each call.
  `maybeNull` (a receiver that may be `null`, `Target` not initialised at the
  call) and `viaInterface` (a non-null receiver of an interface's method,
  `Iface` not initialised) stay reflective; `fresh`, `afterRead` and
  `viaInterfaceAfterRead` (a new instance, a dominating read that initialises
  the class) are made direct. On the JVM, `Method.invoke` of an interface method
  initialises the interface, so a direct `viaInterface` shows as a difference;
  the JVM checks a `null` receiver before it initialises the class, unlike ART,
  so `maybeNull` behaves alike in both forms there.
- `ri.Shapes`, the crackme's rules with their negatives: dead checked handlers
  (`deadHandler`, `liveHandler`), the objects of a replay (`seeded`,
  `seededEscapes`), objects built afresh in a loop's body (`builtInTheLoop`,
  `builtBeforeTheLoop`), `setAccessible` and lookups of framework members under
  §3.6 P19 (`trimmed`), the standard streams a decoder ignores (`banner`,
  `bannerTimed`), array `forName` (`arrays`) and a receiver merged from two
  strings (`merged`). The negatives the review of P4c found missing write what
  the stage must keep into `Shapes`' statics (`log`, `out`, `bytes`, `alias`),
  which execution equivalence compares: an unwrapping handler that stores into
  an array allocated before the call (`handlerStoresEscaping`), calls of a
  replayed slice that change an object they do not take, through the object
  that holds it (`stepThroughField`) or another name of it (`stepThroughAlias`),
  and calls that write an array folded as a constant and read afterwards
  (`stepWritesKnownArray`, a call of the slice; `foldSiteWritesFoldedArray`,
  the folded call itself).

`DeobfSet::trust_violations` names `tp.Tamper`: the oracles run the trust set
with the option on, where `Tamper` must show its wrong fold and no other class
a difference, and with it off, where nothing may differ.

The samples' `Gen.java` files (host programs that print the expected values or
generate the pool) and `README.md` files are not copied: they are not part of
the samples' DEX files.

## The forward set

Forwarding wrappers (`docs/DEOBF.md` §9): static methods that pass their own
parameters unchanged to a callee, in classes the obfuscators mark synthetic.
javac cannot write the flag, so the set's `synthetic` file lists `fw.W` and
`fw.Late`, and the build sets `ACC_SYNTHETIC` in their class files before
dexing (`scripts/build-fixtures.sh`, `mark_synthetic`); the oracles run the
classes as javac wrote them, which behave alike, and which `javacheck exec`
keeps as subjects. Both are referenced from `Use` and `Neg`, so each is a unit
of its own (`docs/DECOMPILE.md` §2, rule (2) does not apply).

- `fw.Dec`: `dec(off, len)`, a pure decoder over a string pool (XOR 0x2A);
  `byCaller(off, len)`, the same keyed on the length of the name of the class
  two frames up (`Thread.getStackTrace`), `fw.W` through `W.wrapStack`; `cat`.
- `fw.W` (synthetic, no static initialiser, so init-pure): `wrap`
  (`sb.append(dec(off, len))`), `chain` (the plugin's own example,
  `sb.append(dec(a, b)).append(s)`), `join` (`cat(dec(off, len), s)`),
  `wrapSync` (`synchronized`), `wrapStack` (calls `byCaller`). d8 `--release`
  and R8 compile `chain` to two appends on `sb` and a return of `sb` (they
  know that `append` returns its receiver), so `sb` is used three times there
  and §9's "every parameter used exactly once" holds only in the d8 debug
  variant: `dexrs-deobf`'s `tests/manifest.rs` pins `fw.Use.chained` per
  variant (inlined in d8 debug, kept in the other two), and the manifest's
  rows use the other wrappers, whose shapes are the same in every variant.
- `fw.Late` (synthetic): a static initialiser that appends to `Neg.log`, so
  its initialisation is not init-pure; `touch()`, `join`.
- `fw.Use`, the positives: `inlined` (`W.wrap(0, 9, sb)`: once inlined,
  `dec(0, 9)` folds to `"forwarded"`, which the call itself, whose builder is
  not constant, never gives), `chained` (`W.chain`, above), `joined`
  (`"joined"`), `afterTouch` (`Late.touch()` dominates `Late.join`, so Late's
  initialisation is guaranteed: `"touched"`).
- `fw.Neg`, one negative per condition: `synced` (synchronized), `stack` (a
  callee that observes its caller: inlined, the text would be keyed on
  `fw.Neg`), `guarded` (the call inside a `try`), `uninit` (`Late.join` with
  nothing that initialises `Late` before it: inlining would skip the
  initialiser, which execution equivalence sees in `Neg.log`).

R8 keep-all inlines none of the wrappers (`r8-folded` is `no` on every row).

## The appkey set

Appended-key decryptors (`docs/DEOBF.md` §11.2): static
`([B)Ljava/lang/String;` methods that call `Cipher.doFinal` on a blob whose
last 16 bytes are the AES key. Each takes its `Cipher` from a cache in a
static `HashMap` under a monitor, which the evaluator does not run, so the
calls are kept in the default mode, with or without the JVM helper, and fold
only in the `appended-key-cipher` mode, which reads a candidate as the
configured scheme without running it.

- `ak.Dec.a`: exactly the default scheme (AES/ECB/PKCS5Padding, the last 16
  bytes the key, UTF-8).
- `ak.Dec.b`: the scheme, then every byte XOR 0x60: the scheme alone gives
  control characters, which the mode discards as not printable and counts.
- `ak.Use.secret` (`"appended key secret"`, key `"dex-rs fixture!!"`) and
  `postXor` (`"post-xor secret"`, key `"post-xor key 16b"`): the manifest's
  rows, in the default mode and in the `appended-key-cipher` mode (the latter
  need the helper).
- `ak.Pipe`: more calls for the replacement-pipeline tests of
  `docs/PLUGINS.md` §7 (`dexrs-deobf`'s `tests/pipeline_oracle.rs`): `again`
  (the blob of `secret`: the same request frame from another site),
  `blobKept` (the same blob, stored into `Pipe.last` after the call, so its
  build stays whatever a pipeline's `cleanupArgs` ask) and `fromParam` (an
  `unknown` operand).

The blobs were made once with AES/ECB/PKCS5Padding on the JDK and their keys
appended; `Use`'s comments give the keys and the plaintexts.

## Build

`scripts/build-fixtures.sh` (`ONLY=deobf` or `ONLY=deobf/<set>`) compiles each
set with the fixture command (`javac -g -parameters --release 17 -encoding
UTF-8 -Xlint:none`; the plugin used `--release 11`, which changes no shape the
samples rely on), its `stubs/` first and on the class path, and dexes the
classes, never the stubs, three ways at `--min-api 21`, as the samples'
READMEs say: `fixtures/dex/deobf-<set>.dex` (d8 `--debug`),
`deobf-<set>.release.dex` (d8 `--release`) and `deobf-<set>.r8.dex` (R8 with
`fixtures/src/java/r8-default.cfg`, keep everything; the trust set's own
`proguard.cfg` adds `-dontwarn sun.misc.Unsafe`, which `android.jar` lacks), with
the reference files of every other set. The DEX files name the real framework classes, which d8 and
R8 resolve in the SDK's `android.jar`. The deobfuscation tests run the stage
with `min-sdk` 21 (`DEOBF_MIN_SDK`).

R8 shapes worth knowing: it folds `Use.builderLinear` (`"ab1"`) and
`Use.charSequenceLen` (`5`), removes `Use.requireStatement`'s call, collapses
`Refl.unbox`'s and `unboxBool`'s `valueOf`/`xxxValue` pairs, rewrites
`appendChar` to `String.valueOf(Character.valueOf('a'))`, folds `use3`'s
`(char) (Color.rgb(0, 0, 0) + 16777284)` argument to `'D'`, and outlines
`Dec.b`'s `java.util.Base64` calls (API 26, above the min-api) into a
synthetic `crypto.fixture.Dec$0`. d8 `--release` folds `builderLinear` too,
rewrites the unbox pairs to a null check (`Integer.valueOf(i).getClass()`) and
removes `requireStatement`'s `Objects.requireNonNull` call; it leaves every
other site's invokes as d8 `--debug` makes them, which the manifest test checks
(see `r8-folded`). In the trust set, d8 `--release` and R8 compute the table
reads of `mj.Screen`'s and `mj.Upload`'s static initialisers themselves (the
values are still in registers), so only the d8 debug variant reads those tables
again there; R8 reads `Settings.K` and the other tables into locals before
indexing them, which the manifest's patterns accept; and d8 rewrites
`AtomicReferenceFieldUpdater.compareAndSet` into a synthetic helper class, so
`Links` uses `getAndSet`.

## Stubs

`stubs/` holds oracle-only classes that compile and run the originals; every
loader of a probe or an execution gets them (`javacheck`'s `stubs`), the
original side and the recompiled one alike. Each is AOSP's implementation,
cited by file and tag in its header, or returns a constant:

- `opaque/stubs/android/graphics/Color.java`: `blue`, `rgb(int, int, int)`,
  AOSP's bodies (`frameworks/base graphics/java/android/graphics/Color.java`,
  android-17.0.0_r1; the same expressions at android-5.0.0_r1).
- `opaque/stubs/android/text/TextUtils.java`: `getTrimmedLength`, `getChars`
  and `indexOf(CharSequence, char[, int[, int]])`, AOSP's bodies
  (`core/java/android/text/TextUtils.java`, android-17.0.0_r1 and
  android-5.0.0_r1). The four-argument `indexOf` reads a `String`,
  `StringBuilder`, `StringBuffer` or `GetChars` through `getChars` in chunks of
  500 code units, so an `end` past the text throws
  `StringIndexOutOfBoundsException` before any character is compared, and any
  other `CharSequence` through `charAt`; the port allocates the 500-unit buffer
  where AOSP takes it from a one-slot cache, with the same results. The
  plugin's stub computed `getTrimmedLength` as `s.toString().trim().length()`,
  the same for a `String`.
- `opaque/stubs/android/text/GetChars.java`: AOSP's interface
  (`core/java/android/text/GetChars.java`, android-5.0.0_r1 and
  android-17.0.0_r1), which `TextUtils` tests for.
- `opaque/stubs/android/view/KeyEvent.java`: `getModifierMetaStateMask()`
  returns `0x770FF`, AOSP's `META_MODIFIER_MASK` at both tags.
- `opaque/stubs/android/view/ViewConfiguration.java`: `getTouchSlop()` 8 and
  `getDoubleTapTimeout()` 300, AOSP's defaults (device ranges, §11.1).
- `opaque/stubs/android/os/SystemClock.java`: `uptimeMillis()` is
  `System.nanoTime() / 1_000_000 + 1`, a clock (§13.1): values that depend on it
  are nondeterministic.
- `crypto/stubs/android/util/Base64.java`: AOSP's
  `core/java/android/util/Base64.java` at android-17.0.0_r1 (identical at
  android-16.0.0_r1, and at android-5.0.0_r1 but for two annotations), less the
  `@UnsupportedAppUsage` and `@RavenwoodKeepWholeClass` annotations the host
  lacks.

`stubs-low/` and `stubs-high/` (§13.4) hold the low and the high end of every
device range (§11.1) the set's DEX calls, and nothing else: the opaque set's
`android/view/ViewConfiguration.java` (`getTouchSlop()` 0 and 255,
`getDoubleTapTimeout()` 1 and 65535) and `android/os/SystemClock.java`
(`uptimeMillis()` 1 and `Long.MAX_VALUE`, a constant, so that values that
depend on the clock are deterministic there). They are layered over `stubs/`:
`DeobfSet::compile` compiles each into its own directory with `stubs/` on the
class path, and `DeobfCompiled::stubs` gives a loader the range set first and
`stubs/` after it, so the range classes override `stubs/`'s and the other
stubs stay. The build never compiles them. `dexrs-deobf`'s `tests/stubs.rs`
checks every member against the stage's table
(`dexrs_deobf::jdk::ranges::RANGES`): each is a row returning its end, the
two sets define the same members, every row a fixture's DEX calls is
defined, the AOSP stubs' constants lie in their ranges, and the compiled
members return their ends when run; it then runs the `device-ranges` mode's
oracle against both sets (§13.4).

The original values on the host (JDK 25, `-Dfile.encoding=UTF-8`): `ov.Use`
`hashMod` -75, `overflow` 1, `shift33` 2, `negMin` `Integer.MIN_VALUE`,
`longMix` 1220265334, `sw1` `get`, `sw7` `jg`, `swDefault` `none`, `sparse`
`five-k/minus-three/other`, `longLoop` `ababa`, `tableViaCall` 2,
`builderLinear` `ab1`, `builderTwice` `ab2`, `emoji` `😀C`, `rot` `hello`,
`trimmed` `padded`, `seededRandom` 130, `sha256Head` `ba78`,
`charSequenceLen` 5, `regexOk` true, `regexBomb` false, `upper` `TITLE` (`TİTLE`
under `tr_TR`), `bytesRoundTrip` `café`, `appendChar` `a`; `op.Guarded` `use1`
`https:`, `use2` `decoded`, `use3` `android.os.Build`, `use4` `sbox-ok`,
`loopPool` `abcd`, `leakySingleton` `leak` (the last two are correct values
that no rule may fold); `pool.Use` `qemuProp` `ro.kernel.qemu`, `tag`
`goldfish`, `joined` `vbox86/goldfish`, `isEmulator` searches for
`Build.FINGERPRINT`; `obf.Use` `first` `generic scratch object fold`, `second`
`second key per call site`; `sf.fixture.Use` `param` and `viaImpl` `id`,
`action` `android.intent.action.VIEW`, `secret` `stringfog secret value`;
`crypto.fixture.Use.all` `DECRYPTED_BY_PLUGIN`, `android.intent.action.VIEW`,
`aes-cbc secret value`; trust: `gs.Use.port` 8443, `host` `cfg.local`,
`pb.Use.limit` 4096, `window` 512, `at.Use.retries` 1999, `mj.Screen.TITLE`
`Screen recorder`, `new Screen().hashCode()` 1080, `mj.Upload.TITLE` `Upload
endpoint`, `tp.Tamper.secret` 1234, `installed` 5678; forward:
`fw.Use.inlined("!")` `forwarded!`, `chained` `forwarded!`, `joined` `joined!`, `afterTouch`
`touched!`, `fw.Neg.synced` `synced!`, `stack` `stacked!`, `guarded`
`guarded!`, `uninit` `uninit!` (with `Neg.log` `Late;`); appkey:
`ak.Use.secret` `appended key secret`, `postXor` `post-xor secret`,
`ak.Pipe.again` `appended key secret`, `fromParam` of a short or null blob
`null`.

## manifest.tsv

One row per assertion of the plugin's six fixture tests (`OverhaulFixtureTest`,
`OpaqueFixtureTest`, `SeedPoolFoldTest`, `ScratchObjectFoldTest`,
`StringFogTest`, `CryptoDecryptorTest`), 92 assertions, plus a second row in
the mode `device-ranges` for each of the nine assertions on the `opaque` sites
that read a device range or a clock (the plugin always read ranges), plus four
rows that pin the read of the out-param slot at the negative sites `notOpaque`
(in both modes), `observedCounter` and `brokenParity`: 105 rows; the 20 rows
of the trust set (`trust-01` to `trust-20`), every reader in both modes; and
the rows of plugin run P5's sets, 14 of `forward` (`forward-01` to
`forward-14`: the positives, the option `inline-forwarders=false`, a negative
per condition) and 4 of `appkey` (`appkey-01` to `appkey-04`: each call in
the default mode and in the `appended-key-cipher` mode): 143 rows.
Tab-separated, `#` lines are comments, the first other line is the header, `-`
is an empty cell. The columns:

- `id`: `<set>-<nn>`.
- `set`, `class` (binary name), `method` (`*` for an assertion the plugin made
  on the whole class).
- `kind`: `folds-to` (the text appears once the stage has run: a folded value,
  a direct call), `keeps` (the text survives the stage) or `does-not-contain`.
- `text`: a literal, or `re:` and a pattern of the subset `DeobfPattern`
  implements (literals; `.`; `\w \W \d \D \s \S \b \B \n \t \r` and a backslash
  before punctuation; bracket classes; `( )`, `(?: )`, `|`; `* + ? {m,n}`; `^`
  and `$` at line boundaries). A row whose text names a local or a parameter
  accepts its debug-info name and the printer's type-derived one.
- `helper`: `yes` when the row needs the JVM helper; required only with a JDK.
- `r8-folded`: `no`, or `yes:<invoke>` when R8 removed that invoke from the
  site on its own, so that the row tests nothing in the R8 variant. The
  manifest test checks it: the d8 debug variant's method makes that invoke and
  the R8 variant's does not; for a `no` row, the R8 variant's method still does
  more than load constants and return. The d8 release variant has no column:
  the test lists the four sites d8 `--release` pre-folds on its own
  (`builderLinear`, `unbox`, `unboxBool`, `requireStatement`, with the invokes
  it removes and adds), requires every row on one of them to say so in its
  reason, and fails when d8 `--release` changes the invokes of any other
  row's method.
- `facts`: the `docs/DEOBF.md` §3.6 rows the fold rests on (`P2` for a fold
  that evaluates a §3.2 entry, `P3` the default charset, `P4` charset names,
  `P9` the regex subset, `P10` algorithm-only cipher names, `P11`, `P12`,
  `P16` and `P17` the reflection rows, `P18` the Unsafe and updater
  narrowing). A row resting on an unconfirmed §3.6 row stays required and
  fails until the row is confirmed (§13.2).
- `stage`: the first ROADMAP plugin stage that must satisfy the row, then the
  DEOBF sections it uses (`P5 §10.6 §5.1`). Stage 4b is written as the plugin
  run that builds the row's features (`docs/ROADMAP.md`, "4b is built in two
  plugin runs"): `P4` (reflection §8.1 and §8.2, the narrowings of §4.3 and §4.4
  and `trust-statics`, §4.6's in-`<clinit>` reads, §6.2's plain-value rule, the
  evaluator's helper calls §3.4) or `P5` (§4.8, §9, §10.1, §10.2's
  non-reflective part, §10.3, §10.6, §11 and §13.4's stub sets); a `P5` row
  names at least one of P5's sections, which the tests list as what it waits
  for, and a `P4` row none. For `folds-to` rows that is the
  first stage whose scope holds every feature the fold uses; for `keeps` and
  `does-not-contain` rows, the first stage at which the row must hold, with the
  rules that make it hold, some of which belong to a later stage that must keep
  it (`3 §4.6 §4.8`: the counter is mutable at stage 3 and not parity-only at
  4b). `3 -` marks a row that dexrs's printer satisfies without the stage.
- `mode`: `default` (the plugin enabled with its defaults), `device-ranges`
  (§11.1), `appended-key-cipher` (§11.2), `disabled` (the plugin not enabled:
  the plugin test that set `string-decrypt.enabled=false`), or
  `<option>=<value>` (the plugin test that set `fold-helper-calls=false`, the
  trust set's `trust-statics=false`, and the forward set's
  `inline-forwarders=false`).
- `source`: the plugin's assertion, `<Test>.java:<line>`; for the sets written
  for dexrs (`trust`, `forward`, `appkey`), the fixture's site,
  `<set>/<file>:<line>`.
- `plugin`, `reason`: for a row that differs from the plugin's expectation, the
  plugin's assertion and why (`docs/DEOBF.md` §13.2); a note otherwise.

Matching (`DeobfManifestRow::holds`): the method's text is cut as the plugin's
tests cut it (from the line at the member indentation that holds
` <name>(` and opens a body to the next line that is exactly `    }`), comment
lines (first non-blank characters `//`, `/*` or `*`) are dropped, and the text
is searched for.

The rows that change the plugin's expectations: `upper` keeps
`"title".toUpperCase()` (§3.5); `use1`, `use3` and `escapingSlot` keep the read
of the out-param slot with the default options and fold in `device-ranges`;
`use1`'s ` a(` and `new Object[1]` are kept (the decoder updates `$10` and
`$11`, §7.2, §10.1); `pool.Use.joined` folds to `"vbox86/goldfish"`;
`crypto.fixture.Use` keeps `Dec.b(` (it reads `java.util.Base64`, API 26, above
`min-sdk` 21, so §7.1 (b) keeps the call while its value folds); the negative
sites `notOpaque`, `observedCounter` and `brokenParity` get a row that keeps
the read of the out-param slot (`return (String) o[0];`), since their plugin
assertions name only the decoder call and its arguments, which dexrs keeps for
the decoder's stores even after a fold (§7.2, §10.1); `viaFinal` with
`fold-helper-calls=false` keeps `return f.code();`, not only `.code()`, which
the folded form keeps as a statement (§5.3); `negMin`,
`emoji` and `bytesRoundTrip` require the folded `return`, since the argument or
receiver already prints the plugin's text; `escapingSlot`'s pattern requires the
store `box[0] = slot`; `builderAsArg` names the inner builder, since dexrs
prints the outer one as `"tag:" + inner`; `unbox` and `unboxBool` accept either
parameter name and d8 `--release`'s null-check form; `requireStatement` is a
line holding only `"x";`; StringFog's two whole-class `"id"` assertions name
`param` and `viaImpl`; the `disabled` row on the summary comment is enforced by
the neutrality check of §13.2, since matching ignores comments.

No row's expectation replaces a plain value (§6.2: a bare static or instance
`String` field read, a constant, or a phi of them): every `folds-to` row's
value is computed (a call, arithmetic over a table element, a builder), checked
when run P4 marked the rows. Rows on text a tidy pass reprints (`docs/DECOMPILE.md`
§8.1: hex literals, boolean and negation rewrites, constant locals) are written
against the folded value or the call, not the printed operands: the trust set's
rows name the table read (`Settings.K`) or the absence of `^`, never a mask.
