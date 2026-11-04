package fx.java.arrays;

/** Array creation, initialisation and element access for every element type. */
public class Arrays {

    /** new-array for every primitive element type and for references. */
    public static Object[] newArrays(int n) {
        boolean[] z = new boolean[n];
        byte[] b = new byte[n];
        char[] c = new char[n];
        short[] s = new short[n];
        int[] i = new int[n];
        long[] j = new long[n];
        float[] f = new float[n];
        double[] d = new double[n];
        String[] str = new String[n];
        Object[] obj = new Object[n];
        int[][] ii = new int[n][];
        return new Object[] {z, b, c, s, i, j, f, d, str, obj, ii};
    }

    /** Non-constant int elements: filled-new-array. */
    public static int[] filledNewArray(int a, int b, int c) {
        return new int[] {a, b, c};
    }

    /** Non-constant reference elements with five registers. */
    public static Object[] filledNewArrayFive(Object a, Object b, Object c, Object d, Object e) {
        return new Object[] {a, b, c, d, e};
    }

    /** More than five non-constant elements: filled-new-array/range. */
    public static int[] filledNewArrayRange(int a, int b, int c, int d, int e, int f, int g) {
        return new int[] {a, b, c, d, e, f, g};
    }

    /** A single-element array. */
    public static String[] single(String s) {
        return new String[] {s};
    }

    /** Constant boolean elements: fill-array-data with 1-byte elements. */
    public static boolean[] fillBooleans() {
        return new boolean[] {true, false, true, true, false};
    }

    /** Constant byte elements: fill-array-data with 1-byte elements and an odd count. */
    public static byte[] fillBytes() {
        return new byte[] {1, -2, 3, Byte.MAX_VALUE, Byte.MIN_VALUE, 0, 42};
    }

    /** Constant char elements: fill-array-data with 2-byte elements. */
    public static char[] fillChars() {
        return new char[] {'a', 'b', 'ሴ', '￿', '\u0000'};
    }

    /** Constant short elements: fill-array-data with 2-byte elements. */
    public static short[] fillShorts() {
        return new short[] {1, -2, 300, Short.MAX_VALUE, Short.MIN_VALUE, 7};
    }

    /** Constant int elements: fill-array-data with 4-byte elements. */
    public static int[] fillInts() {
        return new int[] {1, 2, 3, Integer.MAX_VALUE, Integer.MIN_VALUE, -1, 0x12345678};
    }

    /** Constant float elements: fill-array-data with 4-byte elements. */
    public static float[] fillFloats() {
        return new float[] {1.5f, -2.25f, 0f, Float.NaN, Float.POSITIVE_INFINITY};
    }

    /** Constant long elements: fill-array-data with 8-byte elements. */
    public static long[] fillLongs() {
        return new long[] {1L, 2L, Long.MAX_VALUE, Long.MIN_VALUE, -1L, 0x123456789abcdefL, 0L};
    }

    /** Constant double elements: fill-array-data with 8-byte elements. */
    public static double[] fillDoubles() {
        return new double[] {1.5, -2.25, Double.NaN, Double.NEGATIVE_INFINITY, 1e300};
    }

    /** A large constant table. */
    public static int[] fillLargeTable() {
        return new int[] {
            0, 1, 1, 2, 3, 5, 8, 13, 21, 34, 55, 89, 144, 233, 377, 610,
            987, 1597, 2584, 4181, 6765, 10946, 17711, 28657, 46368, 75025,
        };
    }

    /** Multi-dimensional creation with runtime dimensions. */
    public static int[][] multi(int a, int b) {
        return new int[a][b];
    }

    /** Three dimensions, all constant. */
    public static long[][][] multiThree() {
        return new long[2][3][4];
    }

    /** Only the outer dimension given. */
    public static String[][] jagged(int n) {
        String[][] out = new String[n][];
        for (int i = 0; i < n; i++) {
            out[i] = new String[i + 1];
        }
        return out;
    }

    /** Nested array initialiser. */
    public static int[][] nestedInitialiser(int x) {
        return new int[][] {{1, 2}, {x, 4}, {}};
    }

    /** array-length and aget/aput on int arrays. */
    public static int sumAndDouble(int[] arr) {
        int sum = 0;
        for (int i = 0; i < arr.length; i++) {
            sum += arr[i];
            arr[i] = arr[i] * 2;
        }
        return sum;
    }

    /** aget-boolean / aput-boolean. */
    public static boolean flipBooleans(boolean[] arr, int i) {
        boolean old = arr[i];
        arr[i] = !old;
        return old;
    }

    /** aget-byte / aput-byte. */
    public static byte swapBytes(byte[] arr, int i, int j) {
        byte t = arr[i];
        arr[i] = arr[j];
        arr[j] = t;
        return t;
    }

    /** aget-char / aput-char. */
    public static char upperChar(char[] arr, int i) {
        char c = arr[i];
        arr[i] = Character.toUpperCase(c);
        return c;
    }

    /** aget-short / aput-short. */
    public static short negateShort(short[] arr, int i) {
        short s = arr[i];
        arr[i] = (short) -s;
        return s;
    }

    /** aget-wide / aput-wide on long arrays. */
    public static long accumulateLong(long[] arr, long v) {
        arr[0] += v;
        arr[1] = arr[0] * 2L;
        return arr[1];
    }

    /** aget-wide / aput-wide on double arrays. */
    public static double accumulateDouble(double[] arr, double v) {
        arr[0] += v;
        arr[1] = arr[0] / 2.0;
        return arr[1];
    }

    /** aget / aput on float arrays (32-bit, same opcodes as int). */
    public static float scaleFloat(float[] arr, int i, float k) {
        float old = arr[i];
        arr[i] = old * k;
        return old;
    }

    /** aget-object / aput-object, including nested arrays. */
    public static String firstOfLast(String[][] grid, String replacement) {
        String[] last = grid[grid.length - 1];
        String first = last[0];
        last[0] = replacement;
        grid[0] = last;
        return first;
    }

    /** Enhanced for over an array. */
    public static int countNonNull(Object[] arr) {
        int n = 0;
        for (Object o : arr) {
            if (o != null) {
                n++;
            }
        }
        return n;
    }

    /** Array clone, System.arraycopy and java.util.Arrays helpers. */
    public static int[] copyAndSort(int[] src) {
        int[] copy = src.clone();
        int[] dst = new int[src.length + 1];
        System.arraycopy(copy, 0, dst, 1, copy.length);
        java.util.Arrays.sort(dst);
        return dst;
    }

    /** Arrays as Object and back. */
    public static int lengthOfAny(Object o) {
        if (o instanceof int[]) {
            return ((int[]) o).length;
        }
        if (o instanceof Object[]) {
            return ((Object[]) o).length;
        }
        return -1;
    }

    /** Varargs receives an array. */
    public static int varargsLength(int... xs) {
        return xs.length;
    }
}
