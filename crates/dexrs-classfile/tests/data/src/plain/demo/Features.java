package demo;

import java.io.IOException;
import java.io.Serializable;
import java.lang.annotation.ElementType;
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;
import java.util.List;
import java.util.function.Supplier;

/** Every declaration form the class-file reader decodes, compiled by javac. */
@Visible(i = 7, s = {"q"}, nested = @Hidden("w"), cls = int[].class, e = ElementType.TYPE)
@Hidden("class")
public class Features<T extends Comparable<? super T>> implements Comparable<Features<T>>, Serializable {
    public static final int INT = 42;
    static final long LONG = Long.MIN_VALUE;
    static final float FLOAT = Float.MIN_VALUE;
    static final float NAN = Float.NaN;
    static final double DOUBLE = -0.0;
    static final double INF = Double.NEGATIVE_INFINITY;
    static final double SMALL = 4.9E-324;
    static final String STRING = "tab\tquote\"apos'back\\nul\u0000eé emoji😀 lone\uD800 del\u007f";
    static final char CHAR = 'c';
    static final boolean BOOL = true;
    static final byte BYTE = -3;
    static final short SHORT = 300;
    static final Object ANON = new Object() { };

    @Visible List<? extends T> list;
    private transient volatile int tv;
    protected T[] array;

    public <E extends Exception> void generic(@Visible @Hidden("p") final int a, String... rest) throws E, IOException {
    }

    public int compareTo(Features<T> o) {
        return 0;
    }

    @Deprecated
    synchronized native void nat();

    strictfp double strict(double x) {
        return x * 2;
    }

    Supplier<String> lambda(String s) {
        return () -> s + INT;
    }

    Runnable reference() {
        return this::toString;
    }

    int switchOnEnum(Kind k) {
        switch (k) {
            case A: return 1;
            default: return 2;
        }
    }

    int switchOnString(String s) {
        switch (s) {
            case "a": return 1;
            case "b": return 2;
            default: return 0;
        }
    }

    Object local() {
        class Local implements Serializable {
            final T captured = null;
        }
        return new Local();
    }

    class Inner {
        class Deeper { }
    }

    static class Nested {
        private int secret;
        int read(Nested other) {
            return other.secret;
        }
    }

    enum Kind {
        A, B("b") {
            @Override
            int weight() {
                return 2;
            }
        };

        private final String label;

        Kind() {
            this("a");
        }

        Kind(String label) {
            this.label = label;
        }

        int weight() {
            return label.length();
        }
    }

    interface Defaults {
        int abstractOne();

        default int defaultOne() {
            return helper();
        }

        private int helper() {
            return 1;
        }

        static Defaults make() {
            return () -> 3;
        }
    }
}

@Retention(RetentionPolicy.RUNTIME)
@interface Visible {
    int i() default 3;
    String[] s() default {"a", "b"};
    ElementType e() default ElementType.FIELD;
    Class<?> cls() default void.class;
    Hidden[] arr() default {};
    Hidden nested() default @Hidden("d");
    byte b() default 1;
    char c() default '\n';
    short sh() default -2;
    long l() default 5L;
    float f() default Float.NaN;
    double d() default 1.5;
    boolean z() default true;
}

@Retention(RetentionPolicy.CLASS)
@interface Hidden {
    String value();
}

sealed interface Shape permits Circle, Square {
}

record Circle(double r, List<String> names) implements Shape {
    Circle {
        names = List.copyOf(names);
    }
}

final class Square implements Shape {
}
