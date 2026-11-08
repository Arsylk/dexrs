package y;

import java.util.Iterator;
import java.util.List;

/** Loops whose element goes through a narrowing cast to a subtype of the declared type. */
public class Loops {
    public static int arr(Object[] arr) {
        int n = 0;
        int len = arr.length;
        for (int i = 0; i < len; i++) {
            Object o = (String) arr[i];
            n += o.hashCode();
            n += o.hashCode();
        }
        return n;
    }

    public static int iter(List<?> list) {
        int n = 0;
        Iterator<?> it = list.iterator();
        while (it.hasNext()) {
            Object o = (String) it.next();
            n += o.hashCode();
            n += o.hashCode();
        }
        return n;
    }
}
