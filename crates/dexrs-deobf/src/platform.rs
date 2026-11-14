//! The platform facts of `docs/DEOBF.md` §3.6 that stage 3 and stage 4b (plugin run P4) rely
//! on, as confirmed against the sources each row names, with the API level from which each
//! holds; below that level, and for a row not confirmed, the rule takes the row's fallback.
//!
//! [`ROWS`] records each row: the files read with their AOSP tags and the finding. Tags are
//! AOSP release tags of `platform/libcore`, `platform/dalvik`, `platform/art` and
//! `platform/frameworks/base`; "API 37" is the SDK sources package `sources;android-37.0`
//! (`source-37.0_r02.zip`, sha1 `759b8d2e...`). The constants below are what the
//! evaluator reads.

/// One row of §3.6 as this stage confirmed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlatformRow {
    /// The row: `P1`, `P2`, ...
    pub id: &'static str,
    /// The stage that relies on the row, from §3.6's last column.
    pub stage: &'static str,
    /// Whether the fact was confirmed (from [`from_api`](Self::from_api) on).
    pub confirmed: bool,
    /// The lowest API level from which the fact is confirmed; the rule takes the fallback
    /// below it.
    pub from_api: u16,
    /// The files read, with their tags.
    pub sources: &'static [&'static str],
    /// The finding, and what the rule does where the row does not hold.
    pub note: &'static str,
}

/// The lowest API level from which `getBytes()` and `String(byte[])` fold as UTF-8 (P3).
pub const DEFAULT_CHARSET_FROM: u32 = 9;

/// The lowest API level from which `String.split` with one literal character folds in Rust
/// (P9, `split` part).
pub const SPLIT_FROM: u32 = 9;

/// The lowest API level from which a no-argument case conversion of an ASCII string with
/// no `I` or `i` folds (P6).
pub const DEFAULT_LOCALE_CASE_FROM: u32 = 4;

/// The lowest API level from which `StringBuilder.reverse` of a text with surrogates folds
/// (P2: Harmony's `reverse0` treats unpaired surrogates its own way).
pub const REVERSE_SURROGATES_FROM: u32 = 24;

/// The lowest API level from which `parseInt` and friends accept a leading `+` (P2: read
/// accepting at android-6.0.1_r1, rejecting at android-4.4.4_r1).
pub const PARSE_PLUS_FROM: u32 = 23;

/// The lowest API level from which `Integer.decode` and friends fold (P2: compared at
/// android-6.0.1_r1 and from android-7.0.0_r1).
pub const DECODE_FROM: u32 = 23;

/// The lowest API level from which `Float.parseFloat` and `Double.parseDouble` fold (P2:
/// below API 24 libcore parses through Harmony's native `StringToReal`, not compared).
pub const PARSE_FLOAT_FROM: u32 = 24;

/// The API level from which `Math.round` is JDK 7's definition (P1).
pub const ROUND_FROM: u32 = 24;

/// Whether P1 is confirmed: below API 24 `Math.round` is `(long) floor(x + 0.5)` (read from
/// android-1.6_r1, API 4, to android-6.0.1_r1); the inputs where that differs are refused.
pub const P1_CONFIRMED: bool = true;

/// The lowest API level of P1's confirmation; below it every `round` is refused.
pub const P1_FROM: u32 = 4;

/// The lowest API level from which `String.indexOf`/`lastIndexOf` of a supplementary code
/// point, and `String.replace` with an empty target, fold (android-1.6_r1 compares code
/// units and loops without end respectively).
pub const STRING_SUPPLEMENTARY_FROM: u32 = 9;

/// The lowest API level from which the `UTF-16` charset with its byte-order mark folds.
pub const UTF16_BOM_FROM: u32 = 24;

/// The lowest API level from which `Short.compare`, `Byte.compare` and their `compareTo`
/// return the difference `x - y` (libcore `ojluni` at android-7.0.0_r1); below it Harmony's
/// `luni` returns -1, 0 or 1 (android-4.4.4_r1), so only those differences fold there.
pub const SHORT_BYTE_COMPARE_FROM: u32 = 24;

/// The lowest API level from which `Short.valueOf` and `Long.valueOf` return cached boxes
/// for −128 to 127 (P7, for §6.4).
pub const SHORT_LONG_CACHE_FROM: u32 = 4;

/// Whether `valueOf` of `kind` returns a cached (shared) box for `value` on every release
/// from `min_sdk` on (§6.4): `Boolean` and `Byte` always; `Character` for 0 to 127;
/// `Integer` for −128 to 127; `Short` and `Long` for −128 to 127 from
/// [`SHORT_LONG_CACHE_FROM`]. A `Float` or `Double` box is never cached.
#[must_use]
pub fn box_cached(kind: crate::value::BoxKind, value: i64, min_sdk: u32) -> bool {
    use crate::value::BoxKind;
    match kind {
        BoxKind::Boolean | BoxKind::Byte => true,
        BoxKind::Char => (0..=127).contains(&value),
        BoxKind::Int => (-128..=127).contains(&value),
        BoxKind::Short | BoxKind::Long => {
            min_sdk >= SHORT_LONG_CACHE_FROM && (-128..=127).contains(&value)
        }
        BoxKind::Float | BoxKind::Double => false,
    }
}

/// Whether a constant `Locale` with language `lang` maps ASCII letters by the default
/// rules (§3.5): every locale the evaluator models (`ROOT`, `ENGLISH`, `US`, `UK`,
/// `CANADA`) does; only `tr` and `az` change an ASCII letter (P6).
#[must_use]
pub fn ascii_case_locale(lang: &str) -> bool {
    !matches!(lang, "tr" | "az")
}

/// The charset an alias denotes on every release from `min_sdk` on (P4). The aliases come
/// from ICU's alias table (`external/icu`), which was not read: only the canonical names
/// fold (P4's fallback), so this is always `None`.
#[must_use]
pub fn charset_alias(_upper: &str, _min_sdk: u32) -> Option<crate::value::CharsetKind> {
    None
}

/// Whether §3.6 P18 was confirmed (from [`P18_FROM`] on): `sun.misc.Unsafe` yields no static
/// field's offset or base and its `objectFieldOffset` throws for a static field;
/// `Atomic*FieldUpdater.newUpdater` accepts only a `volatile` instance field of its kind; a
/// `VarHandle` of a `final` field supports no write access mode. Where it does not hold
/// ([`p18_holds`]), the facts take its fallback: such a write may write every field of the
/// classes its object operand may denote, static and `final` ones included (§4.3).
pub const P18_CONFIRMED: bool = true;

/// The lowest API level from which P18 is confirmed (the `ROWS` entry says what was read).
pub const P18_FROM: u32 = 4;

/// Whether P18 holds on every release from `min_sdk` on.
#[must_use]
pub const fn p18_holds(min_sdk: u32) -> bool {
    P18_CONFIRMED && min_sdk >= P18_FROM
}

/// The §3.6 rows stage 3 (P1 to P7, P9, P13, P14) and stage 4b's plugin run P4 (P11, P12,
/// P16, P17, P18) confirmed or left on their fallbacks. A row holds from `min-sdk`
/// [`from_api`](PlatformRow::from_api) on when it is `confirmed`; the evaluator and the stage
/// look rows up by id.
pub static ROWS: &[PlatformRow] = &[
    PlatformRow {
        id: "P1",
        stage: "3",
        confirmed: true,
        from_api: 4,
        sources: &[
            "dalvik libcore/luni/src/main/java/java/lang/Math.java @ android-1.6_r1, android-2.2_r1",
            "libcore luni/src/main/java/java/lang/Math.java @ android-2.3_r1, android-4.0.1_r1, android-4.4.4_r1, android-6.0.1_r1",
            "libcore ojluni/src/main/java/java/lang/Math.java @ android-7.0.0_r1; java/lang/Math.java @ API 37",
        ],
        note: "Below API 24 round(double) is `if (d != d) return 0L; return (long) floor(d + 0.5d);` and round(float) the same with 0.5f at every tag read; from android-7.0.0_r1 on it is JDK 8's bit-exact floor(a + 1/2). Below API 24 the inputs where the two differ (0.49999999999999994, odd magnitudes from 2^52 on, and their float counterparts) are refused; below API 4 (no tag read) every round is refused.",
    },
    PlatformRow {
        id: "P2",
        stage: "3 (Rust entries)",
        confirmed: true,
        from_api: 4,
        sources: &[
            "see jdk::CITATIONS: every Rust group cites the files and tags it was compared at",
        ],
        note: "Each Rust group of the JDK table was compared at the Harmony tags (android-1.6_r1 to android-6.0.1_r1) and the OpenJDK-derived ones (android-7.0.0_r1, API 37); a group confirms from the lowest API level read, and the inputs found to differ are refused below the level where they agree (CITATIONS notes and the platform constants).",
    },
    PlatformRow {
        id: "P3",
        stage: "3",
        confirmed: true,
        from_api: 9,
        sources: &[
            "dalvik vm/Properties.c @ android-1.6_r1, android-2.2_r1, android-2.3_r1 (file.encoding = UTF-8)",
            "libcore luni/src/main/java/java/nio/charset/Charset.java @ android-2.3_r1, android-4.4.4_r1, android-6.0.1_r1 (DEFAULT_CHARSET computed once from file.encoding, default UTF-8)",
            "dalvik libcore/nio_char/src/main/java/java/nio/charset/Charset.java @ android-1.6_r1 (defaultCharset() re-reads file.encoding on every call)",
            "libcore luni/src/main/java/java/lang/System.java @ android-4.4.4_r1, android-6.0.1_r1 (file.encoding = UTF-8)",
            "libcore libart/src/main/java/java/lang/AndroidHardcodedSystemProperties.java @ android-7.0.0_r1; java/lang/AndroidHardcodedSystemProperties.java @ API 37 (file.encoding = UTF-8, not overridable)",
        ],
        note: "UTF-8 at every tag read. Below API 9 Charset.defaultCharset() re-reads the file.encoding property on every call, which the app can change with System.setProperty, so getBytes() and String(byte[]) are refused below API 9.",
    },
    PlatformRow {
        id: "P4",
        stage: "3",
        confirmed: false,
        from_api: 0,
        sources: &[
            "libcore luni/src/main/java/java/nio/charset/Charset.java @ android-2.3_r1, android-4.4.4_r1, android-6.0.1_r1 (forName: cache, then NativeConverter.charsetForName, ICU)",
            "libcore ojluni/src/main/java/java/nio/charset/Charset.java @ android-7.0.0_r1; java/nio/charset/Charset.java @ API 37",
        ],
        note: "Not confirmed: the aliases come from ICU's alias table (external/icu), which was not read. Fallback: only the six canonical names (any ASCII case, which ICU's lookup and the JDK's both accept) fold; every alias is refused.",
    },
    PlatformRow {
        id: "P5",
        stage: "3",
        confirmed: true,
        from_api: 1,
        sources: &[
            "source.android.com/docs/core/runtime/dalvik-bytecode (binop and unop descriptions: IEEE 754 rules, round-to-nearest, gradual underflow)",
        ],
        note: "The Dalvik bytecode specification defines float and double arithmetic by IEEE 754 with round-to-nearest; conversions follow Java semantics. Floating arithmetic folds per operation width.",
    },
    PlatformRow {
        id: "P6",
        stage: "3 (Rust)",
        confirmed: true,
        from_api: 4,
        sources: &[
            "dalvik libcore/luni/src/main/java/java/lang/String.java @ android-1.6_r1 (toUpperCase/toLowerCase: Character.to*Case per char, only tr special for i)",
            "libcore luni/src/main/java/java/lang/CaseMapper.java @ android-2.3_r1, android-4.4.4_r1",
            "libcore libart/src/main/java/java/lang/CaseMapper.java @ android-6.0.1_r1, android-7.0.0_r1, android-9.0.0_r1; java/lang/CaseMapper.java @ API 37",
        ],
        note: "At every tag read, a locale other than tr, az and lt (and el for toUpperCase from 6.0, through the el-Upper transliterator) maps each char with Character.toUpperCase/toLowerCase; tr, az and lt go to ICU, whose tailorings (Unicode SpecialCasing.txt's conditional mappings for lt, tr and az) change no ASCII letter but I and i, and lt's only before combining marks. A no-argument conversion of an ASCII string without I or i folds from API 4.",
    },
    PlatformRow {
        id: "P7",
        stage: "3",
        confirmed: true,
        from_api: 4,
        sources: &[
            "dalvik libcore/luni/src/main/java/java/lang/{Short,Long}.java @ android-1.6_r1, android-2.2_r1",
            "libcore luni/src/main/java/java/lang/{Short,Long}.java @ android-2.3_r1, android-4.4.4_r1, android-6.0.1_r1",
        ],
        note: "valueOf returns a cached box for -128 to 127 at every tag read (valueOfCache at 1.6, SMALL_VALUES later); from API 24 the JDK specification requires it. platform::box_cached gives §6.4's cached ranges.",
    },
    PlatformRow {
        id: "P9",
        stage: "3 (split)",
        confirmed: true,
        from_api: 9,
        sources: &[
            "libcore luni/src/main/java/java/util/regex/Splitter.java @ android-2.3_r1, android-4.4.4_r1, android-6.0.1_r1 (fastSplit, METACHARACTERS \\?*+[](){}^$.|)",
            "libcore luni/src/main/java/java/lang/String.java @ android-2.3_r1; libdvm/.../String.java @ android-4.4.4_r1; libart/.../String.java @ android-6.0.1_r1 (split -> Splitter.fastSplit)",
            "libcore ojluni/src/main/java/java/lang/String.java @ android-7.0.0_r1; java/lang/String.java @ API 37 (OpenJDK fast path)",
        ],
        note: "For one character outside both metacharacter sets (OpenJDK's plus Harmony's ] and }), not a surrogate, or a backslash and one of Harmony's metacharacters, both fast paths split on the literal with the same limit and trailing-empty rules. Below API 9 (no tag read) split goes to the helper. Every part is a new string: the releases differ on whether a part is the receiver itself.",
    },
    PlatformRow {
        id: "P13",
        stage: "3",
        confirmed: true,
        from_api: 21,
        sources: &[
            "art runtime/native/java_lang_reflect_Field.cc @ android-4.4.4_r1, android-5.0.0_r1, android-7.0.0_r1, android-9.0.0_r1",
        ],
        note: "Refusal only. Field.set checks finality only when the field is not accessible (setAccessible(true) skips it) at the art tags read; Dalvik's vm/native/java_lang_reflect_Field.cpp was not fetched (rate-limited). §4.3 already counts final fields as writable, so nothing depends on it.",
    },
    PlatformRow {
        id: "P14",
        stage: "3",
        confirmed: true,
        from_api: 1,
        sources: &[
            "libcore luni/src/main/java/java/lang/RealToString.java @ android-4.4.4_r1, android-6.0.1_r1",
            "libcore ojluni/src/main/java/java/lang/Double.java @ android-7.0.0_r1 (FloatingDecimal)",
            "libcore luni/src/main/java/java/math/BigInteger.java, BigDecimal.java @ android-4.4.4_r1",
        ],
        note: "Refusal only. Harmony formats floats and doubles with its own RealToString, ojluni with FloatingDecimal (JDK 8, not JDK 19's Ryu-like algorithm), and libcore's BigInteger (4.4) wraps a native BigInt (OpenSSL's BIGNUM) with its own hashCode: Float/Double.toString, everything defined through them, and BigInteger/BigDecimal.hashCode are not folded.",
    },
    PlatformRow {
        id: "P11",
        stage: "4b",
        confirmed: true,
        from_api: 9,
        sources: &[
            "dalvik vm/oo/AccessCheck.c @ android-1.6_r1, android-2.3.7_r1; vm/oo/AccessCheck.cpp @ android-4.0.1_r1, android-4.4_r1 (checkAccess)",
            "dalvik vm/interp/Stack.c @ android-1.6_r1 (callPrep: dvmCheckMethodAccess unless noAccessCheck); vm/native/java_lang_reflect_Method.c @ android-1.6_r1, .cpp @ android-4.4_r1",
            "art runtime/reflection.cc @ android-5.0.0_r1, android-9.0.0_r1, android-16.0.0_r1 (VerifyAccess, InvokeMethod)",
            "dalvik libcore/luni-kernel/src/main/java/java/lang/reflect/AccessibleObject.java and java/lang/System.java @ android-1.6_r1, android-2.2_r1 (setAccessible consults an installed SecurityManager; System.setSecurityManager installs one)",
            "libcore luni/src/main/java/java/lang/System.java @ android-2.3_r1, android-2.3.7_r1, android-4.0.1_r1, android-4.4_r1 (setSecurityManager throws for a non-null manager)",
            "libcore libdvm/src/main/java/java/lang/reflect/AccessibleObject.java @ android-4.4_r1; libart/... @ android-5.0.0_r1 (refuses only Class's constructor); ojluni/... @ android-16.0.0_r1 (setAccessible0)",
        ],
        note: "Dalvik's checkAccess and ART's VerifyAccess grant public members always, a private member only to its declaring class (no nest access), a protected one to a subclass (ART: unless the receiver is not an instance of the caller and the packages differ) or the same package, a package-private one to the same package (class loader and name): every access §8.2 (2) grants. setAccessible(true) on a program member succeeds at every tag read from API 9; below it an app could install a SecurityManager that refuses it, so the row holds from API 9.",
    },
    PlatformRow {
        id: "P12",
        stage: "4b",
        confirmed: true,
        from_api: 4,
        sources: &[
            "dalvik vm/native/java_lang_reflect_Method.c @ android-1.6_r1, .cpp @ android-4.4_r1 (invokeNative: dvmVerifyObjectInClass before dvmInvokeMethod)",
            "art runtime/reflection.cc @ android-5.0.0_r1, android-16.0.0_r1 (InvokeMethod: VerifyObjectIsClass throws NullPointerException \"null receiver\" before the arguments, the access check and the call)",
        ],
        note: "A null receiver of an instance method throws an unwrapped NullPointerException before the target runs, at every tag read. Finding for §8.2 (3): ART (from API 21) initialises the declaring class before the receiver check (EnsureInitialized in InvokeMethod), and Dalvik does so for an interface's method; a direct call on a null receiver initialises nothing. A de-indirected call with a receiver that may be null therefore skips that initialisation unless the class's initialisation is already guaranteed at the site or init-pure.",
    },
    PlatformRow {
        id: "P16",
        stage: "4b",
        confirmed: true,
        from_api: 19,
        sources: &[
            "dalvik vm/analysis/CodeVerify.c @ android-1.6_r1 (no replaceFailingInstruction: an unresolved member fails the class), android-2.2_r1, android-2.3.7_r1; CodeVerify.cpp @ android-4.0.1_r1, android-4.4_r1 (VERIFY_ERROR_NO_METHOD / NO_FIELD replaced by throw-verification-error)",
            "dalvik vm/analysis/Optimize.cpp @ android-4.4_r1 (dvmOptResolveClass: VERIFY_ERROR_NO_CLASS)",
            "art runtime/verifier/method_verifier.cc @ android-5.0.0_r1, android-9.0.0_r1, android-16.0.0_r1 (VERIFY_ERROR_NO_CLASS, NO_METHOD, NO_FIELD are soft failures that throw when executed)",
        ],
        note: "From API 8 Dalvik replaces an instruction naming a missing method or field with one that throws when executed and the class still loads; the missing-class case was read at android-4.4_r1 only (Optimize.cpp), and ART soft-fails all three at every tag read. The row holds from API 19; below it §8.2 de-indirects to a framework target only when the target and its class are in §3.1's API-level table at or below min-sdk.",
    },
    PlatformRow {
        id: "P17",
        stage: "4b",
        confirmed: true,
        from_api: 4,
        sources: &[
            "dalvik vm/reflect/Reflect.c @ android-1.6_r1 (dvmConvertArgument, dvmConvertPrimitiveValue's widening table)",
            "dalvik vm/interp/Stack.c @ android-1.6_r1, android-2.3.7_r1; Stack.cpp @ android-4.4_r1 (dvmInvokeMethod wraps a pending exception in InvocationTargetException)",
            "art runtime/reflection.cc @ android-5.0.0_r1, android-16.0.0_r1 (UnboxPrimitiveForArgument; InvokeMethod wraps every exception of the target) and runtime/reflection-inl.h @ android-5.0.0_r1, android-16.0.0_r1 (ConvertPrimitiveValueNoThrow)",
        ],
        note: "Both runtimes unbox a wrapper and widen it exactly by JLS §5.1.2 (byte to short, int, long, float, double; char and short to int and up; int to long, float, double; long to float, double; float to double), refuse every other conversion and a null for a primitive parameter (IllegalArgumentException), and wrap every throwable of the target in InvocationTargetException, at every tag read.",
    },
    PlatformRow {
        id: "P18",
        stage: "4b",
        confirmed: true,
        from_api: 4,
        sources: &[
            "dalvik libcore/suncompat/src/main/java/sun/misc/Unsafe.java @ android-1.6_r1, android-2.2_r1",
            "libcore luni/src/main/java/sun/misc/Unsafe.java @ android-2.3.7_r1, android-4.0.1_r1; libdvm/ and libart/src/main/java/sun/misc/Unsafe.java @ android-4.4_r1; libart/... @ android-5.0.0_r1, android-6.0.1_r1; ojluni/src/main/java/sun/misc/Unsafe.java @ android-7.0.0_r1, android-9.0.0_r1, android-10.0.0_r1, android-14.0.0_r1, android-16.0.0_r1",
            "libcore ojluni/src/main/java/jdk/internal/misc/Unsafe.java @ android-14.0.0_r1, android-16.0.0_r1 (@hide staticFieldOffset, staticFieldBase)",
            "dalvik libcore/concurrent/src/main/java/java/util/concurrent/atomic/Atomic{Integer,Long,Reference}FieldUpdater.java @ android-1.6_r1, android-2.2_r1; libcore luni/... @ android-2.3.7_r1, android-4.0.1_r1, android-4.4_r1, android-5.0.0_r1; ojluni/... @ android-10.0.0_r1, android-12.0.0_r1",
            "libcore ojluni/src/main/java/java/lang/invoke/VarHandle.java @ android-9.0.0_r1, android-10.0.0_r1, android-12.0.0_r1, android-14.0.0_r1, android-16.0.0_r1 (alignedAccessModesBitMask); art runtime/mirror/var_handle.cc @ the same tags (access-mode mask enforced); no VarHandle at android-8.0.0_r1",
        ],
        note: "sun.misc.Unsafe has no staticFieldOffset or staticFieldBase at any tag read, and its objectFieldOffset throws IllegalArgumentException for a static field; jdk.internal.misc.Unsafe (hidden) has both, which the naming rule of §4.3 covers. The updaters' constructors require a volatile field of their kind and take its offset through objectFieldOffset. A VarHandle of a final field keeps only the read access modes (API 28 on; the class is absent below, where such a call cannot write).",
    },
    PlatformRow {
        id: "P19",
        stage: "4b",
        confirmed: true,
        from_api: 9,
        sources: &[
            "libcore luni/src/main/java/java/lang/Class.java and java/lang/reflect/AccessibleObject.java @ android-2.3.7_r1, android-4.0.1_r1",
            "libcore libdvm/src/main/java/java/lang/Class.java and java/lang/reflect/AccessibleObject.java @ android-4.4_r1",
            "libcore libart/src/main/java/java/lang/Class.java and java/lang/reflect/AccessibleObject.java @ android-4.4_r1, android-5.0.0_r1, android-6.0.1_r1",
            "libcore ojluni/src/main/java/java/lang/Class.java and java/lang/reflect/AccessibleObject.java @ android-7.0.0_r1, android-9.0.0_r1, android-12.0.0_r1, android-16.0.0_r1",
            "art runtime/hidden_api.h @ android-9.0.0_r1 (GetActionFromAccessFlags: kWhitelist allowed), android-16.0.0_r1 (CreateRuntimeFlags_Impl: an Sdk member gets kAccPublicApi); runtime/hidden_api.cc @ android-16.0.0_r1 (ShouldDenyAccessToMember returns false for kAccPublicApi first); runtime/native/java_lang_Class.cc @ android-9.0.0_r1, android-16.0.0_r1 (lookups deny only what ShouldDenyAccessToMember denies)",
        ],
        note: "Plugin run P4c. Class.getMethod, getDeclaredMethod, getField, getDeclaredField, getConstructor and getDeclaredConstructor throw only NullPointerException for a null name, NoSuchMethodException for a null parameter type and NoSuchMethodException or NoSuchFieldException for a member the class does not have (or, for the public forms, has but not public); at android-2.3.7_r1 they also consult an installed SecurityManager, which no app can install from API 9 (P11's reading of System.setSecurityManager). The hidden-API checks of API 28 on never deny a member of the public SDK. AccessibleObject.setAccessible(true) sets the handle's flag and nothing else on every member but a constructor of Class (refused from android-5.0.0_r1), Method or Field (both refused from android-7.0.0_r1), at every tag read from API 9 (android-2.3.7_r1 consults the SecurityManager no app can install). So a lookup of a member that §3.1's API-level table lists at or below min-sdk, with a known name and parameter types, throws nothing, and setAccessible(true) on it has no effect but on the handle. Below API 9 a framework lookup stays and setAccessible(true) on a framework member refuses.",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_p18_constants_are_the_rows() {
        let row = ROWS.iter().find(|r| r.id == "P18").unwrap();
        assert_eq!(
            (row.confirmed, u32::from(row.from_api)),
            (P18_CONFIRMED, P18_FROM)
        );
        assert!(!p18_holds(3) && p18_holds(4) && p18_holds(21));
        for id in ["P11", "P12", "P16", "P17", "P18", "P19"] {
            let r = ROWS.iter().find(|r| r.id == id).unwrap();
            assert_eq!(r.stage, "4b", "{id}");
            assert!(!r.sources.is_empty() && !r.note.is_empty(), "{id}");
        }
    }
}
