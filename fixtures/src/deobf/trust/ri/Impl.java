// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package ri;

/**
 * An implementation of {@link Iface} whose own static initialiser adds to {@link Use#log}, so
 * that the evaluator builds no instance of it and the reflective calls on one are decided by
 * de-indirection rather than folded.
 */
public final class Impl implements Iface {
    /** Not a constant variable. */
    static final int Z = Use.mark(1000);

    /** 5. */
    @Override
    public int get() {
        return 5;
    }
}
