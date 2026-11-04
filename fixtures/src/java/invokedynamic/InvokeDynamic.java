package fx.java.invokedynamic;

import java.io.Serializable;
import java.util.Comparator;
import java.util.function.BiFunction;
import java.util.function.Function;
import java.util.function.IntBinaryOperator;
import java.util.function.IntSupplier;
import java.util.function.IntUnaryOperator;
import java.util.function.Supplier;

/**
 * Lambdas and method references left as invoke-custom (d8 --no-desugaring): call_site_ids,
 * method_handle_ids and the LambdaMetafactory bootstrap arguments. String concatenation is
 * compiled inline so that only lambda call sites appear. Nothing here needs nest-based access.
 */
public class InvokeDynamic {

    int base = 3;

    int get() {
        return base;
    }

    static int twice(int x) {
        return x * 2;
    }

    /** Capturing lambda: invoke-static handle to a synthetic lambda$ method. */
    public static IntUnaryOperator capturing(int k) {
        return x -> x + k;
    }

    /** Non-capturing lambda. */
    public static IntBinaryOperator nonCapturing() {
        return (a, b) -> a * b + twice(a);
    }

    /** Bound instance method reference: invoke-instance handle with a captured receiver. */
    public IntSupplier bound() {
        return this::get;
    }

    /** Unbound instance method reference on a library class. */
    public static Function<String, Integer> unbound() {
        return String::length;
    }

    /** Static method reference. */
    public static BiFunction<Integer, Integer, Integer> staticRef() {
        return Integer::sum;
    }

    /** Constructor reference: invoke-constructor handle. */
    public static Supplier<InvokeDynamic> constructor() {
        return InvokeDynamic::new;
    }

    /** Array constructor reference goes through a synthetic method. */
    public static Function<Integer, long[]> arrayConstructor() {
        return long[]::new;
    }

    /** Serializable lambda: altMetafactory with flag arguments. */
    public static Comparator<String> serializable() {
        return (Comparator<String> & Serializable) (a, b) -> a.length() - b.length();
    }

    /** Several captures of different widths. */
    public static Supplier<String> multiCapture(int a, long b, double c, String d) {
        return () -> d + a + b + c;
    }

    /** Lambda capturing a lambda. */
    public static IntUnaryOperator compose(IntUnaryOperator f, IntUnaryOperator g) {
        return x -> g.applyAsInt(f.applyAsInt(x));
    }

    /** Lambda with a block body and a local. */
    public static IntUnaryOperator block() {
        return x -> {
            int y = x * x;
            if (y > 100) {
                return 100;
            }
            return y;
        };
    }

    /** Interface with a generic method implemented by a lambda (bridge-free). */
    public interface Mapper<T, R> {
        R map(T t);
    }

    public static Mapper<String, Integer> generic() {
        return s -> s.isEmpty() ? 0 : (int) s.charAt(0);
    }

    /** Uses everything. */
    public static int useAll(InvokeDynamic self) {
        int r = capturing(1).applyAsInt(2);
        r += nonCapturing().applyAsInt(3, 4);
        r += self.bound().getAsInt();
        r += unbound().apply("five");
        r += staticRef().apply(6, 7);
        r += constructor().get().base;
        r += arrayConstructor().apply(2).length;
        r += serializable().compare("a", "bb");
        r += multiCapture(1, 2L, 3.0, "4").get().length();
        r += compose(capturing(1), block()).applyAsInt(5);
        r += generic().map("x");
        return r;
    }
}
