package fx.java.arith;

/** Every int, long, float and double operator, in the forms that select distinct Dalvik opcodes. */
public class Arith {

    /** Two-register int binops: add-int, sub-int, mul-int, div-int, rem-int, and/or/xor-int, shl/shr/ushr-int. */
    public static int intBinary(int a, int b) {
        int add = a + b;
        int sub = a - b;
        int mul = a * b;
        int div = a / b;
        int rem = a % b;
        int and = a & b;
        int or = a | b;
        int xor = a ^ b;
        int shl = a << b;
        int shr = a >> b;
        int ushr = a >>> b;
        return add ^ sub ^ mul ^ div ^ rem ^ and ^ or ^ xor ^ shl ^ shr ^ ushr;
    }

    /** Compound assignment keeps the destination in the first source register: the /2addr forms. */
    public static int intTwoAddr(int a, int b) {
        a += b;
        a -= b;
        a *= b;
        a /= b;
        a %= b;
        a &= b;
        a |= b;
        a ^= b;
        a <<= b;
        a >>= b;
        a >>>= b;
        return a;
    }

    /** Literals that fit in a signed byte: the /lit8 forms, including rsub-int/lit8 for 7 - a. */
    public static int intLit8(int a) {
        int add = a + 7;
        int sub = a - 7;
        int rsub = 7 - a;
        int mul = a * 7;
        int div = a / 7;
        int rem = a % 7;
        int and = a & 0x7f;
        int or = a | 0x10;
        int xor = a ^ 0x55;
        int shl = a << 3;
        int shr = a >> 3;
        int ushr = a >>> 3;
        int neg = a + (-128);
        return add ^ sub ^ rsub ^ mul ^ div ^ rem ^ and ^ or ^ xor ^ shl ^ shr ^ ushr ^ neg;
    }

    /** Literals that fit in a signed short but not a byte: the /lit16 forms and rsub-int. */
    public static int intLit16(int a) {
        int add = a + 1000;
        int sub = a - 1000;
        int rsub = 1000 - a;
        int mul = a * 1000;
        int div = a / 1000;
        int rem = a % 1000;
        int and = a & 0x7fff;
        int or = a | 0x1000;
        int xor = a ^ 0x5555;
        int min = a + (-32768);
        return add ^ sub ^ rsub ^ mul ^ div ^ rem ^ and ^ or ^ xor ^ min;
    }

    /** Literals too large for /lit16 need a const into a register followed by a plain binop. */
    public static int intLargeLiteral(int a) {
        int add = a + 100000;
        int mul = a * 0x12345678;
        int and = a & 0x7fff0000;
        int rsub = 1000000 - a;
        int max = a + Integer.MAX_VALUE;
        int min = a - Integer.MIN_VALUE;
        return add ^ mul ^ and ^ rsub ^ max ^ min;
    }

    /** Increment and decrement are add-int/lit8 with 1 and -1. */
    public static int incDec(int a) {
        a++;
        a--;
        ++a;
        --a;
        a += 1;
        a -= 1;
        return a;
    }

    /** neg-int and not-int. */
    public static int intUnary(int a) {
        int neg = -a;
        int not = ~a;
        return neg ^ not;
    }

    /** Two-register long binops; the shift amount is an int. */
    public static long longBinary(long a, long b, int s) {
        long add = a + b;
        long sub = a - b;
        long mul = a * b;
        long div = a / b;
        long rem = a % b;
        long and = a & b;
        long or = a | b;
        long xor = a ^ b;
        long shl = a << s;
        long shr = a >> s;
        long ushr = a >>> s;
        return add ^ sub ^ mul ^ div ^ rem ^ and ^ or ^ xor ^ shl ^ shr ^ ushr;
    }

    /** The /2addr long forms. */
    public static long longTwoAddr(long a, long b, int s) {
        a += b;
        a -= b;
        a *= b;
        a /= b;
        a %= b;
        a &= b;
        a |= b;
        a ^= b;
        a <<= s;
        a >>= s;
        a >>>= s;
        return a;
    }

    /** Long literals of every width: const-wide/16, const-wide/32, const-wide, const-wide/high16. */
    public static long longLiterals(long a) {
        long small = a + 7L;
        long medium = a * 100000L;
        long high = a | 0x4000000000000000L;
        long full = a ^ 0x123456789abcdefL;
        long negative = a - (-1L);
        return small ^ medium ^ high ^ full ^ negative;
    }

    /** neg-long and not-long. */
    public static long longUnary(long a) {
        long neg = -a;
        long not = ~a;
        return neg ^ not;
    }

    /** add/sub/mul/div/rem-float, neg-float, and the /2addr forms. */
    public static float floatOps(float a, float b) {
        float add = a + b;
        float sub = a - b;
        float mul = a * b;
        float div = a / b;
        float rem = a % b;
        float neg = -a;
        float acc = add;
        acc += sub;
        acc -= mul;
        acc *= div;
        acc /= rem;
        acc %= neg;
        return acc + 1.5f;
    }

    /** add/sub/mul/div/rem-double, neg-double, and the /2addr forms. */
    public static double doubleOps(double a, double b) {
        double add = a + b;
        double sub = a - b;
        double mul = a * b;
        double div = a / b;
        double rem = a % b;
        double neg = -a;
        double acc = add;
        acc += sub;
        acc -= mul;
        acc *= div;
        acc /= rem;
        acc %= neg;
        return acc + 2.5;
    }

    /** cmp-long followed by if-* on the result. */
    public static int compareLong(long a, long b) {
        if (a < b) {
            return -1;
        }
        if (a > b) {
            return 1;
        }
        if (a == b) {
            return 0;
        }
        return 2;
    }

    /** Less-than uses cmpg-float, greater-than uses cmpl-float (NaN ordering). */
    public static int compareFloat(float a, float b) {
        if (a < b) {
            return -1;
        }
        if (a > b) {
            return 1;
        }
        if (a <= b && a >= b) {
            return 0;
        }
        return 2;
    }

    /** Less-than uses cmpg-double, greater-than uses cmpl-double. */
    public static int compareDouble(double a, double b) {
        if (a < b) {
            return -1;
        }
        if (a > b) {
            return 1;
        }
        if (a <= b && a >= b) {
            return 0;
        }
        return 2;
    }

    /** Comparison results used as values rather than branch conditions. */
    public static boolean[] comparisonsAsValues(long l, long m, float f, float g, double d, double e) {
        return new boolean[] {l < m, l >= m, f < g, f > g, d <= e, d != e};
    }

    /** Mixed-width expression: int operands promoted to long and double. */
    public static double mixedWidths(int a, long b, float c, double d) {
        long ab = a * b;
        float ac = a * c;
        double bd = b * d;
        return ab + ac + bd + (a / 3.0);
    }

    /** Shifts whose amount is a literal beyond 31 (masked by the VM) and a negative literal. */
    public static int shiftEdges(int a, long b) {
        int wrapped = a << 33;
        int negative = a >> -1;
        long wide = b >>> 65;
        return wrapped ^ negative ^ (int) wide;
    }

    /** Division and remainder by constants that are powers of two stay as div-int/rem-int in Dalvik. */
    public static int powersOfTwo(int a) {
        return a / 8 + a % 16 + a / 1024 + a % 65536;
    }
}
