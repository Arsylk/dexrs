package h;

import java.nio.charset.StandardCharsets;
import javax.crypto.Cipher;
import javax.crypto.spec.SecretKeySpec;

/**
 * The shape of com.mistral.jon's decryptor z.bdh.a([B) (DEOBF §13.1): a non-final long[] key
 * table filled in <clinit>, a blob whose last 16 bytes are the AES key, AES/ECB/PKCS5Padding in
 * DECRYPT_MODE (2, computed from the table), the plaintext as UTF-8.
 */
public class Mistral {
    private static long[] a;

    static {
        long[] t = new long[3];
        a = t;
        t[0] = 0x30c8944eL;
        t[1] = 0x4a038b51L;
        t[2] = 0x312a7e7dL;
    }

    public static String a(byte[] p0) {
        long[] t = a;
        int from = ((int) t[0]) ^ 0x30c8944e;
        int keyLen = ((int) t[1]) ^ 0x4a038b41;
        byte[] body = a(p0, from, p0.length - keyLen);
        byte[] key = a(p0, p0.length - (((int) a[1]) ^ 0x4a038b41), p0.length);
        SecretKeySpec spec = new SecretKeySpec(key, "AES");
        try {
            Cipher c = Cipher.getInstance("AES/ECB/PKCS5Padding");
            c.init(((int) a[2]) ^ 0x312a7e7f, spec);
            return new String(c.doFinal(body), StandardCharsets.UTF_8);
        } catch (Exception e) {
            throw new RuntimeException();
        }
    }

    /** A call site with a constant blob, as com.mistral.jon's classes have in <clinit>. */
    public static String use() {
        return a(new byte[] {-60, -124, -96, 35, -31, 0, -91, 48, -45, 126, -35, 16, 79, 15, 35, 95, -90, 109, 37, -56, -1, 1, 86, -95, -87, 28, -85, -117, 53, -37, 76, -83, 3, 10, 17, 24, 31, 38, 45, 52, 59, 66, 73, 80, 87, 94, 101, 108});
    }

    private static byte[] a(byte[] p0, int from, int to) {
        int n = to - from;
        byte[] out = new byte[n];
        for (int i = ((int) a[0]) ^ 0x30c8944e; i < n; i++) {
            out[i] = p0[from + i];
        }
        return out;
    }
}
