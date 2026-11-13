package h;

import java.math.BigDecimal;
import java.math.BigInteger;
import java.math.RoundingMode;

/** AliCrackme_1's BigInteger decoding (DEOBF §13.4) and other helper-backed shapes. */
public class Ali {
    /** k2015.a1.Check's chain: a name stored as BigInteger bytes times a divisor. */
    public static String name(byte[] b, int k) throws Exception {
        return new String(new BigInteger(b).divide(BigInteger.valueOf(k)).toByteArray(), "UTF-8");
    }

    /** The chain feeding Class.forName and a reflective call of a framework member (§10.2). */
    public static Object valueOf(byte[] b, int k, int v) throws Exception {
        Class<?> c = Class.forName(name(b, k));
        return c.getMethod("valueOf", int.class).invoke(null, v);
    }

    public static String decimal(String a, String b) {
        return new BigDecimal(a).divide(new BigDecimal(b), 5, RoundingMode.HALF_UP).toPlainString();
    }

    public static String pow(int base, int e) {
        return BigInteger.valueOf(base).pow(e).add(BigInteger.ONE).toString(16);
    }

    public static int signum(long v) {
        return BigInteger.valueOf(v).negate().signum();
    }

    public static boolean same(long a, long b) {
        return BigInteger.valueOf(a).equals(BigInteger.valueOf(b));
    }

    public static String concat(long v) {
        return "n=" + BigInteger.valueOf(v);
    }

    public static String md5(String s) throws Exception {
        java.security.MessageDigest md = java.security.MessageDigest.getInstance("MD5");
        md.update(s.getBytes("UTF-8"));
        byte[] d = md.digest();
        StringBuilder sb = new StringBuilder();
        for (byte x : d) {
            sb.append(Integer.toHexString(x & 0xff));
        }
        md.update("again".getBytes("UTF-8"));
        byte[] e = md.digest();
        return sb.toString() + ":" + e.length + ":" + (e[0] & 0xff);
    }

    public static String hmac(byte[] key, String s) throws Exception {
        javax.crypto.Mac mac = javax.crypto.Mac.getInstance("HmacSHA256");
        mac.init(new javax.crypto.spec.SecretKeySpec(key, "HmacSHA256"));
        byte[] r = mac.doFinal(s.getBytes("UTF-8"));
        mac.update((byte) 1);
        byte[] r2 = mac.doFinal();
        return (r[0] & 0xff) + "," + (r[31] & 0xff) + "," + (r2[0] & 0xff);
    }

    public static String cbc(byte[] key, byte[] iv, byte[] blob) throws Exception {
        javax.crypto.Cipher c = javax.crypto.Cipher.getInstance("AES/CBC/PKCS5Padding");
        c.init(javax.crypto.Cipher.DECRYPT_MODE, new javax.crypto.spec.SecretKeySpec(key, "AES"),
                new javax.crypto.spec.IvParameterSpec(iv));
        return new String(c.doFinal(blob), "UTF-8");
    }

    /** Bad padding: the original throws, the evaluation refuses. */
    public static String badKey(byte[] key, byte[] blob) throws Exception {
        javax.crypto.Cipher c = javax.crypto.Cipher.getInstance("AES/ECB/PKCS5Padding");
        c.init(2, new javax.crypto.spec.SecretKeySpec(key, "AES"));
        return new String(c.doFinal(blob), "UTF-8");
    }

    /** An algorithm-only name: AES alone is AES/ECB/PKCS5Padding from API 14 (§3.6 P10). */
    public static int algorithmOnly(byte[] key, byte[] blob) throws Exception {
        javax.crypto.Cipher c = javax.crypto.Cipher.getInstance("AES");
        c.init(2, new javax.crypto.spec.SecretKeySpec(key, "AES"));
        return c.doFinal(blob).length;
    }

    public static boolean regex(String s) {
        return s.matches("[a-c]+x?");
    }

    public static String split(String s) {
        return String.join("|", s.split("ab+"));
    }

    public static String upper(String s) {
        return s.toUpperCase(java.util.Locale.US);
    }

    public static boolean letter(char c) {
        return Character.isLetter(c);
    }

    public static double strict(double x) {
        return StrictMath.sin(x);
    }

    public static int mathSin(double x) {
        return (int) (Math.sin(x) * 10);
    }

    public static double mathSinRaw(double x) {
        return Math.sin(x);
    }

    public static int mathTwo(double x) {
        return (int) (Math.sin(x) + Math.cos(x));
    }

    /** Rust's own: never sent to the helper. */
    public static int rust(String s) {
        return s.length() * 31 + Integer.parseInt("12") + s.indexOf('b');
    }
}
