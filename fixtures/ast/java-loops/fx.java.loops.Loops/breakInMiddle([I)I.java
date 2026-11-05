// java-loops Lfx/java/loops/Loops;->breakInMiddle([I)I
// tier 1 (expression); verify: ok
package fx.java.loops;

public class Loops {
    public static int breakInMiddle(int[] xs) {
        int i = 0;
        int sum = 0;
        int sum2 = 0;
        label0: {
            int sum3 = 0;
            label1: {
                while (i < xs.length) {
                    sum3 = sum + xs[i];
                    int i2 = i + 1;
                    if (sum3 > 1000) {
                        break label1;
                    }
                    i = i2;
                    sum = sum3;
                }
                sum2 = sum;
                break label0;
            }
            sum2 = sum3;
        }
        return sum2;
    }
}
