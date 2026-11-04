package fx.java.annotations;

import java.io.IOException;
import java.lang.annotation.ElementType;
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;
import java.lang.annotation.Target;

/**
 * Runtime-visible and build-visible annotations on every kind of element, with every encoded
 * value kind that Java can express (null is impossible from Java source; see the smali misc set).
 */
public class Annotations {

    public enum Level {
        LOW, HIGH
    }

    /** Marker without elements. */
    @Retention(RetentionPolicy.RUNTIME)
    @Target({ElementType.TYPE, ElementType.FIELD, ElementType.METHOD, ElementType.PARAMETER,
             ElementType.CONSTRUCTOR, ElementType.ANNOTATION_TYPE})
    public @interface Marker {
    }

    /** Nested annotation with defaults. */
    @Retention(RetentionPolicy.RUNTIME)
    public @interface Inner {
        String name() default "inner";

        int[] ids() default {};
    }

    /** One element of every value kind, each with a default. */
    @Retention(RetentionPolicy.RUNTIME)
    @Target({ElementType.TYPE, ElementType.FIELD, ElementType.METHOD, ElementType.PARAMETER,
             ElementType.CONSTRUCTOR})
    public @interface Every {
        byte b() default 1;

        short s() default 2;

        char c() default 'c';

        int i() default 4;

        long l() default 5L;

        float f() default 6.5f;

        double d() default 7.5;

        boolean z() default true;

        String str() default "s";

        Class<?> type() default Object.class;

        Level level() default Level.LOW;

        int[] ints() default {1, 2, 3};

        byte[] bytes() default {-1, 0, 1};

        String[] strs() default {"a", "b"};

        Class<?>[] types() default {int.class, String[].class};

        Level[] levels() default {Level.LOW, Level.HIGH};

        Inner nested() default @Inner;

        Inner[] nesteds() default {@Inner(name = "x"), @Inner(ids = {9})};
    }

    /** Build-visible (CLASS retention): present in the DEX as a build-visibility annotation. */
    @Retention(RetentionPolicy.CLASS)
    @Target({ElementType.TYPE, ElementType.FIELD, ElementType.METHOD, ElementType.PARAMETER})
    public @interface BuildOnly {
        int value();
    }

    /** SOURCE retention: must not appear in the DEX at all. */
    @Retention(RetentionPolicy.SOURCE)
    public @interface SourceOnly {
    }

    /** Annotation with a single element named value, written in the short form. */
    @Retention(RetentionPolicy.RUNTIME)
    public @interface Named {
        String value();
    }

    @Marker
    @Every(b = -1, s = -2, c = '￿', i = Integer.MIN_VALUE, l = Long.MAX_VALUE, f = Float.NaN,
           d = Double.NEGATIVE_INFINITY, z = false, str = "x\u0000yé", type = Annotations.class,
           level = Level.HIGH, ints = {}, bytes = {Byte.MIN_VALUE}, strs = {"", "z"},
           types = {void.class, long[].class, Level.class}, levels = {}, nested = @Inner(name = "n", ids = {1, 2}),
           nesteds = {})
    @BuildOnly(1)
    @SourceOnly
    @Named("subject")
    public static class Subject {

        @Marker
        @BuildOnly(2)
        @Every
        public int field;

        @Every(i = 42, l = -1L, f = 0.0f, d = -0.0, c = '\u0000')
        public static final String CONST = "c";

        @Named("static-field")
        public static int sfield;

        @Marker
        public Subject() {
        }

        @Marker
        @BuildOnly(3)
        @Every(ints = {7}, strs = {"only"})
        public int method(@Marker int a, @Every(str = "p") String b, @BuildOnly(4) @Inner long c) {
            return a + b.length() + (int) c;
        }

        /** Parameter annotation only on the second parameter. */
        public void secondParam(int a, @Marker int b) {
        }

        /** Runtime-visible library annotation. */
        @Deprecated
        public void deprecated() {
        }

        /** SOURCE retention from the platform: absent. */
        @SuppressWarnings("unchecked")
        public void suppressed() {
        }

        /** Throws clause becomes a dalvik.annotation.Throws system annotation. */
        public void throwing() throws IOException, InterruptedException {
        }

        /** Generic signature becomes a dalvik.annotation.Signature system annotation. */
        public <T extends Comparable<T>> T generic(java.util.List<? extends T> xs) {
            return xs.get(0);
        }

        /** Inner annotation type: EnclosingClass and InnerClass system annotations. */
        @Retention(RetentionPolicy.RUNTIME)
        public @interface Local {
        }

        @Local
        public void local() {
        }
    }

    /** Annotation on an interface with a functional-interface marker. */
    @FunctionalInterface
    @Marker
    public interface Fn {
        void run();
    }

    /** Annotated enum constants. */
    public enum Tagged {
        @Marker A,
        @Named("b") B,
        C
    }

    /** Annotation on an annotation type's own elements. */
    @Retention(RetentionPolicy.RUNTIME)
    @Marker
    public @interface Meta {
        @Deprecated
        int old() default 0;
    }

    /** Anonymous class: EnclosingMethod system annotation. */
    public static Runnable anonymous() {
        return new Runnable() {
            @Override
            public void run() {
            }
        };
    }

    /** Annotation on a local variable is SOURCE-only and absent; the method stays. */
    public static int localVariable() {
        @SuppressWarnings("unused")
        int x = 1;
        return x;
    }
}
