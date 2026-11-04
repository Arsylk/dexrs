package fx.java.types;

/** Primitive widths, every conversion opcode, instanceof, check-cast and class literals. */
public class Types {

    public byte b;
    public short s;
    public char c;
    public boolean z;
    public int i;
    public long l;
    public float f;
    public double d;
    public Object o;
    public String str;
    public int[] ia;
    public long[][] la;

    public static byte sb;
    public static short ss;
    public static char sc;
    public static boolean sz;
    public static int si;
    public static long sl;
    public static float sf;
    public static double sd;
    public static Object so;

    /** iget/iput of every width. */
    public void copyInstance(Types other) {
        b = other.b;
        s = other.s;
        c = other.c;
        z = other.z;
        i = other.i;
        l = other.l;
        f = other.f;
        d = other.d;
        o = other.o;
        str = other.str;
        ia = other.ia;
        la = other.la;
    }

    /** sget/sput of every width. */
    public static void copyStatic(Types from) {
        sb = from.b;
        ss = from.s;
        sc = from.c;
        sz = from.z;
        si = from.i;
        sl = from.l;
        sf = from.f;
        sd = from.d;
        so = from.o;
        from.b = sb;
        from.s = ss;
        from.c = sc;
        from.z = sz;
        from.i = si;
        from.l = sl;
        from.f = sf;
        from.d = sd;
        from.o = so;
    }

    /** int-to-byte, int-to-char, int-to-short. */
    public static int narrowInt(int x) {
        byte b = (byte) x;
        char c = (char) x;
        short s = (short) x;
        return b + c + s;
    }

    /** int-to-long, int-to-float, int-to-double. */
    public static double widenInt(int x) {
        long l = x;
        float f = x;
        double d = x;
        return l + f + d;
    }

    /** long-to-int, long-to-float, long-to-double. */
    public static double fromLong(long x) {
        int i = (int) x;
        float f = x;
        double d = x;
        return i + f + d;
    }

    /** float-to-int, float-to-long, float-to-double. */
    public static double fromFloat(float x) {
        int i = (int) x;
        long l = (long) x;
        double d = x;
        return i + l + d;
    }

    /** double-to-int, double-to-long, double-to-float. */
    public static double fromDouble(double x) {
        int i = (int) x;
        long l = (long) x;
        float f = (float) x;
        return i + l + f;
    }

    /** Chains of conversions. */
    public static byte chain(double x) {
        return (byte) (int) (long) (float) x;
    }

    /** Implicit widening in arithmetic and assignment. */
    public static long implicit(byte b, short s, char c, int i, float f) {
        long l = b;
        l += s;
        l += c;
        double d = i * f;
        return l + (long) d;
    }

    /** Arithmetic on narrow types is int arithmetic followed by a narrowing conversion. */
    public static byte byteOps(byte a, byte b) {
        byte sum = (byte) (a + b);
        byte and = (byte) (a & b);
        return (byte) (sum ^ and);
    }

    public static short shortOps(short a, short b) {
        return (short) (a * b - (a >> 1));
    }

    public static char charOps(char a, char b) {
        char next = (char) (a + 1);
        return (char) (next + b + Character.toUpperCase(a));
    }

    /** Compound assignment on narrow fields includes the implicit cast. */
    public void compoundNarrow(int x) {
        b += x;
        s -= x;
        c *= 2;
        i <<= x;
        l |= x;
        f /= x;
        d %= x;
    }

    /** Boolean operators on booleans are int operations. */
    public static boolean boolOps(boolean a, boolean b) {
        boolean and = a & b;
        boolean or = a | b;
        boolean xor = a ^ b;
        boolean not = !a;
        return and | (or & xor) | not;
    }

    /** instance-of with a class, an interface and an array type. */
    public static int instanceTests(Object o) {
        int r = 0;
        if (o instanceof String) {
            r |= 1;
        }
        if (o instanceof CharSequence) {
            r |= 2;
        }
        if (o instanceof int[]) {
            r |= 4;
        }
        if (o instanceof Object[]) {
            r |= 8;
        }
        if (o instanceof Types) {
            r |= 16;
        }
        return r;
    }

    /** check-cast to a class, an interface, a primitive array and an object array. */
    public static int casts(Object o, Object p, Object q, Object r) {
        String s = (String) o;
        CharSequence cs = (CharSequence) p;
        int[] ints = (int[]) q;
        String[] strs = (String[]) r;
        return s.length() + cs.length() + ints.length + strs.length;
    }

    /** Class literals: primitives are static fields, everything else is const-class. */
    public static Class<?>[] classLiterals() {
        return new Class<?>[] {
            int.class, long.class, boolean.class, void.class, String.class, int[].class, Types[].class,
            Types.class, Object.class, long[][].class, Runnable.class,
        };
    }

    /** Wide values in odd register positions. */
    public static long oddPairs(int a, long b, int c, double d, long e) {
        long r = b + e;
        double q = d * 2;
        int t = a + c;
        long u = r + (long) q;
        return u + t;
    }

    /** Several wide locals interleaved with narrow ones. */
    public static double interleaved(int a, long b, int c, double d) {
        int x = a + 1;
        long y = b + x;
        int w = c + 2;
        double v = d + w;
        long k = y * w;
        return v + k + x;
    }

    /** Boxing and unboxing of every primitive. */
    public static Object[] boxAll(boolean z, byte b, char c, short s, int i, long l, float f, double d) {
        return new Object[] {z, b, c, s, i, l, f, d};
    }

    public static double unboxAll(Boolean z, Byte b, Character c, Short s, Integer i, Long l, Float f, Double d) {
        return (z ? 1 : 0) + b + c + s + i + l + f + d;
    }

    /** Array covariance and Object parameters. */
    public static Object[] covariant(String[] xs) {
        Object[] os = xs;
        return os;
    }

    /** Null constants of reference types. */
    public static String nulls(boolean f) {
        String s = null;
        Object o = f ? null : s;
        return o == null ? "null" : s;
    }

    /** Unsigned-style operations on narrow types. */
    public static int unsigned(byte b, char c, short s) {
        return (b & 0xff) + c + (s & 0xffff);
    }

    /** Integer.MIN_VALUE and -0.0 and NaN constants in registers. */
    public static double specials(int x) {
        int min = Integer.MIN_VALUE;
        double negZero = -0.0;
        float nan = Float.NaN;
        return min + negZero + nan + x;
    }
}
