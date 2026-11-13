// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package mj;

/**
 * A second class of the com.mistral.jon shape, without a reader: only its static
 * initialiser reads its table (docs/DEOBF.md section 4.6, in-<clinit> reads).
 */
public class Upload {
    private static long[] a = new long[8];

    /** "Upload endpoint" once decrypted. */
    public static final String TITLE;

    static {
        a[0] = 1956200237L;
        a[1] = 2020835144L;
        a[2] = 1162655241L;
        a[3] = 36390231L;
        a[4] = 235529214L;
        a[5] = 1338110348L;
        a[6] = 2111901654L;
        a[7] = 703747703L;
        TITLE = Dec.a(new byte[] {
            (byte) ((int) a[0] ^ 254909604),
            (byte) ((int) a[1] ^ 349437980),
            (byte) ((int) a[2] ^ 1568047284),
            (byte) ((int) a[3] ^ 922516703),
            (byte) ((int) a[4] ^ 1042705810),
            (byte) ((int) a[5] ^ 1780149371),
            (byte) ((int) a[6] ^ 2072950758),
            (byte) ((int) a[7] ^ 789084274),
            (byte) ((int) a[0] ^ 1079924065),
            (byte) ((int) a[1] ^ 665526820),
            (byte) ((int) a[2] ^ 877799299),
            (byte) ((int) a[3] ^ 1387996609),
            (byte) ((int) a[4] ^ 1961229856),
            (byte) ((int) a[5] ^ 468786035),
            (byte) ((int) a[6] ^ 1585362627),
            (byte) ((int) a[7] ^ 1007776450),
            (byte) ((int) a[0] ^ 1136357564),
            (byte) ((int) a[1] ^ 1892910988),
            (byte) ((int) a[2] ^ 1555470574),
            (byte) ((int) a[3] ^ 1447789813),
            (byte) ((int) a[4] ^ 1512121542),
            (byte) ((int) a[5] ^ 140653527),
            (byte) ((int) a[6] ^ 290414374),
            (byte) ((int) a[7] ^ 1305222426),
            (byte) ((int) a[0] ^ 2103729971),
            (byte) ((int) a[1] ^ 1399565762),
            (byte) ((int) a[2] ^ 162398789),
            (byte) ((int) a[3] ^ 919608688),
            (byte) ((int) a[4] ^ 799690055),
            (byte) ((int) a[5] ^ 1387212159),
            (byte) ((int) a[6] ^ 1508144387),
            (byte) ((int) a[7] ^ 903500567)
        });
    }
}
