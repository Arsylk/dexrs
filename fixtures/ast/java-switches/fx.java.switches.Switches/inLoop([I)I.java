// java-switches Lfx/java/switches/Switches;->inLoop([I)I
// tier 1 (expression); verify: ok
package fx.java.switches;

public class Switches {
    public static int inLoop(int[] xs) {
        int i = xs.length;
        int i2 = 0;
        int acc = 0;
        while (i2 < i) {
            int acc2 = 0;
            label2: {
                int acc3 = 0;
                switch (xs[i2]) {
                    case 0:
                        acc2 = acc;
                        break label2;
                    case 1:
                        acc3 = acc + 1;
                        break;
                    case 2:
                        acc3 = acc + 2;
                        break;
                    default:
                        acc3 = acc + -1;
                }
                acc2 = acc3 * 2;
            }
            i2 = i2 + 1;
            acc = acc2;
        }
        return acc;
    }
}
