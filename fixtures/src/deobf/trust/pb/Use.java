// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package pb;

/** Readers of {@link Msg#K} and {@link Wire#K}. */
public final class Use {
    private Use() {
    }

    /** 4096. */
    public static int limit() {
        return (int) Msg.K[1] ^ 986556253;
    }

    /** 512. */
    public static int window() {
        return (int) Wire.K[0] ^ 1020981416;
    }
}
