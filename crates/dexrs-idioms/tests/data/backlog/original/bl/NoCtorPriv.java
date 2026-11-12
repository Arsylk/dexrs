package bl;

// No constructor in the DEX (see NoCtor): this one stands for that absence. PrivBase()
// is private to PrivBase.
public class NoCtorPriv extends PrivBase {
    private NoCtorPriv() {
        super(0);
        throw new AssertionError("dex-rs: no constructor in the input");
    }

    public static int triple(int x) {
        return x * 3;
    }
}
