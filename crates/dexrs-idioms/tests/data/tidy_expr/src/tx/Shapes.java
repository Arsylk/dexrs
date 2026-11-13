package tx;

import java.util.ArrayList;
import java.util.List;

/**
 * The shapes of the expression tidy passes (docs/DECOMPILE.md section 8.1). build.sh compiles
 * this directory with javac and d8 into tidy_expr.dex (d8 release: no local names) and
 * tidy_expr.debug.dex (d8 debug: the locals keep their names). main prints what each method
 * computes, so that the decompiled program can be run against this one.
 */
public class Shapes {
    boolean pa;
    boolean pb;
    boolean pc;
    int[] cells;
    int[] seen;
    static long[] TABLE = new long[4];
    static byte[] BYTES;
    static String NAME;
    static final StringBuilder LOG = new StringBuilder();

    static {
        TABLE[0] = 7L;
        TABLE[1] = -1L;
        TABLE[2] = 4886718345L;
        TABLE[3] = Long.MIN_VALUE;
    }

    Shapes() {
        int[] a = new int[3];
        cells = a;
        a[0] = 1;
        a[1] = 2;
        a[2] = 3;
    }

    Shapes(int k) {
        int[] a = new int[2];
        cells = a;
        seen = cells;
        a[0] = k;
        a[1] = k + 1;
    }

    /** The user's example: a constant local assigned to three fields. */
    void flags() {
        boolean b = true;
        pa = b;
        pb = b;
        pc = b;
    }

    static void bytes() {
        byte[] b = new byte[4];
        BYTES = b;
        b[0] = (byte) 0xF4;
        b[1] = 0x7F;
        b[2] = (byte) 0x80;
        b[3] = 5;
    }

    static int masks(int x, long j) {
        int a = x & 0xFF;
        int b = x ^ 0x358049D7;
        int c = x | 0xFFFFFF00;
        long d = j & 0xFFFFFFFFL;
        int e = x << 24;
        int f = 0xFF << (x & 7);
        return a + b + c + (int) d + e + f;
    }

    static long signs(int x, long j, double d, float f) {
        int a = x - 3;
        long b = j - 100000L;
        double c = d - 0.5;
        float e = f - 2.5f;
        int g = x - Integer.MIN_VALUE;
        return a + b + (long) c + (long) e + g;
    }

    static boolean both(int a, int b) {
        boolean z = a > 0 && b == 0;
        return z;
    }

    static int notLess(int a, int b) {
        int r = 0;
        if (!(a < b)) {
            r = 1;
        }
        return r;
    }

    static int notLessD(double a, double b) {
        int r = 0;
        if (!(a < b)) {
            r = 1;
        }
        return r;
    }

    static boolean eqTrue(boolean x, boolean y) {
        return (x == true) && (y != true);
    }

    static Object removeAt(List<Integer> list, Integer i) {
        return list.remove(i.intValue());
    }

    static boolean removeObj(List<Integer> list, Integer i) {
        return list.remove(i);
    }

    static String appendBox(StringBuilder sb, int i) {
        return sb.append(Integer.valueOf(i)).toString();
    }

    static boolean eqBoxed(Integer a, Integer b) {
        return a.intValue() == b.intValue();
    }

    static int viaNumber(Number n, Integer i) {
        return n.intValue() + (i != n.intValue() ? 1 : 0);
    }

    static boolean boxedFlag(Boolean b) {
        return b == true;
    }

    static String named(String s) {
        NAME = s;
        return NAME;
    }

    static String concat(Integer i) {
        return "" + i.intValue();
    }

    static void unused(Integer i) {
        i.intValue();
    }

    static int sum(Integer a, int b) {
        return a.intValue() + b;
    }

    static void compound(int[] x, Integer d) {
        x[0] += d.intValue();
    }

    static String pickOver(int v) {
        return "int";
    }

    static String pickOver(long v) {
        return "long";
    }

    static String pickOver(Object v) {
        return "obj";
    }

    static String pick2(int v) {
        return "int" + v;
    }

    static String pick2(String v) {
        return "str" + v;
    }

    static String overKept(Integer i) {
        return pickOver(i.intValue());
    }

    static String overDropped(Integer i) {
        return pick2(i.intValue());
    }

    static String take(Object o) {
        return "obj";
    }

    static String take(String s) {
        return "str";
    }

    static String longArg() {
        long v = 5;
        return pickOver(v) + pickOver(v);
    }

    static String nullArg() {
        String s = null;
        return take(s) + take(s);
    }

    static String constants(int n) {
        char c = 'A';
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < n; i++) {
            sb.append(c);
            sb.append(c);
        }
        return sb.toString();
    }

    static int narrowing(boolean c, byte b) {
        int five = 5;
        int r = c ? five : b;
        return r + five;
    }

    public static void main(String[] args) {
        Shapes s = new Shapes();
        s.flags();
        Shapes t = new Shapes(4);
        bytes();
        LOG.append(s.pa).append(s.pb).append(s.pc).append(s.cells[2]).append(t.seen[1]);
        LOG.append(' ').append(TABLE[0]).append(TABLE[1]).append(TABLE[2]).append(TABLE[3]);
        LOG.append(' ').append(BYTES[0]).append(BYTES[1]).append(BYTES[2]).append(BYTES[3]);
        LOG.append(' ').append(masks(-123456, -987654321987L)).append(masks(77, 5L));
        LOG.append(' ').append(signs(3, 7L, 1.25, 0.5f)).append(signs(Integer.MAX_VALUE, Long.MIN_VALUE, -0.0, Float.NaN));
        LOG.append(' ').append(both(1, 0)).append(both(0, 0)).append(notLess(1, 2)).append(notLess(2, 1));
        LOG.append(' ').append(notLessD(Double.NaN, 1.0)).append(notLessD(2.0, 1.0)).append(eqTrue(true, false));
        List<Integer> list = new ArrayList<>();
        for (int i = 0; i < 6; i++) {
            list.add(i * 10);
        }
        LOG.append(' ').append(removeAt(list, 1)).append(removeObj(list, 40)).append(list);
        LOG.append(' ').append(appendBox(new StringBuilder("x"), 9)).append(eqBoxed(1000, 1000));
        LOG.append(' ').append(concat(12)).append(sum(3, 4));
        int[] x = {5};
        compound(x, 6);
        LOG.append(' ').append(x[0]).append(overKept(1)).append(overDropped(2));
        LOG.append(' ').append(longArg()).append(nullArg()).append(constants(2));
        LOG.append(' ').append(narrowing(true, (byte) 1)).append(narrowing(false, (byte) -1));
        LOG.append(' ').append(boxedFlag(true)).append(boxedFlag(false)).append(named("n"));
        LOG.append(' ').append(viaNumber(7, 7)).append(viaNumber(8L, 7));
        try {
            unused(null);
            LOG.append(" no-npe");
        } catch (NullPointerException e) {
            LOG.append(" npe");
        }
        System.out.println(LOG);
    }
}
