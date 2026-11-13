// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package gs;

/** Readers of {@link Settings#K}. */
public final class Use {
    private Use() {
    }

    /** 8443. */
    public static int port() {
        return (int) Settings.K[1] ^ 1927877506;
    }

    /** "cfg.local". */
    public static String host() {
        char[] c = new char[9];
        c[0] = (char) ((int) Settings.K[0] ^ 1265114803);
        c[1] = (char) ((int) Settings.K[1] ^ 601633567);
        c[2] = (char) ((int) Settings.K[2] ^ 656683133);
        c[3] = (char) ((int) Settings.K[0] ^ 1533026046);
        c[4] = (char) ((int) Settings.K[1] ^ 2098869013);
        c[5] = (char) ((int) Settings.K[2] ^ 343748725);
        c[6] = (char) ((int) Settings.K[0] ^ 522264243);
        c[7] = (char) ((int) Settings.K[1] ^ 1813263128);
        c[8] = (char) ((int) Settings.K[2] ^ 505884790);
        return new String(c);
    }
}
