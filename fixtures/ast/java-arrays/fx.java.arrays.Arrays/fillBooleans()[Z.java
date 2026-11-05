// java-arrays Lfx/java/arrays/Arrays;->fillBooleans()[Z
// tier 1 (expression); verify: ok
package fx.java.arrays;

public class Arrays {
    public static boolean[] fillBooleans() {
        boolean[] arr = new boolean[5];
        arr[0] = true;
        arr[1] = false;
        arr[2] = true;
        arr[3] = true;
        arr[4] = false;
        return arr;
    }
}
