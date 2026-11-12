package bl;

// A staticized invoke-super of a method whose result is typed by its own type variable: the
// helper returns the erasure, and the caller casts it.
public class SubG extends SupG {
    public <U> U pick(U u) {
        return null;
    }

    public static String callPick(SubG g) {
        return (String) g.dexrs$super$pick("x");
    }

    private Object dexrs$super$pick(Object o) {
        return super.pick(o);
    }
}
