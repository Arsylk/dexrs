// java-loops Lfx/java/loops/Loops;->breakInMiddle([I)I
// tier 1 (expression); verify: ok
package fx.java.loops;

public class Loops {
    public static int breakInMiddle(int[] xs) {
        int i = 0;
        int sum = 0;
        while (i < xs.length) {
            sum = sum + xs[i];
            i = i + 1;
            if (sum > 1000) {
                break;
            }
        }
        return sum;
    }
}
