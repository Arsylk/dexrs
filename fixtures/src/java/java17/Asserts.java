package fx.java.java17;

/**
 * assert statements: with and without a message, with messages of several types (each picks
 * another AssertionError constructor), inside a loop, in a nested class (which reads the top-level
 * class's assertion status) and in an instance method.
 */
public final class Asserts {

    private Asserts() {
    }

    public static int checkedDivide(int a, int b) {
        assert b != 0 : "divide by zero";
        return b == 0 ? 0 : a / b;
    }

    public static int positive(int x) {
        assert x > 0;
        return Math.abs(x);
    }

    /** An int message selects AssertionError(int). */
    public static String intMessage(int x) {
        assert x != 42 : x;
        return "ok" + x;
    }

    /** A long, a char and an object message. */
    public static long otherMessages(long j, char c, String s) {
        assert j >= 0 : j;
        assert c != 'q' : c;
        assert s == null || !s.isEmpty() : new StringBuilder("empty ").append(s);
        return j + c + (s == null ? 0 : s.length());
    }

    public static long inLoop(int n) {
        long sum = 0;
        for (int i = 0; i < (n & 31); i++) {
            assert i >= 0 : "negative index " + i;
            sum += (long) i * i;
        }
        return sum;
    }

    /** A nested class gets its own $assertionsDisabled from the top-level class's status. */
    public static final class Counter {
        private int count;

        public Counter(int start) {
            assert start >= 0 : "start " + start;
            count = start;
        }

        public int next() {
            assert count < Integer.MAX_VALUE;
            return ++count;
        }
    }

    public static int count(int start, int steps) {
        Counter c = new Counter(start);
        int last = start;
        for (int i = 0; i < (steps & 15); i++) {
            last = c.next();
        }
        return last;
    }
}
