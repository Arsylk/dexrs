package fx.java.conditions;

/** Every conditional branch form, ternaries, short-circuit logic and nesting. */
public class Conditions {

    public boolean flag;
    public static boolean sflag;

    /** if-eq / if-ne. */
    public static int ifEq(int a, int b) {
        if (a == b) {
            return 1;
        }
        return 0;
    }

    public static int ifNe(int a, int b) {
        if (a != b) {
            return 1;
        }
        return 0;
    }

    /** if-lt / if-ge. */
    public static int ifLt(int a, int b) {
        if (a < b) {
            return 1;
        }
        return 0;
    }

    public static int ifGe(int a, int b) {
        if (a >= b) {
            return 1;
        }
        return 0;
    }

    /** if-gt / if-le. */
    public static int ifGt(int a, int b) {
        if (a > b) {
            return 1;
        }
        return 0;
    }

    public static int ifLe(int a, int b) {
        if (a <= b) {
            return 1;
        }
        return 0;
    }

    /** if-eqz / if-nez on ints. */
    public static int ifEqz(int a) {
        if (a == 0) {
            return 1;
        }
        return 0;
    }

    public static int ifNez(int a) {
        if (a != 0) {
            return 1;
        }
        return 0;
    }

    /** if-ltz / if-gez / if-gtz / if-lez. */
    public static int ifLtz(int a) {
        if (a < 0) {
            return 1;
        }
        return 0;
    }

    public static int ifGez(int a) {
        if (a >= 0) {
            return 1;
        }
        return 0;
    }

    public static int ifGtz(int a) {
        if (a > 0) {
            return 1;
        }
        return 0;
    }

    public static int ifLez(int a) {
        if (a <= 0) {
            return 1;
        }
        return 0;
    }

    /** Null checks use if-eqz / if-nez on a reference register. */
    public static boolean isNull(Object o) {
        return o == null;
    }

    public static boolean notNull(Object o) {
        return o != null;
    }

    /** Reference equality. */
    public static boolean same(Object a, Object b) {
        return a == b;
    }

    /** Boolean conditions, fields and negation. */
    public int booleans(boolean b) {
        if (b) {
            return 1;
        }
        if (!flag) {
            return 2;
        }
        if (sflag) {
            return 3;
        }
        return 0;
    }

    /** Ternary on ints. */
    public static int max(int a, int b) {
        return a > b ? a : b;
    }

    /** Ternary on references. */
    public static String pick(boolean f, String a, String b) {
        return f ? a : b;
    }

    /** Nested ternaries. */
    public static int sign(int a) {
        return a < 0 ? -1 : (a == 0 ? 0 : 1);
    }

    /** Ternary feeding an argument and a wide value. */
    public static long ternaryWide(boolean f, long a, long b) {
        return Math.max(f ? a : b, f ? b : a);
    }

    /** Short-circuit and. */
    public static boolean and(int a, int b) {
        return a > 0 && b > 0;
    }

    /** Short-circuit or. */
    public static boolean or(int a, int b) {
        return a > 0 || b > 0;
    }

    /** Short circuit guarding a dereference. */
    public static int guarded(String s, int n) {
        if (s != null && s.length() > n) {
            return 1;
        }
        if (s == null || s.isEmpty()) {
            return 2;
        }
        return 3;
    }

    /** Mixed and/or with negation. */
    public static int mixed(boolean a, boolean b, boolean c) {
        if ((a && b) || (!a && c)) {
            return 1;
        }
        if (a || (b && !c) || (!b && c)) {
            return 2;
        }
        return 0;
    }

    /** Non-short-circuit boolean operators are plain int ops. */
    public static boolean eager(boolean a, boolean b, boolean c) {
        return (a & b) | (b ^ c);
    }

    /** Comparison of two comparisons. */
    public static boolean compareCompares(int a, int b, int c) {
        return (a < b) == (b < c);
    }

    /** Nested if/else chains. */
    public static int nested(int a, int b, int c) {
        if (a > 0) {
            if (b > 0) {
                if (c > 0) {
                    return 7;
                } else {
                    return 6;
                }
            } else {
                return 4;
            }
        } else if (b > 0) {
            return 2;
        } else {
            if (c > 0) {
                return 1;
            }
            return 0;
        }
    }

    /** else-if ladder. */
    public static String bucket(int x) {
        if (x < 10) {
            return "small";
        } else if (x < 100) {
            return "medium";
        } else if (x < 1000) {
            return "large";
        } else {
            return "huge";
        }
    }

    /** Conditions on long values go through cmp-long. */
    public static int compareLong(long a, long b) {
        if (a < b) {
            return -1;
        } else if (a > b) {
            return 1;
        }
        return 0;
    }

    /** Conditions on floats go through cmpl/cmpg-float. */
    public static int compareFloat(float a, float b) {
        if (a < b) {
            return -1;
        } else if (a > b) {
            return 1;
        } else if (a == b) {
            return 0;
        }
        return 2;
    }

    /** Conditions on doubles go through cmpl/cmpg-double. */
    public static int compareDouble(double a, double b) {
        if (a <= b) {
            return -1;
        } else if (a >= b) {
            return 1;
        }
        return 2;
    }

    /** Condition on a char and a byte (int comparisons after widening). */
    public static boolean narrow(char c, byte b) {
        return c > b && c != 'x';
    }

    /** Boolean result assigned then branched on. */
    public static int viaLocal(int a, int b) {
        boolean lt = a < b;
        boolean eq = a == b;
        int r = 0;
        if (lt) {
            r += 1;
        }
        if (eq) {
            r += 2;
        }
        if (!lt && !eq) {
            r += 4;
        }
        return r;
    }

    /** Condition inside an expression statement with side effects. */
    public static int sideEffects(int[] counter, boolean a, boolean b) {
        if (a && counter[0]++ > 0) {
            return 1;
        }
        if (b || counter[1]-- < 0) {
            return 2;
        }
        return 0;
    }

    /** instanceof as a condition, with a cast in the branch. */
    public static int typeTest(Object o) {
        if (o instanceof String) {
            return ((String) o).length();
        } else if (o instanceof Integer) {
            return (Integer) o;
        }
        return -1;
    }
}
