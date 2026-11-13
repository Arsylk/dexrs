package tx;

/**
 * Large array creations that the widened array initialisers pass must not pay for when no
 * element store follows them (a fold of more than 65,536 elements never happens): a static
 * stored in a branch of the static block, fields of `this` in constructors, a local published
 * into another local, and a static field initialiser whose static block stores two elements.
 * Each top-level class is its own unit with a few loops beside the creation, so that a unit
 * whose idiom budget ran out shows in the tiers. Nothing here runs: Shapes.main never loads
 * these classes.
 */
public class Big {
    static int[] table;
    static int mode;
    int[] cells;
    int k;

    static {
        mode = Integer.getInteger("tx.mode", 0);
        if (mode > 3) {
            table = new int[0x7FFFFFF0];
        }
    }

    Big(int k) {
        this.k = k;
        if (k > 100) {
            cells = new int[k];
        }
    }

    int sum(int x) {
        int s = 0;
        for (int i = 0; i < x; i++) {
            s += i;
        }
        return s;
    }

    String upper(String t) {
        StringBuilder sb = new StringBuilder();
        for (char ch : t.toCharArray()) {
            sb.append(Character.toUpperCase(ch));
        }
        return sb.toString();
    }
}

/** Fields of `this` created in constructors: 32 MiB, 10 MiB and 65,536 bytes, never filled. */
class BigCtor {
    int n;
    byte[] buf;

    BigCtor(int n) {
        this.n = n;
        this.buf = new byte[1 << 25];
    }

    BigCtor(int n, int m) {
        this.n = n + m;
        this.buf = new byte[5 << 21];
    }

    BigCtor() {
        this.n = 1;
        this.buf = new byte[65536];
    }

    int sum(int x) {
        int s = 0;
        for (int i = 0; i < x; i++) {
            s += i * n;
        }
        return s;
    }
}

/** A large local array published into another local before any element store. */
class BigLocal {
    int[] pick(boolean c) {
        int[] tmp = new int[0x7FFFFFF0];
        int[] r = tmp;
        if (c) {
            return r;
        }
        return null;
    }

    int sum(int x) {
        int s = 0;
        for (int i = 0; i < x; i++) {
            s += i;
        }
        return s;
    }
}

/** A static field initialiser of 50,000,000 elements, two of them stored by the static block. */
class BigFill {
    static int[] big = new int[50000000];

    static {
        big[0] = 1;
        big[1] = 2;
    }

    static int sum(int x) {
        int s = 0;
        for (int i = 0; i < x; i++) {
            s += big[i & 1];
        }
        return s;
    }
}
