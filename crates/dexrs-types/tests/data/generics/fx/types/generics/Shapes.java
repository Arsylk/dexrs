package fx.types.generics;

import java.util.ArrayList;
import java.util.Collection;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.stream.Collectors;
import java.util.stream.Stream;

/**
 * The generic shapes of the dexrs-types review (tests/generics.rs): each method holds a value
 * whose inferred type javac must accept as a local's type. Built with d8 --release, so no
 * debug local gives a type: inference alone types every value.
 */
public class Shapes {

    /** A wildcard receiver inside its own generic class. */
    public static class G<T> {
        public T value;

        public T get() {
            return value;
        }

        @SuppressWarnings("unchecked")
        public void copyFrom(G<?> other) {
            this.value = (T) other.value;
        }

        @SuppressWarnings("unchecked")
        public void copyFrom2(G<?> other) {
            this.value = (T) other.get();
        }

        public void copySuper(G<? super Integer> other) {
            Object o = other.value;
            use(o);
            use(o);
        }
    }

    /** A static method of a generic class reads through a wildcard receiver. */
    public static class Box<T> {
        public T v;

        public static int s(Box<?> b) {
            Object o = b.v;
            return o.hashCode() + b.v.hashCode();
        }
    }

    /** A wildcard of the receiver nested below the top level of a member type. */
    public static int count(Map<String, ?> m) {
        int n = 0;
        Iterator<? extends Map.Entry<String, ?>> it = m.entrySet().iterator();
        while (it.hasNext()) {
            Map.Entry<String, ?> e = it.next();
            if (e.getValue() != null) {
                n++;
            }
        }
        return n;
    }

    /** The wildcard as the direct argument: javac accepts Collection<?>. */
    public static int values(Map<String, ?> m) {
        Collection<?> c = m.values();
        return c.size() + c.hashCode();
    }

    /** A phi of two parameterizations of one class. */
    public static int phi(boolean c, List<String> a, List<Integer> b) {
        List<?> l;
        if (c) {
            l = a;
        } else {
            l = b;
        }
        System.out.println(l);
        return l.size();
    }

    /** A method type variable the arguments do not determine, inside a type argument. */
    public static List<String> names(Stream<String> s) {
        List<String> l = s.collect(Collectors.toList());
        l.add("x");
        return l;
    }

    /** A raw receiver erases the member's type, method type variables included. */
    @SuppressWarnings({"rawtypes", "unchecked"})
    public static Object[] raw(List<String> src) {
        ArrayList list = new ArrayList();
        for (String s : src) {
            list.add(s);
        }
        Object[] arr = list.toArray(new String[0]);
        use(arr);
        use(arr);
        return arr;
    }

    /** A variable that two arguments bind differently. */
    public static <T> T pick(boolean c, T a, T b) {
        return c ? a : b;
    }

    public static int pickBoth(boolean c, Integer i, Double d) {
        Number n = pick(c, i, d);
        use(n);
        use(n);
        return n.intValue();
    }

    public static void use(Object o) {
        if (o == null) {
            throw new IllegalStateException();
        }
    }
}
