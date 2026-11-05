// java-arith Lfx/java/arith/Arith;->compareLong(JJ)I
// tier 1 (expression); verify: ok
package fx.java.arith;

public class Arith {
    public static int compareLong(long a, long b) {
        if (a < b) {
            return -1;
        }
        if (a > b) {
            return 1;
        }
        if (a != b) {
            return 2;
        }
        return 0;
    }
}
