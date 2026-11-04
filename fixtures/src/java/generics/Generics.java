package fx.java.generics;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Function;

/** Generic classes, methods, bounds and wildcards, so that Signature annotations appear everywhere. */
public class Generics {

    /** Generic class with a generic method. */
    public static class Box<T> {
        private T value;

        public Box(T value) {
            this.value = value;
        }

        public T get() {
            return value;
        }

        public void set(T value) {
            this.value = value;
        }

        public <R> Box<R> map(Function<? super T, ? extends R> f) {
            return new Box<>(f.apply(value));
        }

        /** Inner class using the outer type parameter. */
        public class Ref {
            public T deref() {
                return value;
            }
        }
    }

    /** Bounded type parameters, a generic superclass and a generic interface. */
    public static class Pair<A extends Comparable<A>, B> extends Box<A> implements Comparable<Pair<A, B>> {
        public final B second;

        public Pair(A first, B second) {
            super(first);
            this.second = second;
        }

        @Override
        public int compareTo(Pair<A, B> o) {
            return get().compareTo(o.get());
        }
    }

    /** Recursive bound. */
    public static class Node<T extends Node<T>> {
        public T next;
    }

    public static class Leaf extends Node<Leaf> {
        public int weight;
    }

    /** Generic interface with a default method. */
    public interface Visitor<R> {
        R visit(Object o);

        default List<R> visitAll(List<?> xs) {
            List<R> out = new ArrayList<>();
            for (Object x : xs) {
                out.add(visit(x));
            }
            return out;
        }
    }

    /** Fields with generic types of several shapes. */
    public List<String> names = new ArrayList<>();
    public Map<String, List<Integer>> table = new HashMap<>();
    public Box<? extends Number> upper;
    public Box<? super Integer> lower;
    public Box<?>[] boxes;
    public Map<String, Map<String, int[]>> nested;

    /** Generic static method with an upper bound. */
    public static <T extends Comparable<T>> T max(List<T> xs) {
        T best = xs.get(0);
        for (T x : xs) {
            if (x.compareTo(best) > 0) {
                best = x;
            }
        }
        return best;
    }

    /** Wildcard with upper bound. */
    public static double sum(List<? extends Number> xs) {
        double s = 0;
        for (Number n : xs) {
            s += n.doubleValue();
        }
        return s;
    }

    /** Wildcard with lower bound. */
    public static void fill(List<? super Integer> xs, int n) {
        for (int i = 0; i < n; i++) {
            xs.add(i);
        }
    }

    /** Unbounded wildcard. */
    public static int size(List<?> xs) {
        return xs.size();
    }

    /** Two type parameters where one bounds the other. */
    public static <K, V extends List<K>> Map<K, V> index(List<V> lists) {
        Map<K, V> m = new HashMap<>();
        for (V v : lists) {
            if (!v.isEmpty()) {
                m.put(v.get(0), v);
            }
        }
        return m;
    }

    /** Intersection bound. */
    public static <T extends Number & Comparable<T>> T clamp(T v, T lo, T hi) {
        if (v.compareTo(lo) < 0) {
            return lo;
        }
        if (v.compareTo(hi) > 0) {
            return hi;
        }
        return v;
    }

    /** Generic array parameter and return. */
    public static <T> T[] toArray(List<T> xs, T[] a) {
        return xs.toArray(a);
    }

    /** Generic exception type in throws. */
    public static <E extends Exception> void throwIt(E e) throws E {
        throw e;
    }

    /** Raw type use. */
    @SuppressWarnings({"rawtypes", "unchecked"})
    public static int rawSize(List raw) {
        raw.add("x");
        return raw.size();
    }

    /** Type-parameterised varargs. */
    @SafeVarargs
    public static <T> List<T> listOf(T... xs) {
        List<T> out = new ArrayList<>();
        for (T x : xs) {
            out.add(x);
        }
        return out;
    }

    /** Generic method with explicit type arguments at the call site and a checkcast on the result. */
    public static String useAll() {
        Box<String> b = new Box<>("x");
        Box<Integer> len = b.map(String::length);
        Box<String>.Ref ref = b.new Ref();
        Pair<String, Integer> p = new Pair<>("a", 1);
        Leaf leaf = new Leaf();
        leaf.next = leaf;
        List<Integer> ints = Generics.<Integer>listOf(3, 1, 2);
        Integer m = max(ints);
        List<Number> nums = new ArrayList<>();
        fill(nums, 2);
        return ref.deref() + len.get() + p.compareTo(p) + sum(nums) + m + size(ints) + clamp(5, 1, 3)
                + index(listOf(ints)).size() + toArray(ints, new Integer[0]).length + rawSize(new ArrayList<Object>());
    }
}
