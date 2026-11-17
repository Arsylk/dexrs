// dex-rs deobfuscation fixture, set forward (docs/DEOBF.md section 9); fixtures/src/deobf/README.md.
package fw;

/**
 * Forwarding wrappers, the obfuscators' shape that the jadx plugin marks for inlining
 * (Eval.markForwardingWrappers:731): static methods that pass their own parameters unchanged to
 * a callee. The build marks this class synthetic (the set's {@code synthetic} file), as those
 * obfuscators mark theirs; javac cannot. It has no static initialiser, so its initialisation is
 * init-pure. Referenced from Use and Neg, it is a unit of its own.
 */
public class W {
    /** The caller's builder gets the decoded text: inlined. */
    public static void wrap(int off, int len, StringBuilder sb) {
        sb.append(Dec.dec(off, len));
    }

    /**
     * The plugin's example, {@code sb.append(dec(a, b)).append(s)}. d8 --debug passes each
     * parameter once, so it is inlined there; d8 --release and R8 know that append returns its
     * receiver and use sb three times (two appends and the return), so section 9's "every
     * parameter used exactly once" does not hold and it stays a call there.
     */
    public static StringBuilder chain(int off, int len, StringBuilder sb, String s) {
        return sb.append(Dec.dec(off, len)).append(s);
    }

    /** Every parameter passed once as an argument; inlined. */
    public static String join(int off, int len, String s) {
        return Dec.cat(Dec.dec(off, len), s);
    }

    /** synchronized: inlining would drop the class's monitor, so it is not inlined. */
    public static synchronized void wrapSync(int off, int len, StringBuilder sb) {
        sb.append(Dec.dec(off, len));
    }

    /** Its callee reads Thread.getStackTrace: inlining would drop the frame, so it is not inlined. */
    public static void wrapStack(int off, int len, StringBuilder sb) {
        sb.append(Dec.byCaller(off, len));
    }
}
