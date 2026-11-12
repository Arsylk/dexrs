# Trust rules for static facts: measurements (2026-11-12)

Measured with an instrumented build of d7ddcca (env switches in a scratch copy, not committed):
`writes` = unresolved reflective/Unsafe/VarHandle/updater writes poison statics (DEOBF §4.3);
`lookups` = unresolved reflective field lookups make every static array mutable (§4.4);
`callback` = an unmodelled framework call during `<clinit>` may run any overriding program
method, so `during(D)` covers everything (§4.2) and §4.6 rule 2 refuses the reads.
All runs: `--plugins string-decrypt -P string-decrypt.min-sdk=21`, no JVM helper.

## Samples where the rules decide the result

- com.mistral.jon (jadx-plugins/jadx-string-decrypt/comparison/comparison.zip, the plugin's
  flagship benchmark). Key tables are `private static long[] a` (NON-final), filled with
  constants in `<clinit>`; every class's `<clinit>` calls the AES decryptor `z.bdh.a([B)`,
  which calls `Cipher.init` (the callback rule). Package com/mistral/jon:
  strict 57,994 `^` / 72,292 lines; final-only (all three relaxed) unchanged;
  writes+lookups 50,451 / 64,732; all three 2,224 / 12,569 (upper bound: the switch removed
  callback edges wholesale, also widening init-purity). Remaining: 9,607 clinit-order
  refusals, 143 helper-absent (AES needs the evaluator's helper calls). Plugin: 5 `^`.
- CrackMe_OLLVM (~/Downloads, = ~/Workspace/com.xihan.crackme): StringFog-style
  `d.d.a.b.a(base64)` with 13 `static final` key arrays; even reflective field names are
  encrypted. Blocked by gson's `Field.set` on `getDeclaredFields()` of an unknown class
  (writes) and the same lookups. writes+lookups: 2,527 new decrypted string literals,
  helper-call folds 18 -> 3,975. Callback rule irrelevant here. No sound narrowing helps
  (gson's target is genuinely unknown).

## Samples where the rules do not matter

- AliCrackme_1 (k2015.a1.Check, DEOBF §13.4): needs §8 reflection + BigInteger via helper.
- Gemalto SDK (jadx/samples/heavy-obfuscate*.dex): strict already folds 8,720 constants;
  relaxed +14%; the gap is §10.1 out-param decoders (549 `.intern()` sites) and helper calls.
- AliCrackme_2/3/5, OLLVM natives: logic is native.
- hink, mobywatel, 15 Workspace apps (coinbase, mbank, microG, malware droppers), 10 packer
  samples: relaxing adds almost no decrypted strings (WorkManager `WM-` tags, SDK version
  strings) and thousands of bare-constant folds (resource IDs -> integers, TAG fields ->
  literals, opaque blobs) that hurt readability.

## Prevalence (facts probe, strict vs writes+lookups relaxed)

- ~/packer-samples (1,809 probed): strict keeps any static array in 20; 1,694 poisoned;
  relaxed 1,598 with arrays (1,145 with non-final ones).
- ~/Workspace + crackmes (246 probed): strict arrays in 5; 109 poisoned; relaxed 109.
- mobywatel's 511 unresolved writes: protobuf-lite Unsafe, Atomic*FieldUpdater
  (kotlinx/guava/androidx), gson/Dynamite/androidx `Field.set`.

## Cost

CPU (user+sys) strict vs relaxed export: mobywatel 230-247 s vs 227-240 s; mistral 19 s vs
13 s (fewer expressions downstream); OLLVM 8.5 vs 8.2 s; Gemalto 37 vs 38-39 s; plan+facts
equal within noise. The plugin itself costs +20-50% over no plugin.

## Platform checks

- libcore sun.misc.Unsafe.objectFieldOffset rejects static fields (android-4.4 libart and
  libdvm, android-10, android-16 ojluni); sun.misc.Unsafe has no static-field offset API;
  jdk.internal.misc.Unsafe (android-16) has @hide staticFieldOffset/staticFieldBase.
- ART java_lang_reflect_Field.cc (android-16): Field.set checks finality only when the field
  is not accessible (records excepted), so setAccessible(true) lets a static final be written.

## Decision inputs for P4

1. One named default-on assumption covering writes, lookups and init-time callbacks, listed
   in report.json beside the native-code one; option to run strict.
2. Sound narrowings regardless: Unsafe/updater writes reach instance fields only (new §3.6
   row, unless jdk.internal.misc.Unsafe static-offset members are referenced); Field.set and
   lookups narrowed by constant name and const-class; Field values held in statics tracked.
3. Readability: a bare read of a static whose value is a plain constant is not replaced; it
   folds only where it feeds an evaluated computation (deliberate deviation from the plugin).
4. The evaluator's JVM-helper calls move into P4; com.mistral.jon becomes a gate row
   (package `^` count with the helper, threshold from the plugin's 5).

All four were decided by the owner on 2026-11-12 and written into `docs/DEOBF.md` and `docs/ROADMAP.md`.
