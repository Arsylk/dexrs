// java-arrays Lfx/java/arrays/Arrays;->fillFloats()[F
// tier 1 (expression); verify: ok
package fx.java.arrays;

public class Arrays {
    public static float[] fillFloats() {
        float[] arr = new float[5];
        arr[0] = 1.5f;
        arr[1] = -2.25f;
        arr[2] = 0.0f;
        arr[3] = Float.NaN;
        arr[4] = Float.POSITIVE_INFINITY;
        return arr;
    }
}
