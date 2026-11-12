# Deobfuscation fixtures

The fixture sets of `docs/DEOBF.md` §13.1: the Java sources of the
jadx-string-decrypt plugin's test samples
(`/opt/github/jadx/jadx-plugins/jadx-string-decrypt/src/test/resources/test-samples`),
copied unchanged with their package names, and the manifest of the plugin's
fixture tests. `dexrs-testkit` lists them (`deobf_sets`, `deobf_manifest`) and
drives the oracles over them (`deobf_probe`, `deobf_exec`).

| set | plugin sample | classes | stubs |
|---|---|---|---|
| `overhaul` | `overhaul-src/ov` | `ov.Base`, `FinalBase`, `Mix`, `Refl`, `Sub`, `Tables`, `Use`, `Xor` | none |
| `opaque` | `opaque-src/op` | `op.Guarded`, `Leaky`, `Sbox` | the plugin's `opaque-src/stubs/android/**` |
| `seedpool` | `seed-pool-src/pool` | `pool.Fog`, `Use` | none |
| `scratch` | `scratch-object-src/obf` | `obf.Api`, `Codec`, `HexSink`, `Unfog`, `Use` | none |
| `stringfog` | `stringfog-src` | `com.github.megatronking.stringfog.IStringFog`, `.xor.StringFogImpl`, `com.yausername.youtubedl_android.StringFog`, `sf.fixture.Use` | none |
| `crypto` | `crypto-decryptor-src/crypto` | `crypto.fixture.Dec`, `Use` | an AOSP port of `android.util.Base64` |

The samples' `Gen.java` files (host programs that print the expected values or
generate the pool) and `README.md` files are not copied: they are not part of
the samples' DEX files.

## Build

`scripts/build-fixtures.sh` (`ONLY=deobf` or `ONLY=deobf/<set>`) compiles each
set with the fixture command (`javac -g -parameters --release 17 -encoding
UTF-8 -Xlint:none`; the plugin used `--release 11`, which changes no shape the
samples rely on), its `stubs/` first and on the class path, and dexes the
classes, never the stubs, three ways at `--min-api 21`, as the samples'
READMEs say: `fixtures/dex/deobf-<set>.dex` (d8 `--debug`),
`deobf-<set>.release.dex` (d8 `--release`) and `deobf-<set>.r8.dex` (R8 with
`fixtures/src/java/r8-default.cfg`, keep everything), with the reference files
of every other set. The DEX files name the real framework classes, which d8 and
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
(see `r8-folded`).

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

`stubs-low/` and `stubs-high/` (§13.4, the ends of every modelled device range)
belong to the assumption-mode checks of stage 4b; the build never compiles
them, and `DeobfSet::compile` compiles them into their own directories when a
set has them.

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
`aes-cbc secret value`.

## manifest.tsv

One row per assertion of the plugin's six fixture tests (`OverhaulFixtureTest`,
`OpaqueFixtureTest`, `SeedPoolFoldTest`, `ScratchObjectFoldTest`,
`StringFogTest`, `CryptoDecryptorTest`), 92 assertions, plus a second row in
the mode `device-ranges` for each of the nine assertions on the `opaque` sites
that read a device range or a clock (the plugin always read ranges), plus four
rows that pin the read of the out-param slot at the negative sites `notOpaque`
(in both modes), `observedCounter` and `brokenParity`: 105 rows.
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
  `P16` and `P17` the reflection rows).
- `stage`: the first ROADMAP plugin stage that must satisfy the row, then the
  DEOBF sections it uses (`4b §10.6 §5.1`). For `folds-to` rows that is the
  first stage whose scope holds every feature the fold uses; for `keeps` and
  `does-not-contain` rows, the first stage at which the row must hold, with the
  rules that make it hold, some of which belong to a later stage that must keep
  it (`3 §4.6 §4.8`: the counter is mutable at stage 3 and not parity-only at
  4b). `3 -` marks a row that dexrs's printer satisfies without the stage.
- `mode`: `default` (the plugin enabled with its defaults), `device-ranges`
  (§11.1), `appended-key-cipher` (§11.2), `disabled` (the plugin not enabled:
  the plugin test that set `string-decrypt.enabled=false`), or
  `<option>=<value>` (the plugin test that set `fold-helper-calls=false`).
- `source`: the plugin's assertion, `<Test>.java:<line>`.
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
