// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package ri;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.util.Arrays;
import java.util.Random;
import java.util.concurrent.TimeUnit;

/**
 * The shapes of the rules plugin run P4c added for AliCrackme_1's k2015.a1.Check, each with
 * its negative: dead checked handlers, the objects of a replay and their constructors, objects
 * built in a loop's body, setAccessible and lookups of framework members (section 3.6 P19), the
 * standard streams an obfuscator passes to a decoder that ignores them, array forName, and a
 * receiver merged from two strings. The negatives added by the fix of P4c's review write what
 * the stage must keep into the statics below, which execution equivalence compares.
 */
public final class Shapes {
    /** The array handlerStoresEscaping's handler writes before it rethrows. */
    public static int[] log;
    /** What stepThroughField and stepThroughAlias leave of their arrays. */
    public static int[] out = new int[2];
    /** What stepWritesKnownArray and foldSiteWritesFoldedArray leave of their arrays. */
    public static byte[] bytes = new byte[1];
    /** The array stepThroughAlias filled, through its other name. */
    public static int[] alias;

    private Shapes() {
    }

    /** A decoder that ignores its first argument (the crackme's access$_T11306). */
    static String rot(Object ignored, String s) {
        char[] c = s.toCharArray();
        for (int i = 0; i < c.length; i++) {
            char x = c[i];
            if (x >= 'a' && x <= 'z') {
                c[i] = (char) ('a' + (x - 'a' + 13) % 26);
            }
        }
        return new String(c);
    }

    /**
     * The handler goes: once the reflective call folds, nothing in the try range can throw
     * InvocationTargetException (s.length() throws only NullPointerException).
     */
    public static int deadHandler(String s) throws Throwable {
        try {
            Method m = String.class.getMethod("length");
            int n = s.length();
            return n + (Integer) m.invoke("abc");
        } catch (InvocationTargetException e) {
            throw e.getCause();
        }
    }

    /** The handler stays: the reflective call on an unknown handle can throw what it catches. */
    public static int liveHandler(String s, Method m) throws Throwable {
        try {
            int n = s.length();
            return n + (Integer) m.invoke(s);
        } catch (InvocationTargetException e) {
            throw e.getCause();
        }
    }

    /** The seeded Random folds and goes with its constructor (an object of the replay). */
    public static int seeded() {
        Random r = new Random(42);
        return r.nextInt(100);
    }

    /** The Random escapes into the array: nothing folds. */
    public static int seededEscapes(Object[] out) {
        Random r = new Random(42);
        int v = r.nextInt(100);
        out[0] = r;
        return v;
    }

    /** A builder made afresh in each iteration folds although it is read after the fold. */
    public static int builtInTheLoop(int n) {
        int total = 0;
        for (int i = 0; i < n; i++) {
            StringBuilder sb = new StringBuilder("abc");
            String a = sb.reverse().toString();
            total += a.charAt(0) + sb.length();
        }
        return total;
    }

    /** A builder made before the loop and reversed in every iteration does not fold. */
    public static int builtBeforeTheLoop(int n) {
        int total = 0;
        StringBuilder sb = new StringBuilder("abc");
        for (int i = 0; i < n; i++) {
            total += sb.reverse().toString().charAt(0);
        }
        return total;
    }

    /** setAccessible on a framework member (P19): the chain folds to "x" and its lookup goes. */
    public static String trimmed() throws Exception {
        Method m = String.class.getMethod("trim");
        m.setAccessible(true);
        return (String) m.invoke("  x ");
    }

    /** The decoder folds to "hello", its call goes, and so does the read of System.out. */
    public static String banner() {
        return rot(System.out, "uryyb");
    }

    /** The decoder folds, but the read of a framework static §3.1's table does not list stays. */
    public static String bannerTimed() {
        return rot(TimeUnit.SECONDS, "uryyb");
    }

    /** forName of a primitive array class nothing reads goes; of a program array class it stays. */
    public static int arrays() throws Exception {
        Class.forName("[B");
        Class.forName("[Lri.Target;");
        return 1;
    }

    /** The receiver is either string: its type is String, so the call is made direct. */
    public static int merged(boolean flag, String a, String b) throws Exception {
        String s = flag ? a : b;
        Method m = String.class.getMethod("length");
        return (Integer) m.invoke(s);
    }

    /** Throws, for the reflective calls below. */
    static void boom() {
        throw new IllegalStateException("boom");
    }

    /**
     * The handler stores into an array the method made before the call and published in a
     * static: the store is observable after the method throws, so the handler is not an
     * unwrapping one and the call stays reflective with it (section 8.2 (6), second case).
     */
    public static void handlerStoresEscaping() throws Throwable {
        int[] l = new int[1];
        log = l;
        Method m = Shapes.class.getDeclaredMethod("boom");
        try {
            m.invoke(null);
        } catch (InvocationTargetException e) {
            l[0] = 7;
            throw e.getTargetException();
        }
    }

    /** A box whose method writes the array it holds. */
    static final class Box {
        final int[] f;

        Box(int[] f) {
            this.f = f;
        }

        void fill() {
            f[0] = 5;
        }
    }

    /**
     * b.fill() writes the array b holds: a call of the slice the fold of the hash code
     * replays, which takes only b, but the array it changed is read afterwards, so it stays.
     */
    public static int stepThroughField() {
        int[] a = new int[4];
        Box b = new Box(a);
        b.fill();
        int x = Arrays.hashCode(a);
        System.arraycopy(a, 0, out, 0, 1);
        return x;
    }

    /**
     * Arrays.fill writes the array through one name; the folded hash code reads it through
     * the other, which escapes afterwards: the fill stays.
     */
    public static int stepThroughAlias() {
        int[] a = new int[2];
        Object o = a;
        int[] b = (int[]) o;
        Arrays.fill(a, 3);
        int x = Arrays.hashCode(b);
        alias = b;
        return x;
    }

    /** A fresh array, which folds as an array constant. */
    static byte[] key() {
        return new byte[] {1, 2, 3, 4};
    }

    /** Writes its argument and returns its length. */
    static int sumAndFill(byte[] k) {
        k[0] = 9;
        return k.length;
    }

    /**
     * r.nextBytes(k) writes the folded array k, which the method reads afterwards: the call
     * of the slice the fold of r.nextInt() replays stays.
     */
    public static int stepWritesKnownArray() {
        byte[] k = key();
        Random r = new Random(42);
        r.nextBytes(k);
        int x = r.nextInt();
        System.arraycopy(k, 0, bytes, 0, 1);
        return x;
    }

    /** The folded call writes the folded array k, which the method reads afterwards: it stays. */
    public static int foldSiteWritesFoldedArray() {
        byte[] k = key();
        int x = sumAndFill(k);
        System.arraycopy(k, 0, bytes, 0, 1);
        return x;
    }
}
