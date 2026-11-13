// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package at;

/** A reader of {@link Node#K}. */
public final class Use {
    private Use() {
    }

    /** 1999. */
    public static int retries() {
        return (int) Node.K[0] ^ 1402344852;
    }
}
