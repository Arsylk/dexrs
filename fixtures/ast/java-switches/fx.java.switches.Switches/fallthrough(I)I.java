// java-switches Lfx/java/switches/Switches;->fallthrough(I)I
// tier 1 (expression); verify: ok
package fx.java.switches;

public class Switches {
    public static int fallthrough(int x) {
        int y = 0;
        label0: {
            int y2 = 0;
            label1: {
                int y3 = 0;
                switch (x) {
                    case 1:
                        y2 = 0 + 1;
                        break label1;
                    case 2:
                        y2 = 0;
                        break label1;
                    case 3:
                        y3 = 0 + 3;
                        break;
                    case 4:
                    case 5:
                        y3 = 0;
                        break;
                    default:
                        y = -1;
                        break label0;
                }
                y = y3 + 45;
                break label0;
            }
            y = y2 + 2;
        }
        return y;
    }
}
