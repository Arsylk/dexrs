package fx.java.records34;

import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;

/**
 * Records built at min-api 34 and kept as records (see jvm.flags): a java.lang.Record superclass,
 * a dalvik.annotation.Record annotation naming the components, their types, generic signatures
 * and annotations, and equals, hashCode and toString as invoke-custom call sites bootstrapped by
 * java.lang.runtime.ObjectMethods.
 */
public final class Records34 {

    private Records34() {
    }

    /** A runtime-visible annotation without @Target, so it propagates from a record component. */
    @Retention(RetentionPolicy.RUNTIME)
    public @interface Label {
        String value();
    }

    /**
     * A sealed interface: from min-api 34 d8 records its permitted subclasses in a
     * dalvik.annotation.PermittedSubclasses annotation.
     */
    public sealed interface Span permits Interval {
        int length();

        default boolean isEmpty() {
            return length() == 0;
        }
    }

    /** Two int components, a compact constructor that validates and a method. */
    public record Interval(int start, int end) implements Span {
        public Interval {
            if (end < start) {
                throw new IllegalArgumentException("end < start: " + end + " < " + start);
            }
        }

        @Override
        public int length() {
            return end - start;
        }

        public Interval shift(int by) {
            return new Interval(start + by, end + by);
        }
    }

    /**
     * A generic record with a bounded type variable, an annotated component, a double component
     * and a static factory.
     */
    public record Entry<K extends Comparable<K>, V>(@Label("key") K key, V value, double weight) {
        public static <K extends Comparable<K>, V> Entry<K, V> of(K key, V value) {
            return new Entry<>(key, value, 1.0);
        }

        public boolean before(Entry<K, ?> other) {
            return key.compareTo(other.key) < 0;
        }
    }

    public static int intervalLength(int start, int end) {
        Span span = new Interval(start, end);
        return span.isEmpty() ? -1 : span.length();
    }

    public static String intervalText(int start, int end, int by) {
        return new Interval(start, end).shift(by).toString();
    }

    public static boolean intervalEquals(int a, int b, int c, int d) {
        Interval x = new Interval(a, b);
        Interval y = new Interval(c, d);
        return x.equals(y) && x.hashCode() == y.hashCode();
    }

    public static String entryText(String key, int value) {
        return Entry.of(key, value).toString();
    }

    public static boolean entryOrder(String a, String b) {
        return Entry.of(a, 1).before(Entry.of(b, 2));
    }

    public static boolean entryEquals(String key, double weight) {
        return new Entry<>(key, "v", weight).equals(new Entry<>(key, "v", weight));
    }
}
