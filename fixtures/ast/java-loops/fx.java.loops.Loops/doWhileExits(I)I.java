// java-loops Lfx/java/loops/Loops;->doWhileExits(I)I
// tier 1 (expression); verify: ok
package fx.java.loops;

public class Loops {
    public static int doWhileExits(int n) {
        int i = 0;
        int acc = 0;
        int acc2 = 0;
        label0: {
            while (true) {
                int i2 = i + 1;
                int acc3 = 0;
                if (i2 % 3 != 0) {
                    if (acc > 50) {
                        break;
                    }
                    acc3 = acc + i2;
                } else {
                    acc3 = acc;
                }
                if (i2 >= n) {
                    acc2 = acc3;
                    break label0;
                }
                i = i2;
                acc = acc3;
            }
            acc2 = acc;
        }
        return acc2;
    }
}
