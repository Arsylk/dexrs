package fx.java.debuginfo;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/** Debug info: parameter names, nested local scopes, register reuse and line numbers across blocks. */
public class DebugInfo {

    private int field;

    /** Many parameters of every width, all named. */
    public static String params(byte b, short s, char c, boolean z, int i, long l, float f, double d,
                                Object o, int[] arr, List<String> generic) {
        return "" + b + s + c + z + i + l + f + d + o + arr.length + generic.size();
    }

    /** Nested scopes where the same name is reused with a different type in the same register. */
    public int compute(int first, long second, String third) {
        int a = first + 1;
        {
            int inner = a * 2;
            a += inner;
        }
        {
            String inner = third + a;
            a += inner.length();
        }
        long acc = second;
        for (int i = 0; i < a; i++) {
            long sq = (long) i * i;
            acc += sq;
        }
        if (acc > 10) {
            double half = acc / 2.0;
            return (int) half;
        } else {
            float quarter = acc / 4f;
            return (int) quarter;
        }
    }

    /** Three scopes reusing one register with int, String and long. */
    public static int reuse(int n) {
        {
            int x = n;
            n = x + 1;
        }
        {
            String x = "s" + n;
            n = x.length();
        }
        {
            long x = n;
            n = (int) x;
        }
        return n;
    }

    /** Many simultaneously live locals so that registers are not reused. */
    public static long manyLocals(int seed) {
        int a = seed + 1;
        int b = a + 2;
        int c = b + 3;
        long d = c + 4L;
        long e = d + 5L;
        float f = e + 6f;
        double g = f + 7.0;
        String h = "h" + g;
        Object k = h;
        int[] m = {a, b, c};
        List<String> n = new ArrayList<>();
        n.add(h);
        Map<String, Integer> p = null;
        boolean q = p == null;
        char r = h.charAt(0);
        short t = (short) r;
        byte u = (byte) t;
        return a + b + c + d + e + (long) f + (long) g + k.hashCode() + m.length + n.size() + (q ? 1 : 0) + r + t + u;
    }

    /** Line numbers across if, loop, switch and try blocks, with multi-line expressions. */
    public static int lines(int x, int[] xs) {
        int y = x
                + 1
                + 2;
        if (y > 3) {
            y -= 3;
        } else {
            y += 3;
        }
        for (int v : xs) {
            y += v;
        }
        switch (y) {
            case 1:
                y = 10;
                break;
            default:
                y = 20;
        }
        try {
            y = y / xs.length;
        } catch (ArithmeticException e) {
            y = -1;
        }
        return y;
    }

    /** Instance method: this is a named local. */
    public void instance(int p) {
        int before = field;
        this.field = p + before;
    }

    /** A local declared but never assigned leaves no debug entry; one assigned late starts late. */
    public static int lateStart(int p) {
        int unused;
        int late;
        if (p > 0) {
            late = p;
        } else {
            late = -p;
        }
        return late;
    }

    /** Locals whose scope ends before the method does. */
    public static int earlyEnd(int p) {
        int result;
        {
            int tmp = p * 2;
            result = tmp + 1;
        }
        {
            int tmp2 = result * 3;
            result = tmp2 - 1;
        }
        return result;
    }

    /** Loop variables of several loops, each with its own scope. */
    public static int loops(int n) {
        int acc = 0;
        for (int i = 0; i < n; i++) {
            acc += i;
        }
        for (long j = n; j > 0; j--) {
            acc += (int) j;
        }
        int k = 0;
        while (k < n) {
            int step = k * 2;
            acc += step;
            k++;
        }
        return acc;
    }

    /** A local of a generic type gets a signature in the debug info. */
    public static int genericLocal(List<String> in) {
        List<List<String>> nested = new ArrayList<>();
        nested.add(in);
        Map<String, List<Integer>> table = null;
        return nested.size() + (table == null ? 0 : table.size());
    }

    /** Empty method: debug info with no positions beyond the prologue. */
    public static void empty() {
    }

    /** Synthetic accessor use and a lambda produce methods with no source lines of their own. */
    public static Runnable lambda(int captured) {
        return () -> System.out.println(captured);
    }
}
