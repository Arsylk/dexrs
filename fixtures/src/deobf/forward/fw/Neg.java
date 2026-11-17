// dex-rs deobfuscation fixture, set forward (docs/DEOBF.md section 9); fixtures/src/deobf/README.md.
package fw;

/**
 * Calls of forwarding wrappers that the stage must not inline (docs/DEOBF.md section 9), one per
 * condition: a synchronized wrapper, one whose callee reads the stack, a call inside a try, and a
 * call of a wrapper whose class's initialisation the call starts. Execution equivalence observes
 * {@link #log} and the stack-keyed text.
 */
public final class Neg {
    /** What Late's static initialiser added. */
    static String log = "";

    private Neg() {
    }

    /** W.wrapSync is synchronized. */
    public static String synced(String s) {
        StringBuilder sb = new StringBuilder();
        W.wrapSync(22, 6, sb);
        sb.append(s);
        return sb.toString();
    }

    /** W.wrapStack's callee keys its text on its caller's caller, W: "stacked" here. */
    public static String stack(String s) {
        StringBuilder sb = new StringBuilder();
        W.wrapStack(28, 7, sb);
        sb.append(s);
        return sb.toString();
    }

    /** The call lies inside a try. */
    public static String guarded(String s) {
        try {
            return W.join(35, 7, s);
        } catch (IllegalArgumentException e) {
            return "bad";
        }
    }

    /** Nothing here initialises Late, whose static initialiser adds to log. */
    public static String uninit(String s) {
        return Late.join(42, 6, s);
    }
}
