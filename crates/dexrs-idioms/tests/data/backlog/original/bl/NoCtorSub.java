package bl;

// No constructor in the DEX either: javac's default one, which calls NoCtorBase's.
public class NoCtorSub extends NoCtorBase {
    public static int four() {
        return 4;
    }
}
