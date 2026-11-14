// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package ri;

/** A class whose static initialiser has an effect the oracle observes: it counts in {@link Use#log}. */
public final class Target {
    /** Not a constant variable: reading it initialises the class. */
    public static final int K = Use.mark(1);

    /** 7. */
    public int value() {
        return 7;
    }
}
