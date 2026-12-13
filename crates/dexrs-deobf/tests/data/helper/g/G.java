package g;

import java.lang.reflect.Method;
import java.math.BigInteger;
import java.nio.ByteBuffer;
import java.nio.charset.Charset;
import java.security.MessageDigest;
import java.util.Base64;
import java.util.Locale;
import java.util.Random;

/**
 * The shapes of the evaluator's review findings (tests/helper_fix.rs): reflective re-entry,
 * framework members above min-sdk under a callee's handler, recipes of many steps, and
 * getClass() of every modelled JDK object. Compiled with javac --release 17 and d8 --min-api 21.
 */
public class G {
    /** Method.invoke whose target is Method.invoke, over a self-referential argument array. */
    public static String selfInvoke() throws Exception {
        Method m = Method.class.getMethod("invoke", Object.class, Object[].class);
        Object[] a = new Object[2];
        a[0] = m;
        a[1] = a;
        return (String) m.invoke(m, a);
    }

    /** java.util.Base64 (API 26) under a handler that catches its NoClassDefFoundError. */
    public static String b64Throwable(String s) {
        try {
            return new String(Base64.getDecoder().decode(s), "UTF-8");
        } catch (Throwable t) {
            return "old";
        }
    }

    /** The same under a handler for NoClassDefFoundError itself. */
    public static String b64Linkage(String s) {
        try {
            return new String(Base64.getDecoder().decode(s), "UTF-8");
        } catch (NoClassDefFoundError e) {
            return "old";
        } catch (Exception e) {
            return "bad";
        }
    }

    /** The same under a handler for Exception, which no LinkageError reaches: folds. */
    public static String b64Exception(String s) {
        try {
            return new String(Base64.getDecoder().decode(s), "UTF-8");
        } catch (Exception e) {
            return "old";
        }
    }

    /** The handler in a caller frame; the callee names Base64 outside any try range. */
    public static String b64Outer(String s) {
        try {
            return b64Plain(s);
        } catch (Throwable t) {
            return "old";
        }
    }

    static String b64Plain(String s) throws Exception {
        return new String(Base64.getDecoder().decode(s), "UTF-8");
    }

    /** BigInteger.sqrt (API 33, a helper row) under a handler for its NoSuchMethodError. */
    public static String sqrt(long v) {
        try {
            return BigInteger.valueOf(v).sqrt().toString();
        } catch (NoSuchMethodError e) {
            return "old";
        }
    }

    /** The same under a handler for Exception: folds. */
    public static String sqrtException(long v) {
        try {
            return BigInteger.valueOf(v).sqrt().toString();
        } catch (Exception e) {
            return "old";
        }
    }

    /** A helper call without a handler. */
    public static String big(long v) {
        return BigInteger.valueOf(v).toString();
    }

    /** A digest fed one byte at a time: a recipe of n + 1 steps (SHA-224 goes to helper at API 21). */
    public static int md(int n) throws Exception {
        MessageDigest md = MessageDigest.getInstance("SHA-224");
        for (int i = 0; i < n; i++) {
            md.update((byte) i);
        }
        return md.digest()[0];
    }

    public static String digestClass() throws Exception {
        return MessageDigest.getInstance("SHA-256").getClass().getName();
    }

    public static boolean digestIsItsClass() throws Exception {
        return MessageDigest.getInstance("SHA-256").getClass() == MessageDigest.class;
    }

    public static String charsetClass() {
        return Charset.forName("UTF-8").getClass().getName();
    }

    public static String byteBufferClass() {
        return ByteBuffer.wrap(new byte[] {1, 2}).getClass().getName();
    }

    public static String charBufferClass() {
        return ByteBuffer.wrap(new byte[] {0, 65}).asCharBuffer().getClass().getName();
    }

    public static String stringClass(String s) {
        return s.getClass().getName();
    }

    public static String builderClass() {
        return new StringBuilder("a").getClass().getName();
    }

    public static String boxClass(int v) {
        return Integer.valueOf(v).getClass().getName();
    }

    public static String randomClass() {
        return new Random(1).getClass().getName();
    }

    public static String localeClass() {
        return Locale.US.getClass().getName();
    }

    public static String decoderClass() {
        return Base64.getDecoder().getClass().getName();
    }

    public static String arrayClass() {
        return new int[1].getClass().getName();
    }

    public static String methodClass() throws Exception {
        return String.class.getMethod("length").getClass().getName();
    }
}
