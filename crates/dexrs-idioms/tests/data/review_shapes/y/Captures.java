package y;

import java.util.Iterator;
import java.util.List;

/**
 * An anonymous and a local class capturing a parameter of a generic method (the captured
 * variable is the parameter, typed List<T>, while javac's val$l field is a raw List), and a
 * value check-cast on one path and used uncast on another.
 */
public class Captures {
    @SuppressWarnings("unchecked")
    public static <T> Runnable anonymous(List<T> l, Object o) {
        return new Runnable() {
            @Override
            public void run() {
                l.add((T) o);
            }
        };
    }

    @SuppressWarnings("unchecked")
    public static <T> Runnable local(List<T> l, Object o) {
        class Loc implements Runnable {
            @Override
            public void run() {
                l.add((T) o);
            }
        }
        return new Loc();
    }

    public static int mixed(Iterator<?> it, boolean b) {
        Object o = it.next();
        if (b) {
            String s = (String) o;
            return s.length();
        }
        return o.hashCode();
    }
}
