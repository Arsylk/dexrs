# jdkhelper

The JVM helper of the `string-decrypt` plugin (`docs/DEOBF.md` §3.4): a few Java files over
`java.base` only that evaluate whitelisted JDK members on constant values, for the members whose
home is not Rust (`docs/DEOBF.md` §3.2): `Cipher`, `Mac` and the digests other than SHA-2,
`BigInteger` and `BigDecimal`, `StrictMath`, the Unicode-table methods of `Character` and
`String`, the regex methods of `String`, and the constant `Locale`s and `RoundingMode`s they
take. One persistent process per run; no state survives from one request to the next.

```
tools/jdkhelper/build.sh [<dir>]                      javac --release 17 -Xlint:all -Werror
java -cp build/classes jdkhelper.Main serve           the frame loop (standard input and output)
java -cp build/classes jdkhelper.Main version         the hello object
java -cp build/classes jdkhelper.Main self-test       every check as JSON; status 1 when one fails
java -cp build/classes jdkhelper.Main whitelist       the table, its API levels, refusals, sources
```

The `dexrs` binary embeds these sources and compiles them, with the flags of `build.sh`, into
`$XDG_CACHE_HOME/dexrs/jdkhelper/<digest>/` (`crates/dexrs/src/jdkhelper`); `dexrs-testkit`
builds them with `build.sh` into `build/rust-<hash>`. A usage error exits with status 2.

## Protocol

A frame is a 4-byte big-endian byte count and that many bytes of UTF-8 JSON, at most 256 MiB;
the helper writes plain ASCII (every unit outside printable ASCII as `\uXXXX`, so lone
surrogates cross unchanged). Every client frame has an `id` and an `op`; the reply repeats the
`id`.

| request | reply |
|---|---|
| `{"id": n, "op": "hello"}` | `{"id": n, "helper": "dexrs-jdkhelper", "version": "1", "protocol": 1, "vendor": <java.vendor>, "jdk": <java.version>, "unicode": <the JDK's Unicode version or null>}` |
| `{"id": n, "op": "self-test"}` | `{"id": n, "passed": <count>, "failed": [<text>, ..]}` (the quick checks) |
| `{"id": n, "op": "call", "api": {"min": m, "max": M}, "class": .., "name": .., "descriptor": .., "receiver": <value> \| null, "args": [<value>, ..]}` | `{"id": n, "reply": "value", "value": <value>}`, `{"id": n, "reply": "void"}`, `{"id": n, "reply": "refused", "reason": ..}` or `{"id": n, "reply": "threw", "class": <descriptor>}` |

Values are the value form of `docs/PLUGINS.md` §4.4 (`dexrs_plugin::WireValue`), decoded as
strictly as the Rust side decodes them. A JDK object crosses as its recipe: the steps that build
it, each a whitelisted build step under the same guards as a call (`Cipher.getInstance` then
`init`; `SecretKeySpec.<init>`; a `BigInteger` from its two's-complement bytes). A result object
is answered with its canonical recipe (`BigInteger` as `<init>([B)V`, `BigDecimal` as
`<init>(Ljava/math/BigInteger;I)V`, a factory's result as the factory call). `api` is the
run's range from `string-decrypt.min-sdk` to the class set's level; the rules that depend on
the API level read it. A frame that is not JSON, or has no `id`, is answered with
`{"id": null, "error": ..}`; a count over the limit or a frame cut short ends the process with
status 3. A frame with more than 2^24 JSON values or 2^20 objects and arrays is refused while it
is read (`Json.MAX_VALUES`, `MAX_CONTAINERS`), with the id the frame starts with, so that no
frame runs the heap out. A `VirtualMachineError` ends the process with status 70 (an
infrastructure failure for the client, never a reply). The heap is fixed by the client
(`-Xmx2g`), so no reply depends on the machine: the client removes `JAVA_TOOL_OPTIONS`,
`JDK_JAVA_OPTIONS` and `_JAVA_OPTIONS` from the helper's environment and passes
`-XX:+DisplayVMOutputToStderr -Xlog:disable -Xlog:all=warning:stderr`, so the JVM's own messages
(the out-of-memory notice among them) go to standard error, never into the frame stream.

The client applies the helper's caps before it sends a request: more than 4096 recipe steps, a
value of more than 2^22 elements, more than 2^23 elements or 2^18 values in all are refused
without the helper (`MAX_RECIPE_STEPS`, `MAX_VALUE_ELEMENTS`, `MAX_REQUEST_ELEMENTS`,
`MAX_REQUEST_VALUES` in `crates/dexrs/src/jdkhelper`), since the helper reads a frame whole
before its own caps apply; a request within them makes a frame inside the reader's budget.

## The whitelist

`Whitelist.java` holds one row per member (family, call or build step, class, name, descriptor,
the API level that added it per the SDK's `api-versions.xml`, checked by
`gen/check_since.py`) and the sources each family was checked against; `REFUSED` names the
plugin's members the helper refuses, with the reason. Only public members of public classes
resolve, `Class.forName` sees the table's classes only, and nothing calls `setAccessible`.

| family | folds | refuses |
|---|---|---|
| `Cipher` | `getInstance`, `init` in `DECRYPT_MODE` or `UNWRAP_MODE` with a `SecretKeySpec` of the cipher's algorithm and size and the mode's parameters, `doFinal`; a transformation `algorithm/mode/padding` in Android's table (`Cipher.java` documentation, API 37 sources) at every level of the range, run by SunJCE | an algorithm-only name other than `AES`, `DES` and `DESede` (which fold as `/ECB/PKCS5Padding` from API 14, §3.6 P10), CTS, GCM-SIV, ChaCha20, RSA, encryption modes, a GCM nonce other than 12 bytes |
| `Mac`, `MessageDigest` | HmacMD5, HmacSHA1, HmacSHA224 (API 1-8, 22+), HmacSHA256/384/512; MD5 and SHA-1 (SHA-2 is Rust's) | other algorithms |
| `BigInteger` | exact operations; parsing of ASCII digits of the radix | `hashCode` (P14), `doubleValue`, `floatValue`, the probable-prime members |
| `BigDecimal` | exact operations without a `MathContext` | `hashCode` (P14), `valueOf(double)`, `<init>(double)`, `doubleValue`, `floatValue`, `stripTrailingZeros` of zero, every `MathContext` member |
| `StrictMath` | the 18 transcendental methods, from API 14 | `atan2` of a NaN when the range holds API 23; `java.lang.Math`'s transcendentals (P15 on its fallback) |
| `Character` | the table methods outside the Unicode lists, from API 14 | `isUpperCase`, `isLowerCase`, `getNumericValue` (ART reads other properties) |
| `String` | `toUpperCase(Locale)`, `toLowerCase(Locale)` (language other than tr, az, lt, el; no surrogate, no listed code point, no U+0130 or U+03A3 when lowercasing), `strip*`, `isBlank`, and the regex methods in the subset of `Regex.java` | the no-argument case conversions, `equalsIgnoreCase`, `compareToIgnoreCase` |

The appended-key decryptor of `docs/DEOBF.md` §11.2 (an opt-in assumption mode) needs no member
of its own: `dexrs-deobf` (`jdk::appended`) sends `Cipher.doFinal([B)[B` on the recipe
`Cipher.getInstance(<cipher>)`, `init(DECRYPT_MODE, new SecretKeySpec(<the blob's last
key-tail-len bytes>, <the cipher's algorithm>))`, with the bytes before the key, under the rules
of the `Cipher` row above; the `dexrs` binary probes `Cipher.getInstance(<cipher>)` once at the
start of a run with the mode on and reports a refusal on standard error. The self-test decrypts
one such blob.

Caps (`docs/DEOBF.md` §3.3): strings, arrays and results of at most 2^22 elements; `BigInteger`
operands of at most 2^16 bits (results 2^17), `modPow` over at most 8192 bits, `BigDecimal`
scales of at most 20,000; at most 4096 recipe steps per request; regex patterns of 8192
characters, 1024 engine nodes and 16 nested groups, inputs of 65,536 characters, 2,000,000
reads per call, and the static stack bounds of `Regex.java`: (input length + 2) × nodes at most
2^20 (OpenJDK's recursion, on the serve thread's 512 MiB stack) and (input length + 2) ×
(quantifiers + alternatives + 1) × (2 + 3 × capture groups + 2 × quantifiers) at most 2^20
slots (ICU's backtrack stack, whose default limit is 2,000,000). A quantifier applies only to
an atom that cannot match the empty string, and at most one alternative of an alternation can
match it, so every loop iteration reads the input and the read budget bounds the work; `[:` is
not a class (ICU reads a POSIX class there). The self-test runs the deepest pattern the bounds
accept on the serve thread.

## Unicode

`UcdData.java` is generated by `gen/ucd_lists.py` from the Unicode Character Database 6.0.0 to
18.0.0 (`UnicodeData.txt`, `SpecialCasing.txt`, `PropList.txt`, `DerivedCoreProperties.txt` of
each version, https://www.unicode.org/Public/<version>/ucd/) and libcore's `CaseMapper.java`:

```
python3 -I -B tools/jdkhelper/gen/ucd_lists.py <ucd-dir> <CaseMapper.java> tools/jdkhelper/src/jdkhelper/UcdData.java
```

It lists the code points unassigned in 6.0 and, per property a table method reads (general
category, bidi class, decimal digit value, the simple case mappings, Alphabetic, the full
uppercase expansions), those whose value changed between two consecutive versions. `Unicode.java`
holds the ICU and Unicode version of every API level (from `external/icu4c` and `external/icu`
at the release tags) and which lists each method refuses.

## Verification tools

- `gen/check_since.py <Whitelist.java> <api-versions.xml>`: the rows' API levels.
- `gen/fdlibm_check.sh <external/fdlibm> <API 23 StrictMath.java> [N]`: Android's fdlibm, built
  as Android builds it, and API 23's Java translations against the JDK's `StrictMath`.
- `gen/icu_regex_check.sh [cases] [seed] [work dir]`: the regex subset and bounds against
  ICU4C (`gen/icu/icu_regex.c`, uregex called as libcore's `PatternNative` and `MatcherNative`
  call it) on random patterns and inputs `Regex.java` accepts, and on the deepest patterns its
  stack bounds accept (`gen/icu/RegexDiff.java`); needs a C compiler and ICU4C's development
  files. `crates/dexrs/tests/jdkhelper.rs` runs it with 20,000 cases.
