// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package mj;

import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.Key;
import javax.crypto.Cipher;
import javax.crypto.spec.SecretKeySpec;

/**
 * The decryptor of com.mistral.jon ({@code z.bdh.a([B)}): AES/ECB/PKCS5Padding over the
 * argument less its last 16 bytes, keyed by those 16 bytes, every constant masked by its own
 * non-final table. Every class of the shape calls it from its static initialiser. It hands
 * {@code Cipher.init} a key typed {@link Key}, an interface a program class may implement, so
 * that call is a framework call that may run program code (a callback, docs/DEOBF.md section
 * 4.2): under the strict rules every override and constructor of the program may run while
 * those classes initialise. Nothing else it runs is such a call (a failure returns null rather
 * than constructing an exception), so the callback edge is Cipher.init's alone.
 */
public class Dec {
    private static long[] a = new long[3];

    static {
        a[0] = 453531798L;
        a[1] = 1696701680L;
        a[2] = 1086133188L;
    }

    public static String a(byte[] arr) {
        long[] t = a;
        int from = (int) t[0] ^ 453531798;
        byte[] data = cut(arr, from, arr.length - ((int) t[1] ^ 1696701664));
        try {
            Cipher cipher = Cipher.getInstance("AES/ECB/PKCS5Padding");
            cipher.init((int) a[2] ^ 1086133190, key(arr));
            return new String(cipher.doFinal(data), StandardCharsets.UTF_8);
        } catch (GeneralSecurityException e) {
            return null;
        }
    }

    /** The last 16 bytes of {@code arr} as an AES key, returned as the interface type. */
    private static Key key(byte[] arr) {
        return new SecretKeySpec(cut(arr, arr.length - ((int) a[1] ^ 1696701664), arr.length), "AES");
    }

    /** {@code arr[from..to]}, empty when the range does not fit. */
    private static byte[] cut(byte[] arr, int from, int to) {
        if (from < 0 || to < from || to > arr.length) {
            return new byte[0];
        }
        int n = to - from;
        byte[] out = new byte[n];
        for (int i = (int) a[0] ^ 453531798; i < n; i++) {
            out[i] = arr[from + i];
        }
        return out;
    }
}
