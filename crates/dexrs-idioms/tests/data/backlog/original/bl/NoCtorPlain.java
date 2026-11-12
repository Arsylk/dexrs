package bl;

// No constructor in the DEX either, but Log has a public one without parameters: javac's
// default constructor is the one both sides have.
public class NoCtorPlain extends Log {
    public static int plus(int x) {
        return x + 1;
    }
}
