package tf;

/** Shapes the control-flow tidy passes rewrite (docs/DECOMPILE.md §8.1). */
public class Flow {
    static int sink;
    boolean flag;
    int count;

    // Labeled blocks: javac's and d8's tail merging.
    static int nestedTail(int i, boolean g) {
        int r;
        if (i != 90 && i != 270 || g) {
            r = 1;
        } else {
            r = 2;
        }
        return r + i;
    }

    static int chain(int a, int b, int c) {
        int r;
        if (a > 0) {
            r = 10;
        } else if (b > 0) {
            r = 20;
        } else if (c > 0) {
            r = 30;
        } else {
            r = 40;
        }
        sink = r;
        return r * 2;
    }

    static String select(Object o, boolean main) {
        String s;
        if (main && o instanceof String) {
            s = (String) o;
        } else {
            s = "default";
        }
        return s.trim();
    }

    static int copiedTail(int x, int y) {
        int r = 0;
        if (x > 0) {
            sink++;
            if (y > 0) {
                r = x + y;
                return r;
            }
        }
        r = x - y;
        sink += r;
        return r;
    }

    // Guard clauses.
    static int guard(int x) {
        if (x < 0) {
            throw new IllegalArgumentException("negative " + x);
        } else {
            int y = x * 2;
            sink = y;
            return y + 1;
        }
    }

    static int elseAfterReturn(int x) {
        if (x == 0) {
            return -1;
        } else {
            int y = 100 / x;
            return y + x;
        }
    }

    // Loop conditions.
    static int leading(int n) {
        int i = 0;
        int s = 0;
        while (true) {
            if (i >= n) {
                break;
            }
            s += i;
            i++;
        }
        return s;
    }

    static int trailing(int n) {
        int s = 0;
        int i = n;
        do {
            s += i;
            i--;
        } while (i > 0);
        return s;
    }

    static int withContinue(int n) {
        int s = 0;
        int i = 0;
        while (true) {
            i++;
            if (i % 3 == 0) {
                continue;
            }
            s += i;
            if (i >= n) {
                break;
            }
        }
        return s;
    }

    // Boolean values.
    static boolean isRight(int deg) {
        if (deg == 90 || deg == 270) {
            return true;
        }
        return false;
    }

    static boolean notBoth(boolean a, boolean b) {
        if (a && b) {
            return false;
        } else {
            return true;
        }
    }

    void setFlag(int x) {
        if (x > 3) {
            flag = true;
        } else {
            flag = false;
        }
    }

    static Boolean boxed(Boolean b) {
        if (b) {
            return true;
        }
        return false;
    }

    // Negations.
    static int negated(int a, int b) {
        int r;
        if (!(a < b)) {
            r = a - b;
        } else {
            r = b - a;
        }
        return r;
    }

    // Trailing return.
    void bump(int by) {
        if (by > 0) {
            count += by;
            return;
        }
        count--;
    }

    // Redundant copies: a variable read in a handler, copied before every throwing call.
    static int copies(int[] a, int k) {
        int last = -1;
        int cur = k;
        try {
            last = cur;
            cur = a[0] + k;
            last = cur;
            cur = cur / a[1];
            last = cur;
            cur = cur + a[2];
        } catch (RuntimeException e) {
            return last;
        }
        return cur;
    }

    // A tail inside a try: the handler would see a copy.
    static int tailInTry(int[] a, int i) {
        int r = 0;
        try {
            if (a[i] > 0) {
                if (a[i + 1] > 0) {
                    r = 1;
                    return r;
                }
            }
            r = a[i + 2];
        } catch (ArrayIndexOutOfBoundsException e) {
            r = -r - 1;
        }
        return r;
    }

    static double nan(double a, double b) {
        if (!(a < b)) {
            return a;
        }
        return b;
    }
}
