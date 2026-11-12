package bl;

// No constructor in the DEX (see NoCtor): this one stands for that absence.
public class NoCtorFis extends java.io.FileInputStream {
    private NoCtorFis() throws java.io.FileNotFoundException {
        super((java.io.File) null);
        throw new AssertionError("dex-rs: no constructor in the input");
    }

    public static boolean isStream(Object o) {
        return o instanceof java.io.FileInputStream;
    }
}
