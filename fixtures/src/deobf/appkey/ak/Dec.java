// dex-rs deobfuscation fixture, set appkey (docs/DEOBF.md section 11.2); fixtures/src/deobf/README.md.
package ak;

import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.util.HashMap;
import java.util.Map;

import javax.crypto.Cipher;
import javax.crypto.spec.SecretKeySpec;

/**
 * Appended-key decryptors (the jadx plugin's Eval.isDecryptorMethod:1384 and Eval.tryDecrypt:73):
 * static {@code ([B)Ljava/lang/String;} methods that call {@code Cipher.doFinal} on a blob whose
 * last 16 bytes are the AES key. Each takes its {@code Cipher} from a cache in a static map,
 * which the stage's evaluator does not run, so the decryptors fold only in the
 * {@code appended-key-cipher} mode, which reads a candidate as the configured scheme without
 * running its body (docs/DEOBF.md section 11.2).
 */
public final class Dec {
    /** The ciphers made so far, by transformation. */
    private static final Map<String, Cipher> CIPHERS = new HashMap<>();

    private Dec() {
    }

    /** The cipher of {@code transformation}, made once. */
    private static Cipher cipher(String transformation) throws GeneralSecurityException {
        synchronized (CIPHERS) {
            Cipher c = CIPHERS.get(transformation);
            if (c == null) {
                c = Cipher.getInstance(transformation);
                CIPHERS.put(transformation, c);
            }
            return c;
        }
    }

    /**
     * Exactly the scheme of section 11.2's defaults: AES/ECB/PKCS5Padding, the key the last 16
     * bytes, the text UTF-8. Null when the blob does not decrypt.
     */
    public static String a(byte[] blob) {
        try {
            int n = blob.length - 16;
            Cipher c = cipher("AES/ECB/PKCS5Padding");
            synchronized (c) {
                c.init(Cipher.DECRYPT_MODE, new SecretKeySpec(blob, n, 16, "AES"));
                return new String(c.doFinal(blob, 0, n), StandardCharsets.UTF_8);
            }
        } catch (GeneralSecurityException | RuntimeException e) {
            return null;
        }
    }

    /**
     * The scheme followed by a post-XOR of every byte with 0x60: the scheme alone gives the
     * XOR-ed text, whose lower-case letters become control characters, so the mode discards it
     * as not printable (and counts the discard). Null when the blob does not decrypt.
     */
    public static String b(byte[] blob) {
        try {
            int n = blob.length - 16;
            Cipher c = cipher("AES/ECB/PKCS5Padding");
            byte[] plain;
            synchronized (c) {
                c.init(Cipher.DECRYPT_MODE, new SecretKeySpec(blob, n, 16, "AES"));
                plain = c.doFinal(blob, 0, n);
            }
            for (int i = 0; i < plain.length; i++) {
                plain[i] ^= 0x60;
            }
            return new String(plain, StandardCharsets.UTF_8);
        } catch (GeneralSecurityException | RuntimeException e) {
            return null;
        }
    }
}
