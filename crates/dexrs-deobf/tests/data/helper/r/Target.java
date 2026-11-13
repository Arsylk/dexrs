package r;

/** The members DEOBF §8.1's checks are evaluated on. */
public class Target {
    public static int S = 11;
    public int f = 5;

    public Target() {}

    public Target(int f) {
        this.f = f;
    }

    private static int secret(int x) {
        return x * 2;
    }

    public static int twice(int x) {
        return x * 2;
    }

    public static long wide(long x) {
        return x + 1;
    }

    public int inst(int x) {
        return f + x;
    }

    public static int boom(int x) {
        if (x > 0) {
            throw new IllegalStateException();
        }
        return x;
    }

    protected static int prot(int x) {
        return x + 3;
    }
}
