// java-arrays Lfx/java/arrays/Arrays;->fillDoubles()[D
// tier 1 (expression); verify: ok
package fx.java.arrays;

public class Arrays {
    public static double[] fillDoubles() {
        double[] arr = new double[5];
        arr[0] = 1.5d;
        arr[1] = -2.25d;
        arr[2] = Double.NaN;
        arr[3] = Double.NEGATIVE_INFINITY;
        arr[4] = 1e300d;
        return arr;
    }
}
