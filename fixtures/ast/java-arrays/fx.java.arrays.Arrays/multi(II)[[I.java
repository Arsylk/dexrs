// java-arrays Lfx/java/arrays/Arrays;->multi(II)[[I
// tier 1 (expression); verify: ok
package fx.java.arrays;

import java.lang.reflect.Array;

public class Arrays {
    public static int[][] multi(int a, int b) {
        int[] arr = new int[2];
        arr[1] = b;
        arr[0] = a;
        return (int[][]) Array.newInstance(Integer.TYPE, arr);
    }
}
