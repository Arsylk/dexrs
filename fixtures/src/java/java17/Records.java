package fx.java.java17;

import java.util.Locale;

/**
 * Records below API 34, which d8 and R8 desugar into {@code RecordTag} subclasses: components of
 * every kind, compact, explicit and non-canonical constructors, an overridden accessor, statics,
 * a generic record, an array component and a local record.
 */
public final class Records {

    private Records() {
    }

    /** Two int components with the generated members, a static field, a factory and a method. */
    public record Point(int x, int y) {
        /** A static field of a record, built in its static initializer. */
        public static final Point ORIGIN = new Point(0, 0);

        /** A non-canonical constructor that delegates to the canonical one. */
        public Point(int both) {
            this(both, both);
        }

        /** A static factory. */
        public static Point of(int x, int y) {
            return new Point(x, y);
        }

        /** An instance method reading the components through the fields. */
        public int manhattan() {
            return Math.abs(x) + Math.abs(y);
        }

        /** An instance method building another record. */
        public Point plus(Point other) {
            return new Point(x + other.x, y + other.y());
        }
    }

    /** One component of every primitive kind and a reference, for the generated equals. */
    public record Mixed(boolean z, byte b, short s, char c, int i, long j, float f, double d,
            String str) {
    }

    /** A compact canonical constructor that validates its arguments. */
    public record Range(int lo, int hi) {
        public Range {
            if (lo > hi) {
                throw new IllegalArgumentException("lo > hi: " + lo + " > " + hi);
            }
        }

        public int length() {
            return hi - lo;
        }

        public boolean contains(int v) {
            return v >= lo && v < hi;
        }
    }

    /** An explicit canonical constructor that normalises, and an overridden accessor. */
    public record Name(String first, String last) {
        public Name(String first, String last) {
            this.first = first == null ? "" : first.trim();
            this.last = last == null ? "" : last.trim();
        }

        @Override
        public String last() {
            return last.toUpperCase(Locale.ROOT);
        }
    }

    /** A generic record with a method that swaps its type arguments. */
    public record Pair<A, B>(A first, B second) {
        public Pair<B, A> swap() {
            return new Pair<>(second, first);
        }
    }

    /** An array component: the generated equals compares the reference. */
    public record Bag(int[] items) {
        public int total() {
            int sum = 0;
            for (int item : items) {
                sum += item;
            }
            return sum;
        }
    }

    /** A record implementing an interface with a default method. */
    public interface Sized {
        int size();

        default boolean isEmpty() {
            return size() == 0;
        }
    }

    /** A record with no components that implements an interface. */
    public record Empty() implements Sized {
        @Override
        public int size() {
            return 0;
        }
    }

    public static int pointSum(int x, int y) {
        Point p = new Point(x, y);
        return p.x() + p.y();
    }

    public static String pointText(int x, int y) {
        return new Point(x, y).toString();
    }

    public static boolean pointEquals(int x, int y, int u, int v) {
        return new Point(x, y).equals(new Point(u, v));
    }

    public static int pointHash(int x, int y) {
        return Point.of(x, y).hashCode();
    }

    public static int pointChain(int x) {
        return new Point(x).plus(Point.ORIGIN).plus(new Point(1, 2)).manhattan();
    }

    /** The generated equals compares floating components like Double.compare: NaN equals NaN. */
    public static boolean mixedEquals(int i, double d) {
        Mixed a = new Mixed(i > 0, (byte) i, (short) i, (char) i, i, i * 3L, (float) d, d, "s" + i);
        Mixed b = new Mixed(i > 0, (byte) i, (short) i, (char) i, i, i * 3L, (float) d, d, "s" + i);
        return a.equals(b) && a.hashCode() == b.hashCode();
    }

    public static String mixedText(int i) {
        return new Mixed(true, (byte) 1, (short) 2, 'c', i, 4L, 5.5f, -0.0, null).toString();
    }

    public static int rangeLength(int lo, int hi) {
        return new Range(lo, hi).length();
    }

    public static boolean rangeContains(int lo, int hi, int v) {
        return new Range(lo, hi).contains(v);
    }

    public static String nameText(String first, String last) {
        Name n = new Name(first, last);
        return n.first() + "/" + n.last() + "/" + n;
    }

    public static String pairSwap(String a, int b) {
        Pair<String, Integer> p = new Pair<>(a, b);
        Pair<Integer, String> q = p.swap();
        return q.first() + ":" + q.second() + ":" + q;
    }

    public static boolean bagEquals(int n) {
        int[] items = {n, n + 1, n + 2};
        Bag same = new Bag(items);
        return same.equals(new Bag(items)) && !same.equals(new Bag(items.clone()))
                && same.total() == 3 * n + 3;
    }

    public static boolean emptyRecord() {
        Empty e = new Empty();
        return e.isEmpty() && e.equals(new Empty()) && e.toString().equals("Empty[]");
    }

    /** A local record, implicitly static, declared in a method body. */
    public static String localRecord(int a, int b) {
        record MinMax(int min, int max) {
            int spread() {
                return max - min;
            }
        }
        MinMax m = a < b ? new MinMax(a, b) : new MinMax(b, a);
        return m + "=" + m.spread();
    }
}
