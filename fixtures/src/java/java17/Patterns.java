package fx.java.java17;

import java.util.ArrayList;
import java.util.List;

/**
 * Pattern-matching instanceof: bindings in if, else-if chains, conditional expressions, negated
 * tests whose binding lives after the if, conjunctions, loop conditions, generic and array types,
 * and an equals written with a pattern.
 */
public final class Patterns {

    private Patterns() {
    }

    /** A linked node for the loop pattern. */
    public static final class Node {
        final Object next;
        final int value;

        public Node(Object next, int value) {
            this.next = next;
            this.value = value;
        }
    }

    /** A value class whose equals uses a pattern. */
    public static final class Money {
        private final long cents;

        public Money(long cents) {
            this.cents = cents;
        }

        @Override
        public boolean equals(Object o) {
            return o instanceof Money m && m.cents == cents;
        }

        @Override
        public int hashCode() {
            return Long.hashCode(cents);
        }
    }

    /** One object of a different class per kind, for the entry points. */
    public static Object sample(int kind, String s) {
        switch (kind) {
            case 0:
                return s;
            case 1:
                return kind * 7;
            case 2:
                return new int[] {kind, kind + 1, kind + 2};
            case 3:
                return new StringBuilder(s == null ? "sb" : s);
            case 4: {
                List<String> list = new ArrayList<>();
                list.add(s);
                list.add("x");
                return list;
            }
            case 5:
                return 2.5;
            default:
                return null;
        }
    }

    /** Bindings in an if chain, one guarded by a conjunction. */
    public static int lengthOf(Object o) {
        if (o instanceof String s) {
            return s.length();
        }
        if (o instanceof int[] a) {
            return a.length;
        }
        if (o instanceof Integer i && i > 0) {
            return i;
        }
        if (o instanceof List<?> l) {
            return l.size();
        }
        return -1;
    }

    /** A negated test: the binding is in scope after the if that returns. */
    public static String charsOf(Object o) {
        if (!(o instanceof CharSequence cs)) {
            return "other";
        }
        return "chars:" + cs.length();
    }

    /** A binding in a conditional expression. */
    public static int intValue(Object o) {
        return o instanceof Number n ? n.intValue() : 0;
    }

    /** A negated test in a disjunction. */
    public static int firstChar(Object o) {
        if (!(o instanceof String s) || s.isEmpty()) {
            return 0;
        }
        return s.charAt(0);
    }

    /** A binding in a loop condition, rebound on every iteration. */
    public static int depth(Object o) {
        int d = 0;
        int sum = 0;
        while (o instanceof Node n) {
            d++;
            sum += n.value;
            o = n.next;
        }
        return d * 1000 + sum;
    }

    public static int lengthOfKind(int kind, String s) {
        return lengthOf(sample(kind, s));
    }

    public static String charsOfKind(int kind, String s) {
        return charsOf(sample(kind, s));
    }

    public static int intValueOfKind(int kind) {
        return intValue(sample(kind, "n"));
    }

    public static int firstCharOf(String s) {
        return firstChar(s);
    }

    public static int chain(int n) {
        Object o = "end";
        for (int i = 0; i < (n & 7); i++) {
            o = new Node(o, i);
        }
        return depth(o);
    }

    public static boolean moneyEquals(long a, long b) {
        return new Money(a).equals(new Money(b)) && !new Money(a).equals("x");
    }
}
