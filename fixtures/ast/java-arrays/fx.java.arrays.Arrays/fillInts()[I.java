// java-arrays Lfx/java/arrays/Arrays;->fillInts()[I
// tier 1 (expression); verify: ok
package fx.java.arrays;

public class Arrays {
    public static int[] fillInts() {
        int[] arr = new int[7];
        arr[0] = 1;
        arr[1] = 2;
        arr[2] = 3;
        arr[3] = Integer.MAX_VALUE;
        arr[4] = Integer.MIN_VALUE;
        arr[5] = -1;
        arr[6] = 305419896;
        return arr;
    }
}
