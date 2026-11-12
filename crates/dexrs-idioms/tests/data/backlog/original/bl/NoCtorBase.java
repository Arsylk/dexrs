package bl;

// No constructor in the DEX (see NoCtor): this one stands for that absence. It is protected,
// since NoCtorSub, which has none in the DEX either, extends the class.
public abstract class NoCtorBase extends NB {
    protected NoCtorBase() {
        super(null);
        throw new AssertionError("dex-rs: no constructor in the input");
    }

    public static String name() {
        return "base";
    }
}
