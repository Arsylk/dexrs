package fx.java.statics;

/** Static values of every encoded kind, static and instance initializers, and non-final statics. */
public class Statics {

    // Compile-time constants: javac emits ConstantValue, d8 puts them into static_values.
    public static final boolean Z = true;
    public static final boolean Z_FALSE = false;
    public static final byte B = -8;
    public static final short S = -300;
    public static final char C = 'Q';
    public static final char C_MAX = '￿';
    public static final int I = 0x12345678;
    public static final int I_ZERO = 0;
    public static final long J = 0x123456789abcdefL;
    public static final long J_SMALL = -1L;
    public static final float F = 1.25f;
    public static final float F_NAN = Float.NaN;
    public static final double D = -2.5e10;
    public static final double D_INF = Double.POSITIVE_INFINITY;
    public static final String STR = "constant";
    public static final String STR_NUL = "\u0000";
    public static final String STR_EMPTY = "";
    public static final String FOLDED = STR + I + Z;

    // A reference field left at its default before an initialised one: the encoded static_values
    // array must spell out the default (VALUE_NULL) to reach the later field.
    public static Object NULL_FIRST;
    public static int AFTER_NULL = 5;
    public static long AFTER_NULL_WIDE = 6L;
    public static String AFTER_NULL_STR = "seven";

    // Values that need code in <clinit>.
    public static final Class<?> TYPE = String.class;
    public static final int[] ARRAY = {1, 2, 3};
    public static final String[] STRINGS = {"a", "b"};
    public static final Object OBJ = new Object();
    public static final long NOW = System.nanoTime();
    public static final Thread.State STATE = Thread.State.NEW;
    public static int[] copy;
    public static int counter;

    static {
        counter = I + 1;
        copy = ARRAY.clone();
        if (counter > 0) {
            counter += copy.length;
        }
    }

    // Non-final statics of every type, written and read through sput/sget.
    public static boolean z;
    public static byte b;
    public static short s;
    public static char c;
    public static int i;
    public static long j;
    public static float f;
    public static double d;
    public static Object o;
    public static String str;

    /** Interface constants: static final fields on an interface. */
    public interface Consts {
        int K = 10;
        String N = "n";
        long W = 1L << 40;
        Object SHARED = new Object();
    }

    // Instance initialisation: a final field assigned in every constructor, an initializer block.
    public final int inst;
    public int block;
    public String name = "default";

    {
        block = 7;
        name = name + "!";
    }

    public Statics() {
        inst = 1;
    }

    public Statics(int v) {
        this(v, "named");
    }

    public Statics(int v, String n) {
        inst = v;
        name = n;
    }

    /** Reads every constant: javac inlines the compile-time ones, the rest are sget. */
    public static double readAll() {
        return (Z ? 1 : 0) + (Z_FALSE ? 1 : 0) + B + S + C + C_MAX + I + I_ZERO + J + J_SMALL + F + F_NAN + D + D_INF
                + STR.length() + STR_NUL.length() + STR_EMPTY.length() + FOLDED.length()
                + (NULL_FIRST == null ? 0 : 1) + AFTER_NULL + AFTER_NULL_WIDE + AFTER_NULL_STR.length()
                + TYPE.hashCode() + ARRAY.length + STRINGS.length + OBJ.hashCode() + NOW + STATE.ordinal()
                + copy.length + counter + Consts.K + Consts.N.length() + Consts.W + Consts.SHARED.hashCode();
    }

    /** sput of every type. */
    public static void writeAll(Statics src) {
        z = src.inst > 0;
        b = (byte) src.inst;
        s = (short) src.inst;
        c = (char) src.inst;
        i = src.inst;
        j = src.inst;
        f = src.inst;
        d = src.inst;
        o = src;
        str = src.name;
        NULL_FIRST = src;
        AFTER_NULL++;
        counter = AFTER_NULL + copy[0];
    }

    /** sget of every type. */
    public static double readNonFinal() {
        return (z ? 1 : 0) + b + s + c + i + j + f + d + o.hashCode() + str.length();
    }
}
