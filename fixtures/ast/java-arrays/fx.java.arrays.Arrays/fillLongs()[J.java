// java-arrays Lfx/java/arrays/Arrays;->fillLongs()[J
// tier 1 (expression); verify: ok
package fx.java.arrays;

public class Arrays {
    public static long[] fillLongs() {
        long[] arr = new long[7];
        arr[0] = 1L;
        arr[1] = 2L;
        arr[2] = Long.MAX_VALUE;
        arr[3] = Long.MIN_VALUE;
        arr[4] = -1L;
        arr[5] = 81985529216486895L;
        arr[6] = 0L;
        return arr;
    }
}
