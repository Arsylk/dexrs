// java-arith Lfx/java/arith/Arith;->mixedWidths(IJFD)D
// tier 1 (expression); verify: ok
package fx.java.arith;

public class Arith {
    public static double mixedWidths(int a, long b, float c, double d) {
        return (double) ((float) ((long) a * b) + (float) a * c) + (double) b * d + (double) a / 3.0d;
    }
}
