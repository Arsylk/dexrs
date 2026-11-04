package fx.java.inner;

import java.util.function.Function;
import java.util.function.Supplier;

/** Nested, inner, anonymous and local classes, plus lambdas as d8 desugars them by default. */
public class Inner {

    private int secret = 7;
    private static String tag = "outer";

    private int priv() {
        return secret * 2;
    }

    private static String tagOf() {
        return tag;
    }

    public interface Op {
        int apply(int x);
    }

    /** Static nested class: no outer instance. */
    public static class Nested {
        int twice(int x) {
            return x * 2;
        }

        /** Nested inside nested. */
        public static class Deep {
            int depth = 2;
        }
    }

    /** Inner class reading and writing the outer instance's private state through nest accessors. */
    public class In {
        int read() {
            return secret + priv() + tag.length();
        }

        void write(int v) {
            secret = v;
            tag = "changed";
        }

        /** Explicit outer reference. */
        Inner outer() {
            return Inner.this;
        }
    }

    public In makeIn() {
        return new In();
    }

    /** Inner instance created from a different outer instance. */
    public In makeInOf(Inner other) {
        return other.new In();
    }

    /** Anonymous class capturing a parameter and the outer instance. */
    public Op anonymous(final int k) {
        return new Op() {
            private int calls;

            @Override
            public int apply(int x) {
                calls++;
                return x + k + secret + calls;
            }
        };
    }

    /** Anonymous subclass of a concrete class with a constructor argument. */
    public Nested anonymousSubclass() {
        return new Nested() {
            @Override
            int twice(int x) {
                return x * 4;
            }
        };
    }

    /** Local class capturing a local variable. */
    public Op local(int k) {
        final int base = k * 10;
        class LocalOp implements Op {
            @Override
            public int apply(int x) {
                return x * base + secret;
            }
        }
        return new LocalOp();
    }

    /** Capturing lambda. */
    public Op lambda(int k) {
        return x -> x - k + secret;
    }

    /** Non-capturing lambda, shared instance. */
    public static Op nonCapturing() {
        return x -> x + 1;
    }

    /** Lambda that mutates the outer instance. */
    public Runnable mutating() {
        return () -> secret++;
    }

    /** Method references of every kind. */
    public static Supplier<String> staticRef() {
        return Inner::tagOf;
    }

    public Supplier<Integer> boundRef() {
        return this::priv;
    }

    public static Function<Inner, Integer> unboundRef() {
        return Inner::priv;
    }

    public static Supplier<Inner> constructorRef() {
        return Inner::new;
    }

    public static Function<Integer, int[]> arrayConstructorRef() {
        return int[]::new;
    }

    /** Uses everything so nothing is unreferenced. */
    public int useAll() {
        In in = makeIn();
        in.write(3);
        int r = in.read() + in.outer().secret;
        r += anonymous(1).apply(2);
        r += anonymousSubclass().twice(3);
        r += local(4).apply(5);
        r += lambda(6).apply(7);
        r += nonCapturing().apply(8);
        mutating().run();
        r += staticRef().get().length();
        r += boundRef().get();
        r += unboundRef().apply(this);
        r += constructorRef().get().secret;
        r += arrayConstructorRef().apply(3).length;
        r += new Nested().twice(1) + new Nested.Deep().depth;
        return r;
    }
}
