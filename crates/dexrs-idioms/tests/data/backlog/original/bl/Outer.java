package bl;

public class Outer {
    public class In {
        public int n;

        public In(int n) {
            this.n = n;
        }
    }

    // No constructor in the DEX (see NoCtor): this one stands for that absence. Its null
    // qualifier makes the call throw NullPointerException before In's constructor runs, as
    // the synthesised one does.
    public static class NoCtorInner extends In {
        private NoCtorInner() {
            ((Outer) null).super(0);
            throw new AssertionError("dex-rs: no constructor in the input");
        }

        public static int seven() {
            return 7;
        }
    }

    public In make() {
        return new In(5);
    }
}
