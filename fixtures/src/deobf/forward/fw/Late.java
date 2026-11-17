// dex-rs deobfuscation fixture, set forward (docs/DEOBF.md section 9); fixtures/src/deobf/README.md.
package fw;

/**
 * A forwarding wrapper whose class has an observable static initialiser (it adds to
 * {@link Neg#log}), so its initialisation is not init-pure: inlining a call of {@link #join}
 * would skip the initialisation the call starts, unless an access that initialises the class
 * dominates the call (docs/DEOBF.md section 9, the last condition). The build marks the class
 * synthetic. Referenced from Use and Neg, it is a unit of its own.
 */
public class Late {
    static {
        Neg.log = Neg.log + "Late;";
    }

    /** Initialises the class. */
    public static void touch() {
    }

    /** Every parameter passed once as an argument. */
    public static String join(int off, int len, String s) {
        return Dec.cat(Dec.dec(off, len), s);
    }
}
