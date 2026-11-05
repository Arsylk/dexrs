// java-arith Lfx/java/arith/Arith;->compareFloat(FF)I
// tier 1 (expression); verify: ok
package fx.java.arith;

public class Arith {
    public static int compareFloat(float a, float b) {
        if (a < b) {
            return -1;
        }
        if (a > b) {
            return 1;
        }
        if (a <= b && a >= b) {
            return 0;
        }
        return 2;
    }
}
