// java-arrays Lfx/java/arrays/Arrays;->fillBytes()[B
// tier 1 (expression); verify: ok
package fx.java.arrays;

public class Arrays {
    public static byte[] fillBytes() {
        byte[] arr = new byte[7];
        arr[0] = (byte) 1;
        arr[1] = (byte) -2;
        arr[2] = (byte) 3;
        arr[3] = Byte.MAX_VALUE;
        arr[4] = Byte.MIN_VALUE;
        arr[5] = (byte) 0;
        arr[6] = (byte) 42;
        return arr;
    }
}
