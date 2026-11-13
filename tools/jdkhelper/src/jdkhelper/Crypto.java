package jdkhelper;

import java.util.List;
import java.util.Locale;

/**
 * Android's algorithm tables for {@code Cipher}, {@code Mac} and {@code MessageDigest}
 * ({@code docs/DEOBF.md} §3.4), and the checks that keep a fold to what both sides compute.
 *
 * <p><b>Source.</b> The tables are the "Supported API Levels" tables of the class
 * documentation of {@code javax/crypto/Cipher.java}, {@code javax/crypto/Mac.java} and
 * {@code java/security/MessageDigest.java} in the Android SDK sources of API 37
 * ({@code source-37.0_r02.zip}, the SDK repository's {@code sources;android-37.0},
 * Pkg.Revision 2, read 2026-11-12). A transformation, a {@code Mac} or a
 * {@code MessageDigest} algorithm folds only when it is in the table at every API level of the
 * request's range and the helper's SunJCE (or SUN, for digests) accepts it too; algorithm
 * names compare without case, as both platforms look them up.
 *
 * <p><b>Narrower than the tables.</b> Rows the helper leaves out although Android lists them:
 * {@code RSA} (not symmetric); {@code GCM-SIV} (not in SunJCE); {@code ChaCha20} (its nonce and
 * counter travel in a parameter spec the helper does not build); the {@code CTS} mode (SunJCE
 * implements one ciphertext-stealing variant and the documentation does not name Android's);
 * {@code AESCMAC}, the {@code DES} MACs and the PBE MACs (not in SunJCE, or keys the helper does
 * not build). Only {@code DECRYPT_MODE} and {@code UNWRAP_MODE} are
 * accepted; the key must be a {@code SecretKeySpec} of the cipher's algorithm and of a size
 * SunJCE accepts; a GCM nonce must be 12 bytes. Where SunJCE rejects what Android accepts,
 * the call throws and is not folded; nothing SunJCE accepts inside these rules is rejected or
 * computed otherwise by Android's providers, since the algorithms, modes and paddings are
 * standard ones (FIPS 197, FIPS 46-3, SP 800-38A and 38D, PKCS #5, ISO 10126 unpadding, RFC
 * 2104).
 *
 * <p><b>Algorithm-only names (§3.6 P10).</b> {@code AES}, {@code DES} and {@code DESede} alone
 * (any case) fold as {@code /ECB/PKCS5Padding}, SunJCE's meaning of the same names, when the
 * request's range starts at API {@value #ALGORITHM_ONLY_FLOOR_API} or later; every other
 * algorithm-only name is refused, and so are these below that level, which no tag read covers.
 * Read 2026-11-13 at {@link Whitelist#TAGS}, from android.googlesource.com:
 * <ul>
 * <li>libcore {@code luni/src/main/java/java/security/security.properties}: the providers, in
 * order, are Conscrypt's {@code OpenSSLProvider} (in {@code org.apache.harmony.xnet.provider.jsse}
 * to 4.3, {@code com.android.org.conscrypt} from 4.4), {@code DRLCertFactory} (to 4.4) or
 * {@code CertPathProvider} (from 7.0), Bouncy Castle, Harmony's {@code CryptoProvider} (to 6.0)
 * and the JSSE provider. Only Conscrypt and Bouncy Castle register ciphers ({@code CryptoProvider}
 * registers none).</li>
 * <li>libcore {@code luni/src/main/java/javax/crypto/Cipher.java} (4.0.1 to 6.0:
 * {@code getCipher}, then {@code tryCombinations} and {@code tryTransformWithProvider} from 5.0)
 * and {@code ojluni/src/main/java/javax/crypto/Cipher.java} (7.0 to 17.0:
 * {@code createCipher}, {@code tryCombinations}, {@code tryTransformWithProvider}): a name
 * without {@code /} is looked up as {@code Cipher.<name>} alone, and {@code engineSetMode} and
 * {@code engineSetPadding} run only for a part the transformation names, so the provider's
 * default applies. {@code Providers.checkBouncyCastleDeprecation} (from 9.0) acts only on a
 * request naming the system Bouncy Castle provider, never on {@code getInstance(String)}.</li>
 * <li>Conscrypt's {@code OpenSSLProvider.java} (libcore {@code luni/.../xnet/provider/jsse} to
 * 4.3, libcore {@code crypto/src/main/java/org/conscrypt} at 4.4, {@code external/conscrypt}
 * {@code src/main/java/org/conscrypt} at 5.0 to 7.1 and {@code common/src/main/java/org/conscrypt}
 * from 8.0): no {@code Cipher.AES}, {@code Cipher.DES} or {@code Cipher.DESEDE} service and no
 * alias of those names at any tag; its ciphers all name a mode and a padding.</li>
 * <li>Bouncy Castle ({@code external/bouncycastle}): {@code Cipher.AES}, {@code Cipher.DES} and
 * {@code Cipher.DESEDE} at every tag map to an {@code ECB} class over the bare engine
 * ({@code AESFastEngine}, {@code DESEngine}, {@code DESedeEngine};
 * {@code src/main/java/org/bouncycastle/jce/provider/{BouncyCastleProvider,JCEBlockCipher}.java}
 * and {@code symmetric/{AES,DESede}.java} at 4.0.1 and 4.1.1,
 * {@code bcprov/src/main/java/org/bouncycastle/jcajce/provider/symmetric/{AES,DES,DESede}.java}
 * from 4.2); {@code JCEBlockCipher(BlockCipher)} and {@code BaseBlockCipher(BlockCipher)} or
 * {@code (BlockCipherProvider)} ({@code .../symmetric/util/BaseBlockCipher.java}) wrap it in
 * {@code BufferedGenericBlockCipher(BlockCipher)}, which builds
 * {@code new PaddedBufferedBlockCipher(cipher)}, and that constructor is
 * {@code this(cipher, new PKCS7Padding())} ({@code crypto/paddings/PaddedBufferedBlockCipher.java});
 * no IV ({@code ivLength} 0). PKCS #7 padding of an 8- or 16-byte block is PKCS #5 padding.
 * From 8.1 {@code Cipher.AES} carries {@code SupportedKeyClasses javax.crypto.SecretKey}, which a
 * {@code SecretKeySpec} is.</li>
 * <li>frameworks/base {@code keystore/java/android/security/keystore/AndroidKeyStoreBCWorkaroundProvider.java}
 * (6.0 to 11.0) and {@code keystore2/} (from 12.0), installed above Bouncy Castle by
 * {@code AndroidKeyStoreProvider.install}: no algorithm-only cipher name.</li>
 * </ul>
 */
final class Crypto {
    private Crypto() {}

    /** The first API level of the tags that confirm §3.6 P10 (android-4.0.1_r1). */
    static final int ALGORITHM_ONLY_FLOOR_API = 14;

    /** The names whose algorithm-only form means {@code /ECB/PKCS5Padding} (§3.6 P10), upper case. */
    private static final List<String> ALGORITHM_ONLY = List.of("AES", "DES", "DESEDE");

    /** One row of an Android table: names, then the API ranges ("1+", "1-8,22+"). */
    private static final class Entry {
        final List<String> algorithms;
        final List<String> modes;
        final List<String> paddings;
        final String levels;

        Entry(List<String> algorithms, List<String> modes, List<String> paddings, String levels) {
            this.algorithms = algorithms;
            this.modes = modes;
            this.paddings = paddings;
            this.levels = levels;
        }
    }

    private static final List<String> BLOCK_MODES = List.of("CBC", "CFB", "CTR", "ECB", "OFB");
    private static final List<String> BLOCK_PADDINGS = List.of("ISO10126PADDING", "NOPADDING", "PKCS5PADDING");

    /** Android's Cipher table (CTS, GCM-SIV, ChaCha20 and RSA left out, see the class comment). */
    private static final List<Entry> CIPHERS = List.of(
            new Entry(List.of("AES"), BLOCK_MODES, BLOCK_PADDINGS, "1+"),
            new Entry(List.of("AES"), List.of("GCM"), List.of("NOPADDING"), "10+"),
            new Entry(List.of("AES_128", "AES_256"), List.of("CBC", "ECB"), List.of("NOPADDING", "PKCS5PADDING"), "26+"),
            new Entry(List.of("AES_128", "AES_256"), List.of("GCM"), List.of("NOPADDING"), "26+"),
            new Entry(List.of("ARC4"), List.of("ECB"), List.of("NOPADDING"), "10+"),
            new Entry(List.of("ARC4"), List.of("NONE"), List.of("NOPADDING"), "28+"),
            new Entry(List.of("BLOWFISH"), BLOCK_MODES, BLOCK_PADDINGS, "10+"),
            new Entry(List.of("DES"), BLOCK_MODES, BLOCK_PADDINGS, "1+"),
            new Entry(List.of("DESEDE"), BLOCK_MODES, BLOCK_PADDINGS, "1+"));

    /** Android's Mac table (AESCMAC, the DES MACs and the PBE MACs left out). */
    private static final List<Entry> MACS = List.of(
            new Entry(List.of("HMACMD5", "HMACSHA1", "HMACSHA256", "HMACSHA384", "HMACSHA512"), List.of(), List.of(), "1+"),
            new Entry(List.of("HMACSHA224"), List.of(), List.of(), "1-8,22+"));

    /** Android's MessageDigest table, less SHA-2, which is Rust's (docs/DEOBF.md §3.2). */
    private static final List<Entry> DIGESTS = List.of(
            new Entry(List.of("MD5", "SHA-1"), List.of(), List.of(), "1+"));

    /** Whether every level of {@code [min, max]} is in {@code levels} ("1+", "1-8,22+"). */
    static boolean covers(String levels, int min, int max) {
        for (int level = min; level <= max; level++) {
            boolean in = false;
            for (String part : levels.split(",")) {
                if (part.endsWith("+")) {
                    in |= level >= Integer.parseInt(part.substring(0, part.length() - 1));
                } else {
                    String[] ab = part.split("-");
                    in |= level >= Integer.parseInt(ab[0]) && level <= Integer.parseInt(ab[1]);
                }
            }
            if (!in) {
                return false;
            }
        }
        return true;
    }

    /** A parsed transformation: algorithm, mode and padding in upper case, and the original. */
    static final class Transformation {
        final String algorithm;
        final String mode;
        final String padding;

        Transformation(String algorithm, String mode, String padding) {
            this.algorithm = algorithm;
            this.mode = mode;
            this.padding = padding;
        }

        /** The block size in bytes, 0 for a stream cipher. */
        int blockSize() {
            switch (algorithm) {
                case "AES": case "AES_128": case "AES_256":
                    return 16;
                case "DES": case "DESEDE": case "BLOWFISH":
                    return 8;
                default:
                    return 0;
            }
        }

        /** The algorithm a key for this transformation names. */
        String keyAlgorithm() {
            return algorithm.startsWith("AES") ? "AES" : algorithm;
        }

        /** The transformation SunJCE knows it by. */
        String sunName() {
            String a = algorithm.equals("ARC4") ? "ARCFOUR" : algorithm;
            return a + "/" + mode + "/" + padding;
        }
    }

    /** Checks transformation {@code t} against Android's table for {@code api}. */
    static Transformation cipher(String t, Exec.Api api) throws Wire.Refusal {
        String[] parts = t.split("/", -1);
        if (parts.length == 1) {
            if (!ALGORITHM_ONLY.contains(t.toUpperCase(Locale.ROOT))) {
                throw new Wire.Refusal("the algorithm-only transformation `" + t
                        + "` is not one §3.6 P10 confirms (AES, DES, DESede)");
            }
            if (api.min < ALGORITHM_ONLY_FLOOR_API) {
                throw new Wire.Refusal("the algorithm-only transformation `" + t + "` means /ECB/PKCS5Padding "
                        + "from API " + ALGORITHM_ONLY_FLOOR_API + " (§3.6 P10), not at API " + api.min);
            }
            parts = new String[] {t, "ECB", "PKCS5Padding"};
        }
        if (parts.length != 3) {
            throw new Wire.Refusal("`" + t + "` is not algorithm/mode/padding");
        }
        for (String p : parts) {
            if (!p.matches("[A-Za-z0-9_-]+")) {
                throw new Wire.Refusal("`" + t + "` is not a plain transformation");
            }
        }
        Transformation x = new Transformation(parts[0].toUpperCase(Locale.ROOT),
                parts[1].toUpperCase(Locale.ROOT), parts[2].toUpperCase(Locale.ROOT));
        for (Entry e : CIPHERS) {
            if (e.algorithms.contains(x.algorithm) && e.modes.contains(x.mode) && e.paddings.contains(x.padding)
                    && covers(e.levels, api.min, api.max)) {
                return x;
            }
        }
        throw new Wire.Refusal("`" + t + "` is not in Android's Cipher table at every API level from "
                + api.min + " to " + api.max);
    }

    /** Checks Mac algorithm {@code a} against Android's table for {@code api}. */
    static void mac(String a, Exec.Api api) throws Wire.Refusal {
        check(MACS, a, api, "Mac");
    }

    /** Checks MessageDigest algorithm {@code a} against Android's table for {@code api}. */
    static void digest(String a, Exec.Api api) throws Wire.Refusal {
        check(DIGESTS, a, api, "MessageDigest");
    }

    private static void check(List<Entry> table, String a, Exec.Api api, String what) throws Wire.Refusal {
        String up = a.toUpperCase(Locale.ROOT);
        for (Entry e : table) {
            if (e.algorithms.contains(up) && covers(e.levels, api.min, api.max)) {
                return;
            }
        }
        throw new Wire.Refusal("`" + a + "` is not in Android's " + what + " table at every API level from "
                + api.min + " to " + api.max + " (or it is evaluated in Rust)");
    }

    /** Checks the key of a cipher of transformation {@code x}: algorithm and size. */
    static void cipherKey(Transformation x, javax.crypto.spec.SecretKeySpec key) throws Wire.Refusal {
        if (!key.getAlgorithm().toUpperCase(Locale.ROOT).equals(x.keyAlgorithm())) {
            throw new Wire.Refusal("a key of `" + key.getAlgorithm() + "` for a " + x.algorithm + " cipher");
        }
        int n = key.getEncoded().length;
        boolean ok;
        switch (x.algorithm) {
            case "AES": ok = n == 16 || n == 24 || n == 32; break;
            case "AES_128": ok = n == 16; break;
            case "AES_256": ok = n == 32; break;
            case "DES": ok = n == 8; break;
            case "DESEDE": ok = n == 24; break;
            case "BLOWFISH": ok = n >= 4 && n <= 56; break;
            case "ARC4": ok = n >= 5 && n <= 128; break;
            default: ok = false;
        }
        if (!ok) {
            throw new Wire.Refusal("a " + n + "-byte key for " + x.algorithm);
        }
    }

    /** Checks the parameters of {@code init} for transformation {@code x}: none, an IV or GCM's. */
    static void cipherParams(Transformation x, Object spec) throws Wire.Refusal {
        switch (x.mode) {
            case "ECB": case "NONE":
                if (spec != null) {
                    throw new Wire.Refusal(x.mode + " takes no parameters");
                }
                return;
            case "GCM":
                if (!(spec instanceof javax.crypto.spec.GCMParameterSpec)
                        || ((javax.crypto.spec.GCMParameterSpec) spec).getIV().length != 12) {
                    throw new Wire.Refusal("GCM folds with a GCMParameterSpec of a 12-byte nonce only");
                }
                return;
            default:
                if (!(spec instanceof javax.crypto.spec.IvParameterSpec)
                        || ((javax.crypto.spec.IvParameterSpec) spec).getIV().length != x.blockSize()) {
                    throw new Wire.Refusal(x.mode + " folds with an IvParameterSpec of the block size only");
                }
        }
    }

    /** The parsed transformation of a cipher the helper built. */
    static Transformation of(javax.crypto.Cipher c) {
        String[] p = c.getAlgorithm().split("/");
        String a = p[0].toUpperCase(Locale.ROOT);
        return new Transformation(a.equals("ARCFOUR") ? "ARC4" : a, p[1].toUpperCase(Locale.ROOT),
                p[2].toUpperCase(Locale.ROOT));
    }
}
