package h;

import java.math.BigInteger;
import java.nio.charset.StandardCharsets;
import javax.crypto.Cipher;
import javax.crypto.spec.IvParameterSpec;
import javax.crypto.spec.SecretKeySpec;

/**
 * The JVM side of tests/helper.rs: builds the inputs (encrypting with the JDK) and prints, one
 * line per case, `name=value` for what the original returns or `name!<exception class>` for
 * what it throws. Strings print with every character outside printable ASCII as \\uXXXX,
 * doubles as their raw bits, byte arrays as hex. Never dexed.
 */
public class Run {
    private static final StringBuilder OUT = new StringBuilder();

    static String hex(byte[] b) {
        StringBuilder sb = new StringBuilder();
        for (byte x : b) {
            sb.append(String.format("%02x", x & 0xff));
        }
        return sb.toString();
    }

    static String esc(String s) {
        StringBuilder sb = new StringBuilder();
        for (char c : s.toCharArray()) {
            if (c < 0x20 || c > 0x7e || c == '\\') {
                sb.append(String.format("\\u%04x", (int) c));
            } else {
                sb.append(c);
            }
        }
        return sb.toString();
    }

    static String show(Object v) {
        if (v instanceof String) {
            return "s:" + esc((String) v);
        }
        if (v instanceof Double) {
            return "d:" + Double.doubleToRawLongBits((Double) v);
        }
        if (v instanceof Boolean) {
            return "z:" + v;
        }
        if (v instanceof Integer) {
            return "i:" + v;
        }
        return "o:" + v;
    }

    interface Case {
        Object run() throws Exception;
    }

    static void out(String name, Case c) {
        try {
            String v = show(c.run());
            OUT.append(name).append('=').append(v).append('\n');
        } catch (Throwable t) {
            OUT.append(name).append('!').append(t.getClass().getName()).append('\n');
        }
    }

    static void input(String name, byte[] v) {
        OUT.append(name).append(".in=").append(hex(v)).append('\n');
    }

    static byte[] concat(byte[] a, byte[] b) {
        byte[] r = new byte[a.length + b.length];
        System.arraycopy(a, 0, r, 0, a.length);
        System.arraycopy(b, 0, r, a.length, b.length);
        return r;
    }

    public static void main(String[] args) throws Exception {
        byte[] key = new byte[16];
        for (int i = 0; i < 16; i++) {
            key[i] = (byte) (i * 7 + 3);
        }
        Cipher enc = Cipher.getInstance("AES/ECB/PKCS5Padding");
        enc.init(Cipher.ENCRYPT_MODE, new SecretKeySpec(key, "AES"));
        byte[] blob = concat(enc.doFinal("hello mistral ✓ café".getBytes(StandardCharsets.UTF_8)), key);
        input("key", key);
        input("mistral", blob);
        out("mistral", () -> Mistral.a(blob));
        byte[] wrongKey = key.clone();
        wrongKey[0] ^= 1;
        out("badKey", () -> Ali.badKey(wrongKey, java.util.Arrays.copyOf(blob, blob.length - 16)));
        out("algorithmOnly", () -> Ali.algorithmOnly(key, java.util.Arrays.copyOf(blob, blob.length - 16)));
        byte[] iv = new byte[16];
        for (int i = 0; i < 16; i++) {
            iv[i] = (byte) (100 - i);
        }
        Cipher cbc = Cipher.getInstance("AES/CBC/PKCS5Padding");
        cbc.init(Cipher.ENCRYPT_MODE, new SecretKeySpec(key, "AES"), new IvParameterSpec(iv));
        byte[] cbcBlob = cbc.doFinal("cbc text".getBytes(StandardCharsets.UTF_8));
        input("iv", iv);
        input("cbc", cbcBlob);
        out("cbc", () -> Ali.cbc(key, iv, cbcBlob));
        byte[] name = new BigInteger("java.lang.String".getBytes(StandardCharsets.UTF_8))
                .multiply(BigInteger.valueOf(77)).toByteArray();
        input("name", name);
        out("name", () -> Ali.name(name, 77));
        out("valueOf", () -> Ali.valueOf(name, 77, 42));
        out("decimal", () -> Ali.decimal("10", "3"));
        out("pow", () -> Ali.pow(7, 20));
        out("signum", () -> Ali.signum(-5));
        out("same", () -> Ali.same(300, 300));
        out("concat", () -> Ali.concat(123456789012L));
        out("md5", () -> Ali.md5("abc"));
        out("hmac", () -> Ali.hmac(key, "msg"));
        out("regex", () -> Ali.regex("abcax"));
        out("regexNo", () -> Ali.regex("abd"));
        out("split", () -> Ali.split("xabbyabz"));
        out("upper", () -> Ali.upper("straße été"));
        out("letter", () -> Ali.letter('é'));
        out("strict", () -> Ali.strict(0.5));
        out("rust", () -> Ali.rust("abc"));
        System.out.print(OUT);
    }
}
