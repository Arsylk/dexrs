// java-switches Lfx/java/switches/Switches;->inLoop([I)I
// tier 1 (expression); verify: ok
package fx.java.switches;

public class Switches {
    public static int inLoop(int[] xs) {
        int acc = 0;
        int i = xs.length;
        int i2 = 0;
        while (i2 < i) {
            label2: {
                switch (xs[i2]) {
                    case 0:
                        break label2;
                    case 1:
                        acc = acc + 1;
                        break;
                    case 2:
                        acc = acc + 2;
                        break;
                    default:
                        acc = acc + -1;
                }
                acc = acc * 2;
            }
            i2 = i2 + 1;
        }
        return acc;
    }
}
