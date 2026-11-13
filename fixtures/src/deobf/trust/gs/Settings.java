// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package gs;

/**
 * A model class gson-style binding fills ({@link Binder}), which also holds a key table. The
 * binder's write may reach every field of {@code Bean} and its subclasses, this table included
 * (docs/DEOBF.md section 4.3); only trust-statics sets that aside (section 4.1 (a), (b)).
 */
public class Settings extends Bean {
    static long[] K = new long[3];

    static {
        K[0] = 1541414608L;
        K[1] = 1927885689L;
        K[2] = 1398157338L;
    }

    public String host;

    public int port;
}
