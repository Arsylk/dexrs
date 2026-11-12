package bl;

// R8 removed every constructor of the class, which the program never instantiates: the DEX
// has none. Java requires one here (NB has none without parameters). This private one stands
// for that absence and behaves as the one dex-rs synthesises, so that the side-by-side call
// of the subject agrees; the class's other members are what the comparison is about.
public class NoCtor extends NB {
    public static String greeting = "hi".concat("!");

    private NoCtor() {
        super(null);
        throw new AssertionError("dex-rs: no constructor in the input");
    }

    public static String twice(String s) {
        return s.concat(s);
    }

    public String tagged() {
        return tag;
    }
}
