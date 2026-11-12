package bl;

// kotlinc's $suspendImpl shape: a generic static method taking the instance, calling super
// on it; the helper names no type variable but the class's own.
public class GenSub<S> extends GenBase<S> {
    public S id(S s) {
        return null;
    }

    @SuppressWarnings("unchecked")
    public static <S> S callId(GenSub<S> g, S s) {
        return (S) g.dexrs$super$id(s);
    }

    @SuppressWarnings("unchecked")
    private Object dexrs$super$id(Object o) {
        return super.id((S) o);
    }
}
