// dex-rs deobfuscation fixture, set forward (docs/DEOBF.md section 9); fixtures/src/deobf/README.md.
package fw;

/**
 * The decoders the wrappers forward to. {@link #dec} is pure: the stage's evaluator runs it, so
 * a call whose two ints are constant folds. {@link #byCaller} keys its text on the class of the
 * method that called it, read from the stack: a wrapper that forwards to it must keep its frame
 * (docs/DEOBF.md section 9, the caller-observing condition).
 */
public final class Dec {
    /** The encoded texts: forwarded, joined, touched, synced, guarded and uninit XOR 0x2A, stacked XOR 4. */
    private static final String POOL = "LEX]KXNON@ECDON^E_IBONYSDIONwpegoa`M_KXNON_DCDC^";

    private Dec() {
    }

    /** The {@code len} chars of the pool at {@code off}, each XOR 0x2A. */
    static String dec(int off, int len) {
        if (off < 0 || len < 0 || len > POOL.length() - off) {
            throw new IllegalArgumentException("range");
        }
        char[] c = new char[len];
        for (int i = 0; i < len; i++) {
            c[i] = (char) (POOL.charAt(off + i) ^ 0x2A);
        }
        return new String(c);
    }

    /**
     * The {@code len} chars of the pool at {@code off}, each XOR the length of the name of the
     * class whose method called this one's caller ({@code fw.W}, 4, through
     * {@link W#wrapStack}): inlining the wrapper would key it on the wrapper's caller instead.
     */
    static String byCaller(int off, int len) {
        if (off < 0 || len < 0 || len > POOL.length() - off) {
            throw new IllegalArgumentException("range");
        }
        StackTraceElement[] frames = Thread.currentThread().getStackTrace();
        int key = frames.length > 2 ? frames[2].getClassName().length() : 0;
        char[] c = new char[len];
        for (int i = 0; i < len; i++) {
            c[i] = (char) (POOL.charAt(off + i) ^ key);
        }
        return new String(c);
    }

    /** {@code a} followed by {@code b}. */
    static String cat(String a, String b) {
        return a.concat(b);
    }
}
