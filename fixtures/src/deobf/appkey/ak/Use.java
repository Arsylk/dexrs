// dex-rs deobfuscation fixture, set appkey (docs/DEOBF.md section 11.2); fixtures/src/deobf/README.md.
package ak;

/**
 * Calls of the appended-key decryptors with constant blobs (made with AES/ECB/PKCS5Padding and
 * the 16-byte keys "dex-rs fixture!!" and "post-xor key 16b" appended).
 */
public final class Use {
    private Use() {
    }

    /** "appended key secret": folds in the appended-key-cipher mode, kept without it. */
    public static String secret() {
        return Dec.a(new byte[] { 92, -121, 77, -35, -14, -20, -90, -79, -60, 58, -118, 56, 60, -105, -127, 76,
                127, 38, 58, -18, -14, 31, -26, -110, -121, 16, 51, 21, 66, -5, -21, 5,
                100, 101, 120, 45, 114, 115, 32, 102, 105, 120, 116, 117, 114, 101, 33, 33 });
    }

    /**
     * "post-xor secret": the scheme alone gives the text XOR 0x60, which is not printable, so
     * the mode discards it and the call stays.
     */
    public static String postXor() {
        return Dec.b(new byte[] { 21, 106, -43, -34, -84, 24, -109, -57, -70, -108, 31, 101, -5, -88, 87, 56,
                112, 111, 115, 116, 45, 120, 111, 114, 32, 107, 101, 121, 32, 49, 54, 98 });
    }
}
