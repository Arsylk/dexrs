// dex-rs deobfuscation fixture, set appkey (docs/DEOBF.md section 11.2); fixtures/src/deobf/README.md.
package ak;

/**
 * More calls of the decryptors, the targets of the replacement-pipeline tests
 * (docs/PLUGINS.md section 7, dexrs-deobf's tests/pipeline_oracle.rs): the built-ins leave them
 * alone, as they leave Use's.
 */
public final class Pipe {
    private Pipe() {
    }

    /** The blob of Use.secret again: the same request frame from another site. */
    public static String again() {
        return Dec.a(new byte[] { 92, -121, 77, -35, -14, -20, -90, -79, -60, 58, -118, 56, 60, -105, -127, 76,
                127, 38, 58, -18, -14, 31, -26, -110, -121, 16, 51, 21, 66, -5, -21, 5,
                100, 101, 120, 45, 114, 115, 32, 102, 105, 120, 116, 117, 114, 101, 33, 33 });
    }

    /** The last blob blobKept decrypted. */
    static byte[] last;

    /**
     * The same blob, stored after the call: its build stays whatever a pipeline's cleanupArgs
     * ask.
     */
    public static String blobKept() {
        byte[] b = { 92, -121, 77, -35, -14, -20, -90, -79, -60, 58, -118, 56, 60, -105, -127, 76,
                127, 38, 58, -18, -14, 31, -26, -110, -121, 16, 51, 21, 66, -5, -21, 5,
                100, 101, 120, 45, 114, 115, 32, 102, 105, 120, 116, 117, 114, 101, 33, 33 };
        String s = Dec.a(b);
        last = b;
        return s;
    }

    /** A blob the stage cannot know: an unknown operand. */
    public static String fromParam(byte[] blob) {
        return Dec.a(blob);
    }
}
