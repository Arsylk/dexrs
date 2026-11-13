package jdkhelper;

import java.lang.reflect.Constructor;
import java.lang.reflect.Executable;
import java.lang.reflect.Field;
import java.lang.reflect.Member;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * The helper's whitelist ({@code docs/DEOBF.md} §3.4): every JDK member the helper calls, as
 * a request's member or as a step of an object recipe, each with the API level that added it
 * on Android, its family (which decides the guards {@link Exec} applies) and the sources it
 * was checked against. The helper enforces the table itself: a member that is not a row is
 * refused, a row resolves only to a public member of a public class (re-homed on a public
 * subtype when a public method is declared by a non-public class), never through
 * {@code setAccessible}, and {@link Class#forName} is called on the table's classes only.
 *
 * <p>The table is derived from the jadx plugin's handlers ({@code jdk/*Handler}), less the
 * members whose home is Rust ({@code docs/DEOBF.md} §3.2) and the members that fail §3.1,
 * which {@link #REFUSED} lists with their reasons.
 */
final class Whitelist {
    private Whitelist() {}

    /** A request may name the member. */
    static final int CALL = 1;
    /** An object recipe may use the member as a step. */
    static final int BUILD = 2;

    /** What a row's guards are; {@link Exec} dispatches on it. */
    enum Family {
        CIPHER, KEYSPEC, MAC, DIGEST, BIGINT, BIGDEC, ROUNDING, STRICTMATH, CHAR, STRING_CASE,
        STRING_STRIP, REGEX, LOCALE
    }

    /** One whitelisted member. */
    static final class Row {
        final Family family;
        final int use;
        final String cls;
        final String name;
        final String desc;
        final int since;
        private volatile Member member;
        private volatile String unresolved;

        Row(Family family, int use, String cls, String name, String desc, int since) {
            this.family = family;
            this.use = use;
            this.cls = cls;
            this.name = name;
            this.desc = desc;
            this.since = since;
        }

        boolean isField() {
            return !desc.startsWith("(");
        }

        boolean isConstructor() {
            return name.equals("<init>");
        }

        String key() {
            return cls + "->" + name + desc;
        }

        /**
         * The public member this row names on the running JDK: a {@link Method},
         * {@link Constructor} or {@link Field}.
         */
        Member member() throws Wire.Refusal {
            Member m = member;
            if (m != null) {
                return m;
            }
            if (unresolved != null) {
                throw new Wire.Refusal(unresolved);
            }
            try {
                m = resolve(this);
                member = m;
                return m;
            } catch (Wire.Refusal r) {
                unresolved = r.getMessage();
                throw r;
            }
        }

        boolean isStatic() throws Wire.Refusal {
            Member m = member();
            return !(m instanceof Constructor) && Modifier.isStatic(m.getModifiers());
        }
    }

    // -----------------------------------------------------------------------------------
    // Sources. Each family cites the files and release tags it was checked against
    // (https://android.googlesource.com/platform/<project>/+/refs/tags/<tag>/<path>), the SDK
    // sources of API 37 (source-37.0_r02.zip, sources;android-37.0, Pkg.Revision 2) and the
    // member API levels of platforms/android-37.0/data/api-versions.xml (SDK platform 37.0).

    /** The release tags the libcore histories were read at, one per API level 14 to 37. */
    static final String TAGS = "android-4.0.1_r1 (14), 4.1.1_r1 (16), 4.2_r1 (17), 4.3_r1 (18), "
            + "4.4_r1 (19), 5.0.0_r1 (21), 5.1.0_r1 (22), 6.0.0_r1 (23), 7.0.0_r1 (24), "
            + "7.1.0_r1 (25), 8.0.0_r1 (26), 8.1.0_r1 (27), 9.0.0_r1 (28), 10.0.0_r1 (29), "
            + "11.0.0_r1 (30), 12.0.0_r1 (31), 12.1.0_r1 (32), 13.0.0_r1 (33), 14.0.0_r1 (34), "
            + "15.0.0_r1 (35), 16.0.0_r1 (36), 17.0.0_r1 (37)";

    static final Map<Family, String> CITES = new LinkedHashMap<>();

    static {
        CITES.put(Family.CIPHER, "javax/crypto/Cipher.java class documentation, the table of "
                + "algorithms, modes and paddings with their API levels (SDK sources 37.0 r2); "
                + "SunJCE must accept the transformation too. Algorithm-only AES, DES and DESede "
                + "(§3.6 P10, from API 14): libcore security.properties and javax/crypto/Cipher.java "
                + "(luni to 6.0, ojluni from 7.0), Conscrypt's OpenSSLProvider.java, Bouncy Castle's "
                + "symmetric/{AES,DES,DESede}.java, JCEBlockCipher.java or BaseBlockCipher.java and "
                + "PaddedBufferedBlockCipher.java, and AndroidKeyStoreBCWorkaroundProvider.java at "
                + TAGS + ". See Crypto.");
        CITES.put(Family.KEYSPEC, "javax/crypto/spec/{SecretKeySpec,IvParameterSpec,GCMParameterSpec}"
                + ".java (SDK sources 37.0 r2): value carriers, copied arrays only.");
        CITES.put(Family.MAC, "javax/crypto/Mac.java class documentation, the algorithm table "
                + "with API levels (SDK sources 37.0 r2). See Crypto.");
        CITES.put(Family.DIGEST, "java/security/MessageDigest.java class documentation, the "
                + "algorithm table with API levels (SDK sources 37.0 r2); SHA-2 is Rust's "
                + "(docs/DEOBF.md §3.2). See Crypto.");
        CITES.put(Family.BIGINT, "libcore luni/src/main/java/java/math/{BigInteger,Conversion,"
                + "Division,Multiplication}.java (Harmony over BoringSSL BIGNUM, API 14 to 30) and "
                + "ojluni/src/main/java/java/math/BigInteger.java (OpenJDK, API 31 to 37) at " + TAGS
                + ". Folded members have results the API defines exactly; parsing is limited to "
                + "ASCII digits of the radix without a sign other than '-', since Harmony parses "
                + "radix 10 and 16 with BN_dec2bn and BN_hex2bn; hashCode, doubleValue and "
                + "floatValue (Harmony's floatValue is (float) doubleValue(), a double rounding) "
                + "are refused.");
        CITES.put(Family.BIGDEC, "libcore luni/src/main/java/java/math/BigDecimal.java (Harmony, "
                + "API 14 to 30) and ojluni/src/main/java/java/math/BigDecimal.java (OpenJDK, API "
                + "31 to 37) at " + TAGS + ". Only operations without a MathContext whose result "
                + "and scale the API defines exactly; stripTrailingZeros of zero is refused "
                + "(Harmony returns it with its scale up to android-9.0.0_r1, API 28; libcore from "
                + "android-10.0.0_r1 and OpenJDK return 0 with scale 0).");
        CITES.put(Family.ROUNDING, "java/math/RoundingMode.java (SDK sources 37.0 r2).");
        CITES.put(Family.STRICTMATH, "libcore luni/src/main/java/java/lang/StrictMath.java with "
                + "luni/src/main/native/java_lang_StrictMath.cpp (API 14 to 22: every method native), "
                + "the same at android-6.0.0_r1 (API 23: sin, cos, tan, pow, hypot native, the others "
                + "Java translations of fdlibm 5.3), ojluni/src/main/java/java/lang/StrictMath.java with "
                + "ojluni/src/main/native/StrictMath.c (API 24 to 37: native; the FdLibm calls are "
                + "commented out), all over external/fdlibm, whose sources are the same at "
                + "android-4.0.1_r1, 6.0.0_r1, 9.0.0_r1 and 17.0.0_r1 but for a MIPS define; built "
                + "with -std=c99 and -ffloat-store (Android.mk up to 6.0), c_std c99 (Android.bp) and "
                + "from clang-r445002 on build/soong cc/config/global.go's -ffp-contract=off "
                + "(android-13.0.0_r1 to 17.0.0_r1), so no fused multiply-add and no extended "
                + "precision. external/fdlibm compiled so and API 23's Java translations agree with "
                + "the helper's StrictMath (OpenJDK 21 and 25) on 54 million inputs of the 18 methods "
                + "(tools/jdkhelper/gen/fdlibm_check.sh) except API 23's atan2 of a NaN, which is "
                + "refused when the range holds API 23.");
        CITES.put(Family.CHAR, "libcore luni/src/main/java/java/lang/Character.java with "
                + "luni/src/main/native/java_lang_Character.cpp (API 14 to 23) and "
                + "ojluni/src/main/java/java/lang/Character.java with "
                + "ojluni/src/main/native/Character.cpp (API 24 to 37) at " + TAGS + "; ICU and "
                + "Unicode versions from external/icu4c common/unicode/uvernum.h and uchar.h "
                + "(API 14 to 19) and external/icu icu4c/source/common/unicode/{uvernum,uchar}.h "
                + "(API 21 to 37) at the same tags. See Unicode.");
        CITES.put(Family.STRING_CASE, "libcore luni/src/main/java/java/lang/CaseMapper.java (API "
                + "14 to 22) and libart/src/main/java/java/lang/CaseMapper.java (API 23 to 37) "
                + "at " + TAGS + ". See Unicode.");
        CITES.put(Family.STRING_STRIP, "libcore ojluni/src/main/java/java/lang/{String,StringUTF16}"
                + ".java at android-13.0.0_r1 to 17.0.0_r1 (the members exist from API 33): "
                + "Character.isWhitespace on code points. See Unicode.");
        CITES.put(Family.REGEX, "libcore luni/src/main/java/java/util/regex/{Pattern,Matcher,"
                + "Splitter}.java and luni/src/main/java/java/lang/String.java (API 14 to 23), "
                + "ojluni/src/main/java/java/util/regex/{Pattern,Matcher}.java and "
                + "ojluni/src/main/java/java/lang/String.java (API 24 to 37) at " + TAGS
                + "; the ICU User Guide, Regular Expressions; external/icu android_icu4j/"
                + "libcore_bridge/src/native/com_android_icu_util_regex_{Pattern,Matcher}Native.cpp "
                + "at android-14.0.0_r1; ICU4C 78.3 (API 37) through gen/icu_regex_check.sh. See Regex.");
        CITES.put(Family.LOCALE, "java/util/Locale.java (SDK sources 37.0 r2): constant locales "
                + "only; the language decides the case mapping (docs/DEOBF.md §3.5).");
    }

    // -----------------------------------------------------------------------------------
    // The table: family, use (C call, B build step), class, name, descriptor, API level.

    private static final String TABLE = String.join("\n",
            "CIPHER CB Ljavax/crypto/Cipher; getInstance (Ljava/lang/String;)Ljavax/crypto/Cipher; 1",
            "CIPHER CB Ljavax/crypto/Cipher; init (ILjava/security/Key;)V 1",
            "CIPHER CB Ljavax/crypto/Cipher; init (ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V 1",
            "CIPHER C Ljavax/crypto/Cipher; doFinal ([B)[B 1",
            "CIPHER C Ljavax/crypto/Cipher; doFinal ([BII)[B 1",
            "KEYSPEC CB Ljavax/crypto/spec/SecretKeySpec; <init> ([BLjava/lang/String;)V 1",
            "KEYSPEC CB Ljavax/crypto/spec/SecretKeySpec; <init> ([BIILjava/lang/String;)V 1",
            "KEYSPEC CB Ljavax/crypto/spec/IvParameterSpec; <init> ([B)V 1",
            "KEYSPEC CB Ljavax/crypto/spec/IvParameterSpec; <init> ([BII)V 1",
            "KEYSPEC CB Ljavax/crypto/spec/GCMParameterSpec; <init> (I[B)V 19",
            "KEYSPEC CB Ljavax/crypto/spec/GCMParameterSpec; <init> (I[BII)V 19",
            "MAC CB Ljavax/crypto/Mac; getInstance (Ljava/lang/String;)Ljavax/crypto/Mac; 1",
            "MAC CB Ljavax/crypto/Mac; init (Ljava/security/Key;)V 1",
            "MAC CB Ljavax/crypto/Mac; update ([B)V 1",
            "MAC CB Ljavax/crypto/Mac; update (B)V 1",
            "MAC CB Ljavax/crypto/Mac; update ([BII)V 1",
            "MAC CB Ljavax/crypto/Mac; reset ()V 1",
            "MAC C Ljavax/crypto/Mac; doFinal ()[B 1",
            "MAC C Ljavax/crypto/Mac; doFinal ([B)[B 1",
            "MAC C Ljavax/crypto/Mac; getMacLength ()I 1",
            "DIGEST CB Ljava/security/MessageDigest; getInstance (Ljava/lang/String;)Ljava/security/MessageDigest; 1",
            "DIGEST CB Ljava/security/MessageDigest; update ([B)V 1",
            "DIGEST CB Ljava/security/MessageDigest; update (B)V 1",
            "DIGEST CB Ljava/security/MessageDigest; update ([BII)V 1",
            "DIGEST CB Ljava/security/MessageDigest; reset ()V 1",
            "DIGEST C Ljava/security/MessageDigest; digest ()[B 1",
            "DIGEST C Ljava/security/MessageDigest; digest ([B)[B 1",
            "DIGEST C Ljava/security/MessageDigest; getDigestLength ()I 1",
            "DIGEST C Ljava/security/MessageDigest; isEqual ([B[B)Z 1",
            "BIGINT CB Ljava/math/BigInteger; <init> ([B)V 1",
            "BIGINT CB Ljava/math/BigInteger; <init> (I[B)V 1",
            "BIGINT CB Ljava/math/BigInteger; <init> (Ljava/lang/String;)V 1",
            "BIGINT CB Ljava/math/BigInteger; <init> (Ljava/lang/String;I)V 1",
            "BIGINT CB Ljava/math/BigInteger; valueOf (J)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; toByteArray ()[B 1",
            "BIGINT C Ljava/math/BigInteger; toString ()Ljava/lang/String; 1",
            "BIGINT C Ljava/math/BigInteger; toString (I)Ljava/lang/String; 1",
            "BIGINT C Ljava/math/BigInteger; intValue ()I 1",
            "BIGINT C Ljava/math/BigInteger; longValue ()J 1",
            "BIGINT C Ljava/math/BigInteger; shortValue ()S 1",
            "BIGINT C Ljava/math/BigInteger; byteValue ()B 1",
            "BIGINT C Ljava/math/BigInteger; intValueExact ()I 31",
            "BIGINT C Ljava/math/BigInteger; longValueExact ()J 31",
            "BIGINT C Ljava/math/BigInteger; shortValueExact ()S 31",
            "BIGINT C Ljava/math/BigInteger; byteValueExact ()B 31",
            "BIGINT C Ljava/math/BigInteger; add (Ljava/math/BigInteger;)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; subtract (Ljava/math/BigInteger;)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; multiply (Ljava/math/BigInteger;)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; divide (Ljava/math/BigInteger;)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; remainder (Ljava/math/BigInteger;)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; divideAndRemainder (Ljava/math/BigInteger;)[Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; mod (Ljava/math/BigInteger;)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; modPow (Ljava/math/BigInteger;Ljava/math/BigInteger;)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; modInverse (Ljava/math/BigInteger;)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; pow (I)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; gcd (Ljava/math/BigInteger;)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; abs ()Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; negate ()Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; signum ()I 1",
            "BIGINT C Ljava/math/BigInteger; shiftLeft (I)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; shiftRight (I)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; and (Ljava/math/BigInteger;)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; or (Ljava/math/BigInteger;)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; xor (Ljava/math/BigInteger;)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; not ()Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; andNot (Ljava/math/BigInteger;)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; bitCount ()I 1",
            "BIGINT C Ljava/math/BigInteger; bitLength ()I 1",
            "BIGINT C Ljava/math/BigInteger; getLowestSetBit ()I 1",
            "BIGINT C Ljava/math/BigInteger; setBit (I)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; clearBit (I)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; flipBit (I)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; testBit (I)Z 1",
            "BIGINT C Ljava/math/BigInteger; min (Ljava/math/BigInteger;)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; max (Ljava/math/BigInteger;)Ljava/math/BigInteger; 1",
            "BIGINT C Ljava/math/BigInteger; compareTo (Ljava/math/BigInteger;)I 1",
            "BIGINT C Ljava/math/BigInteger; equals (Ljava/lang/Object;)Z 1",
            "BIGINT C Ljava/math/BigInteger; sqrt ()Ljava/math/BigInteger; 33",
            "BIGDEC CB Ljava/math/BigDecimal; <init> (Ljava/lang/String;)V 1",
            "BIGDEC CB Ljava/math/BigDecimal; <init> (Ljava/math/BigInteger;)V 1",
            "BIGDEC CB Ljava/math/BigDecimal; <init> (Ljava/math/BigInteger;I)V 1",
            "BIGDEC CB Ljava/math/BigDecimal; <init> (I)V 1",
            "BIGDEC CB Ljava/math/BigDecimal; <init> (J)V 1",
            "BIGDEC CB Ljava/math/BigDecimal; valueOf (J)Ljava/math/BigDecimal; 1",
            "BIGDEC CB Ljava/math/BigDecimal; valueOf (JI)Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; add (Ljava/math/BigDecimal;)Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; subtract (Ljava/math/BigDecimal;)Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; multiply (Ljava/math/BigDecimal;)Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; divide (Ljava/math/BigDecimal;ILjava/math/RoundingMode;)Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; divide (Ljava/math/BigDecimal;Ljava/math/RoundingMode;)Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; pow (I)Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; abs ()Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; negate ()Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; signum ()I 1",
            "BIGDEC C Ljava/math/BigDecimal; scale ()I 1",
            "BIGDEC C Ljava/math/BigDecimal; precision ()I 1",
            "BIGDEC C Ljava/math/BigDecimal; unscaledValue ()Ljava/math/BigInteger; 1",
            "BIGDEC C Ljava/math/BigDecimal; setScale (ILjava/math/RoundingMode;)Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; setScale (I)Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; movePointLeft (I)Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; movePointRight (I)Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; scaleByPowerOfTen (I)Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; stripTrailingZeros ()Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; compareTo (Ljava/math/BigDecimal;)I 1",
            "BIGDEC C Ljava/math/BigDecimal; equals (Ljava/lang/Object;)Z 1",
            "BIGDEC C Ljava/math/BigDecimal; min (Ljava/math/BigDecimal;)Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; max (Ljava/math/BigDecimal;)Ljava/math/BigDecimal; 1",
            "BIGDEC C Ljava/math/BigDecimal; toString ()Ljava/lang/String; 1",
            "BIGDEC C Ljava/math/BigDecimal; toPlainString ()Ljava/lang/String; 1",
            "BIGDEC C Ljava/math/BigDecimal; toBigInteger ()Ljava/math/BigInteger; 1",
            "BIGDEC C Ljava/math/BigDecimal; toBigIntegerExact ()Ljava/math/BigInteger; 1",
            "BIGDEC C Ljava/math/BigDecimal; intValue ()I 1",
            "BIGDEC C Ljava/math/BigDecimal; longValue ()J 1",
            "BIGDEC C Ljava/math/BigDecimal; intValueExact ()I 1",
            "BIGDEC C Ljava/math/BigDecimal; longValueExact ()J 1",
            "BIGDEC C Ljava/math/BigDecimal; ulp ()Ljava/math/BigDecimal; 1",
            "ROUNDING B Ljava/math/RoundingMode; UP Ljava/math/RoundingMode; 1",
            "ROUNDING B Ljava/math/RoundingMode; DOWN Ljava/math/RoundingMode; 1",
            "ROUNDING B Ljava/math/RoundingMode; CEILING Ljava/math/RoundingMode; 1",
            "ROUNDING B Ljava/math/RoundingMode; FLOOR Ljava/math/RoundingMode; 1",
            "ROUNDING B Ljava/math/RoundingMode; HALF_UP Ljava/math/RoundingMode; 1",
            "ROUNDING B Ljava/math/RoundingMode; HALF_DOWN Ljava/math/RoundingMode; 1",
            "ROUNDING B Ljava/math/RoundingMode; HALF_EVEN Ljava/math/RoundingMode; 1",
            "ROUNDING B Ljava/math/RoundingMode; UNNECESSARY Ljava/math/RoundingMode; 1",
            "STRICTMATH C Ljava/lang/StrictMath; sin (D)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; cos (D)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; tan (D)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; asin (D)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; acos (D)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; atan (D)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; exp (D)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; log (D)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; log10 (D)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; cbrt (D)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; sinh (D)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; cosh (D)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; tanh (D)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; expm1 (D)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; log1p (D)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; atan2 (DD)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; hypot (DD)D 1",
            "STRICTMATH C Ljava/lang/StrictMath; pow (DD)D 1",
            "CHAR C Ljava/lang/Character; isDigit (C)Z 1",
            "CHAR C Ljava/lang/Character; isDigit (I)Z 1",
            "CHAR C Ljava/lang/Character; isLetter (C)Z 1",
            "CHAR C Ljava/lang/Character; isLetter (I)Z 1",
            "CHAR C Ljava/lang/Character; isLetterOrDigit (C)Z 1",
            "CHAR C Ljava/lang/Character; isLetterOrDigit (I)Z 1",
            "CHAR C Ljava/lang/Character; isWhitespace (C)Z 1",
            "CHAR C Ljava/lang/Character; isWhitespace (I)Z 1",
            "CHAR C Ljava/lang/Character; isSpaceChar (C)Z 1",
            "CHAR C Ljava/lang/Character; isSpaceChar (I)Z 1",
            "CHAR C Ljava/lang/Character; isTitleCase (C)Z 1",
            "CHAR C Ljava/lang/Character; isTitleCase (I)Z 1",
            "CHAR C Ljava/lang/Character; isAlphabetic (I)Z 19",
            "CHAR C Ljava/lang/Character; isDefined (C)Z 1",
            "CHAR C Ljava/lang/Character; isDefined (I)Z 1",
            "CHAR C Ljava/lang/Character; isJavaIdentifierStart (C)Z 1",
            "CHAR C Ljava/lang/Character; isJavaIdentifierStart (I)Z 1",
            "CHAR C Ljava/lang/Character; isJavaIdentifierPart (C)Z 1",
            "CHAR C Ljava/lang/Character; isJavaIdentifierPart (I)Z 1",
            "CHAR C Ljava/lang/Character; getType (C)I 1",
            "CHAR C Ljava/lang/Character; getType (I)I 1",
            "CHAR C Ljava/lang/Character; getDirectionality (C)B 1",
            "CHAR C Ljava/lang/Character; getDirectionality (I)B 1",
            "CHAR C Ljava/lang/Character; digit (CI)I 1",
            "CHAR C Ljava/lang/Character; digit (II)I 1",
            "CHAR C Ljava/lang/Character; toUpperCase (C)C 1",
            "CHAR C Ljava/lang/Character; toUpperCase (I)I 1",
            "CHAR C Ljava/lang/Character; toLowerCase (C)C 1",
            "CHAR C Ljava/lang/Character; toLowerCase (I)I 1",
            "CHAR C Ljava/lang/Character; toTitleCase (C)C 1",
            "CHAR C Ljava/lang/Character; toTitleCase (I)I 1",
            "STRING_CASE C Ljava/lang/String; toUpperCase (Ljava/util/Locale;)Ljava/lang/String; 1",
            "STRING_CASE C Ljava/lang/String; toLowerCase (Ljava/util/Locale;)Ljava/lang/String; 1",
            "STRING_STRIP C Ljava/lang/String; strip ()Ljava/lang/String; 33",
            "STRING_STRIP C Ljava/lang/String; stripLeading ()Ljava/lang/String; 33",
            "STRING_STRIP C Ljava/lang/String; stripTrailing ()Ljava/lang/String; 33",
            "STRING_STRIP C Ljava/lang/String; isBlank ()Z 33",
            "REGEX C Ljava/lang/String; matches (Ljava/lang/String;)Z 1",
            "REGEX C Ljava/lang/String; replaceAll (Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String; 1",
            "REGEX C Ljava/lang/String; replaceFirst (Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String; 1",
            "REGEX C Ljava/lang/String; split (Ljava/lang/String;)[Ljava/lang/String; 1",
            "REGEX C Ljava/lang/String; split (Ljava/lang/String;I)[Ljava/lang/String; 1",
            "LOCALE B Ljava/util/Locale; ROOT Ljava/util/Locale; 9",
            "LOCALE B Ljava/util/Locale; ENGLISH Ljava/util/Locale; 1",
            "LOCALE B Ljava/util/Locale; US Ljava/util/Locale; 1",
            "LOCALE B Ljava/util/Locale; UK Ljava/util/Locale; 1",
            "LOCALE B Ljava/util/Locale; CANADA Ljava/util/Locale; 1",
            "LOCALE B Ljava/util/Locale; <init> (Ljava/lang/String;)V 1",
            "LOCALE B Ljava/util/Locale; <init> (Ljava/lang/String;Ljava/lang/String;)V 1");

    /**
     * Members of the plugin's handlers the helper refuses by name, with the reason
     * ({@code docs/DEOBF.md} §3.4, §3.6). A member that is neither a row nor listed here is
     * refused as outside the whitelist.
     */
    static final Map<String, String> REFUSED = new LinkedHashMap<>();

    private static void refuse(String reason, String... members) {
        for (String m : members) {
            REFUSED.put(m, reason);
        }
    }

    static {
        refuse("its formula is not OpenJDK's in libcore's java.math below API 31 (§3.6 P14)",
                "Ljava/math/BigInteger;->hashCode()I", "Ljava/math/BigDecimal;->hashCode()I");
        refuse("defined through Double.toString, which ART does not implement as OpenJDK does (§3.6 P14)",
                "Ljava/math/BigDecimal;->valueOf(D)Ljava/math/BigDecimal;",
                "Ljava/math/BigDecimal;-><init>(D)V");
        refuse("not shown to round the same way in Harmony's java.math and OpenJDK's",
                "Ljava/math/BigDecimal;->doubleValue()D", "Ljava/math/BigDecimal;->floatValue()F",
                "Ljava/math/BigInteger;->doubleValue()D", "Ljava/math/BigInteger;->floatValue()F");
        refuse("randomized, not a function of its input",
                "Ljava/math/BigInteger;->isProbablePrime(I)Z",
                "Ljava/math/BigInteger;->nextProbablePrime()Ljava/math/BigInteger;",
                "Ljava/math/BigInteger;->probablePrime(ILjava/util/Random;)Ljava/math/BigInteger;");
        refuse("java.lang.Math may differ from StrictMath by more than a neighbour on ART (§3.6 P15)",
                "Ljava/lang/Math;->sin(D)D", "Ljava/lang/Math;->cos(D)D", "Ljava/lang/Math;->tan(D)D",
                "Ljava/lang/Math;->asin(D)D", "Ljava/lang/Math;->acos(D)D", "Ljava/lang/Math;->atan(D)D",
                "Ljava/lang/Math;->atan2(DD)D", "Ljava/lang/Math;->exp(D)D", "Ljava/lang/Math;->log(D)D",
                "Ljava/lang/Math;->log10(D)D", "Ljava/lang/Math;->cbrt(D)D", "Ljava/lang/Math;->sinh(D)D",
                "Ljava/lang/Math;->cosh(D)D", "Ljava/lang/Math;->tanh(D)D", "Ljava/lang/Math;->expm1(D)D",
                "Ljava/lang/Math;->log1p(D)D", "Ljava/lang/Math;->hypot(DD)D", "Ljava/lang/Math;->pow(DD)D");
        refuse("ART reads General_Category only (u_isupper, u_islower), OpenJDK also Other_Uppercase and Other_Lowercase",
                "Ljava/lang/Character;->isUpperCase(C)Z", "Ljava/lang/Character;->isUpperCase(I)Z",
                "Ljava/lang/Character;->isLowerCase(C)Z", "Ljava/lang/Character;->isLowerCase(I)Z");
        refuse("ART reads ICU's Numeric_Value, Unihan values included; OpenJDK reads UnicodeData's",
                "Ljava/lang/Character;->getNumericValue(C)I", "Ljava/lang/Character;->getNumericValue(I)I");
        refuse("the default locale is the device's (docs/DEOBF.md §3.5)",
                "Ljava/lang/String;->toUpperCase()Ljava/lang/String;",
                "Ljava/lang/String;->toLowerCase()Ljava/lang/String;");
        refuse("OpenJDK compares code points since JDK 16, libcore code units",
                "Ljava/lang/String;->equalsIgnoreCase(Ljava/lang/String;)Z",
                "Ljava/lang/String;->compareToIgnoreCase(Ljava/lang/String;)I");
        refuse("not deterministic", "Ljava/security/SecureRandom;-><init>()V",
                "Ljava/security/SecureRandom;-><init>([B)V",
                "Ljava/security/SecureRandom;->nextBytes([B)V",
                "Ljava/security/SecureRandom;->getInstance(Ljava/lang/String;)Ljava/security/SecureRandom;",
                "Ljavax/crypto/KeyGenerator;->getInstance(Ljava/lang/String;)Ljavax/crypto/KeyGenerator;",
                "Ljavax/crypto/KeyGenerator;->generateKey()Ljavax/crypto/SecretKey;",
                "Ljava/util/Random;-><init>()V");
    }

    // -----------------------------------------------------------------------------------
    // Lookup

    private static final Map<String, Row> ROWS = new LinkedHashMap<>();
    private static final List<String> TABLE_ERRORS = new ArrayList<>();

    static {
        for (String line : TABLE.split("\n")) {
            String[] f = line.trim().split(" ");
            try {
                if (f.length != 6) {
                    throw new IllegalArgumentException("six fields");
                }
                int use = (f[1].contains("C") ? CALL : 0) | (f[1].contains("B") ? BUILD : 0);
                Row r = new Row(Family.valueOf(f[0]), use, f[2], f[3], f[4], Integer.parseInt(f[5]));
                if (ROWS.put(r.key(), r) != null) {
                    TABLE_ERRORS.add("duplicate row " + r.key());
                }
            } catch (RuntimeException e) {
                TABLE_ERRORS.add("bad row `" + line + "`: " + e.getMessage());
            }
        }
    }

    /** The rows, in table order. */
    static List<Row> rows() {
        return Collections.unmodifiableList(new ArrayList<>(ROWS.values()));
    }

    /** Problems found while reading the table (none in a correct build; the self-test checks). */
    static List<String> tableErrors() {
        return Collections.unmodifiableList(TABLE_ERRORS);
    }

    /** The row of {@code cls->name desc} for use {@code use}, or a refusal saying why there is none. */
    static Row find(String cls, String name, String desc, int use) throws Wire.Refusal {
        String key = cls + "->" + name + desc;
        Row r = ROWS.get(key);
        if (r == null) {
            String why = REFUSED.get(key);
            throw new Wire.Refusal(why != null ? key + ": " + why : key + " is not on the helper's whitelist");
        }
        if ((r.use & use) == 0) {
            throw new Wire.Refusal(key + (use == CALL ? " is a build step only" : " is not a build step"));
        }
        return r;
    }

    /** The class of descriptor {@code d} (a table class, an array of one, or a primitive). */
    static Class<?> classOf(String d) throws Wire.Refusal {
        switch (d) {
            case "Z": return boolean.class;
            case "B": return byte.class;
            case "S": return short.class;
            case "C": return char.class;
            case "I": return int.class;
            case "J": return long.class;
            case "F": return float.class;
            case "D": return double.class;
            case "V": return void.class;
            default:
                break;
        }
        if (d.startsWith("[")) {
            return java.lang.reflect.Array.newInstance(classOf(d.substring(1)), 0).getClass();
        }
        String binary = d.substring(1, d.length() - 1).replace('/', '.');
        if (!TABLE_CLASSES.contains(d)) {
            throw new Wire.Refusal(d + " is not a class of the helper's whitelist");
        }
        try {
            // Only names the table holds reach here; java.base classes, the boot loader.
            return Class.forName(binary, false, null);
        } catch (ClassNotFoundException | LinkageError e) {
            throw new Wire.Refusal(d + " is not in this JDK");
        }
    }

    /** Every class a row or a row's descriptor names. */
    private static final java.util.Set<String> TABLE_CLASSES = new java.util.HashSet<>(List.of(
            "Ljava/lang/Object;", "Ljava/lang/String;", "Ljava/lang/Character;", "Ljava/lang/StrictMath;",
            "Ljava/math/BigInteger;", "Ljava/math/BigDecimal;", "Ljava/math/RoundingMode;",
            "Ljava/util/Locale;", "Ljava/security/Key;", "Ljava/security/MessageDigest;",
            "Ljava/security/spec/AlgorithmParameterSpec;", "Ljavax/crypto/Cipher;", "Ljavax/crypto/Mac;",
            "Ljavax/crypto/spec/SecretKeySpec;", "Ljavax/crypto/spec/IvParameterSpec;",
            "Ljavax/crypto/spec/GCMParameterSpec;"));

    /** The public member of row {@code r} on this JDK. */
    private static Member resolve(Row r) throws Wire.Refusal {
        Class<?> c = classOf(r.cls);
        if (!Modifier.isPublic(c.getModifiers())) {
            throw new Wire.Refusal(r.key() + ": the class is not public");
        }
        if (r.isField()) {
            try {
                Field f = c.getField(r.name);
                int mod = f.getModifiers();
                if (!Modifier.isPublic(mod) || !Modifier.isStatic(mod) || !Modifier.isFinal(mod)
                        || !f.getType().equals(classOf(r.desc))) {
                    throw new Wire.Refusal(r.key() + ": not a public static final field of that type");
                }
                return f;
            } catch (NoSuchFieldException e) {
                throw new Wire.Refusal(r.key() + " is not in this JDK");
            }
        }
        List<String> ps = Wire.params(r.desc);
        Class<?>[] types = new Class<?>[ps.size()];
        for (int i = 0; i < types.length; i++) {
            types[i] = classOf(ps.get(i));
        }
        if (r.isConstructor()) {
            Constructor<?> k = publicConstructor(c, types);
            if (k == null) {
                throw new Wire.Refusal(r.key() + ": no public constructor in this JDK");
            }
            return k;
        }
        Method m = publicMethod(c, r.name, types);
        if (m == null || !m.getReturnType().equals(classOf(Wire.returns(r.desc)))) {
            throw new Wire.Refusal(r.key() + ": no public method of that descriptor in this JDK");
        }
        return m;
    }

    /**
     * The public method {@code name(types)} of {@code c}, re-homed on a public supertype when
     * {@link Class#getMethod} reports it on a non-public declaring class; null when there is no
     * public one. Never {@code setAccessible}.
     */
    static Method publicMethod(Class<?> c, String name, Class<?>[] types) {
        Method m;
        try {
            m = c.getMethod(name, types);
        } catch (NoSuchMethodException e) {
            return null;
        }
        if (!Modifier.isPublic(m.getModifiers())) {
            return null;
        }
        if (Modifier.isPublic(m.getDeclaringClass().getModifiers())) {
            return m;
        }
        for (Class<?> t = c; t != null; t = t.getSuperclass()) {
            if (!Modifier.isPublic(t.getModifiers())) {
                continue;
            }
            try {
                Method candidate = t.getDeclaredMethod(name, types);
                if (Modifier.isPublic(candidate.getModifiers())) {
                    return candidate;
                }
            } catch (NoSuchMethodException ignored) {
                // the next public supertype
            }
        }
        return Modifier.isPublic(c.getModifiers()) ? m : null;
    }

    /** The public constructor {@code (types)} of public class {@code c}, or null. */
    static Constructor<?> publicConstructor(Class<?> c, Class<?>[] types) {
        if (!Modifier.isPublic(c.getModifiers())) {
            return null;
        }
        try {
            Constructor<?> k = c.getConstructor(types);
            return Modifier.isPublic(k.getModifiers()) ? k : null;
        } catch (NoSuchMethodException e) {
            return null;
        }
    }

    /** Whether {@code e} is an executable this table could ever reach: public, of a public class. */
    static boolean reachable(Executable e) {
        return Modifier.isPublic(e.getModifiers()) && Modifier.isPublic(e.getDeclaringClass().getModifiers());
    }
}
