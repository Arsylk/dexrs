// dex-rs deobfuscation fixture, set forward (docs/DEOBF.md section 9); fixtures/src/deobf/README.md.
package fw;

/**
 * Calls of forwarding wrappers that the stage inlines (docs/DEOBF.md section 9): the constants of
 * the call fold once the wrapper's body is in the caller, although the call itself, whose other
 * arguments are not constant, does not.
 */
public final class Use {
    private Use() {
    }

    /** {@code sb.append("forwarded")} once {@link W#wrap} is inlined. */
    public static String inlined(String s) {
        StringBuilder sb = new StringBuilder();
        W.wrap(0, 9, sb);
        sb.append(s);
        return sb.toString();
    }

    /** The plugin's example: inlined in the d8 --debug variant only (see {@link W#chain}). */
    public static String chained(String s) {
        StringBuilder sb = new StringBuilder();
        W.chain(0, 9, sb, s);
        return sb.toString();
    }

    /** {@code Dec.cat("joined", s)} once {@link W#join} is inlined. */
    public static String joined(String s) {
        return W.join(9, 6, s);
    }

    /** Late's initialisation is guaranteed by the call of touch, which dominates the wrapper's call. */
    public static String afterTouch(String s) {
        Late.touch();
        return Late.join(15, 7, s);
    }
}
