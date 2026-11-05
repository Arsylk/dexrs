package fx.java.records35;

import java.util.Objects;

/**
 * Records built at min-api 35 with d8's and R8's default settings: a java.lang.Record superclass,
 * no dalvik.annotation.Record annotation, and equals, hashCode and toString generated as ordinary
 * methods. This is the record shape real applications built for API 35 and later ship.
 */
public final class Records35 {

    private Records35() {
    }

    /** Two int components, a compact constructor that validates, and a derived method. */
    public record Range(int start, int end) {
        public Range {
            if (end < start) {
                throw new IllegalArgumentException("end < start: " + end + " < " + start);
            }
        }

        public int length() {
            return end - start;
        }
    }

    /** A reference component, a long component, and a static factory. */
    public record Tagged(String tag, long stamp) {
        public static Tagged of(String tag) {
            return new Tagged(Objects.requireNonNull(tag), tag.length());
        }
    }

    /** A record with no components. */
    public record Unit() {
    }

    public static int rangeLength(int start, int end) {
        return new Range(start, end).length();
    }

    public static boolean rangesEqual(int a, int b) {
        return new Range(a, b).equals(new Range(a, b));
    }

    public static String describe(String tag) {
        return Tagged.of(tag).toString();
    }

    public static int hash(String tag, long stamp) {
        return new Tagged(tag, stamp).hashCode() == new Tagged(tag, stamp).hashCode() ? 1 : 0;
    }

    public static String unit() {
        return new Unit().toString();
    }
}
