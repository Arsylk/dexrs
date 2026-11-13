// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package mj;

/**
 * A class of the com.mistral.jon shape: a non-final key table filled in the static
 * initialiser, which then decrypts its title from bytes computed from the table, and an
 * override that reads the table later.
 */
public class Screen {
    private static long[] a = new long[8];

    /** "Screen recorder" once decrypted. */
    public static final String TITLE;

    static {
        a[0] = 442273085L;
        a[1] = 822470924L;
        a[2] = 1759782672L;
        a[3] = 1577942253L;
        a[4] = 1903708296L;
        a[5] = 537524292L;
        a[6] = 2056657868L;
        a[7] = 1298249011L;
        TITLE = Dec.a(new byte[] {
            (byte) ((int) a[0] ^ 1736118096),
            (byte) ((int) a[1] ^ 1071008489),
            (byte) ((int) a[2] ^ 430288759),
            (byte) ((int) a[3] ^ 1063241356),
            (byte) ((int) a[4] ^ 1850896490),
            (byte) ((int) a[5] ^ 397664070),
            (byte) ((int) a[6] ^ 1472569717),
            (byte) ((int) a[7] ^ 1541556104),
            (byte) ((int) a[0] ^ 2143609789),
            (byte) ((int) a[1] ^ 229694597),
            (byte) ((int) a[2] ^ 765089093),
            (byte) ((int) a[3] ^ 1149409994),
            (byte) ((int) a[4] ^ 184012887),
            (byte) ((int) a[5] ^ 1034508709),
            (byte) ((int) a[6] ^ 1168533210),
            (byte) ((int) a[7] ^ 2051579239),
            (byte) ((int) a[0] ^ 765532935),
            (byte) ((int) a[1] ^ 842765939),
            (byte) ((int) a[2] ^ 710956809),
            (byte) ((int) a[3] ^ 2029463855),
            (byte) ((int) a[4] ^ 200632684),
            (byte) ((int) a[5] ^ 733205535),
            (byte) ((int) a[6] ^ 957276225),
            (byte) ((int) a[7] ^ 359183187),
            (byte) ((int) a[0] ^ 1948952268),
            (byte) ((int) a[1] ^ 1598957486),
            (byte) ((int) a[2] ^ 1998512012),
            (byte) ((int) a[3] ^ 197264339),
            (byte) ((int) a[4] ^ 2117646579),
            (byte) ((int) a[5] ^ 195540249),
            (byte) ((int) a[6] ^ 670523842),
            (byte) ((int) a[7] ^ 638925751)
        });
    }

    /** Reads the table after initialisation, from an override the framework may call (section 4.2). */
    @Override
    public int hashCode() {
        return (int) a[5] ^ 537525372;
    }
}
