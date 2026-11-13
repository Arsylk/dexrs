package g;

/** Statics a seeded simulation (DEOBF §4.5) gives values, and methods that use them. */
public class Seed {
    static byte[] T;
    static String S;
    static Object O;

    /** Stores into the seeded table: refused, the table is read-only. */
    public static void poke() {
        T[0] = 1;
    }

    /** Reads the seeded table and string. */
    public static int read() {
        return T[0] + S.length();
    }
}
