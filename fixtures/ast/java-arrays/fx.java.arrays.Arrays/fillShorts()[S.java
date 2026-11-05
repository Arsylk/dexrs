// java-arrays Lfx/java/arrays/Arrays;->fillShorts()[S
// tier 1 (expression); verify: ok
package fx.java.arrays;

public class Arrays {
    public static short[] fillShorts() {
        short[] arr = new short[6];
        arr[0] = (short) 1;
        arr[1] = (short) -2;
        arr[2] = (short) 300;
        arr[3] = Short.MAX_VALUE;
        arr[4] = Short.MIN_VALUE;
        arr[5] = (short) 7;
        return arr;
    }
}
