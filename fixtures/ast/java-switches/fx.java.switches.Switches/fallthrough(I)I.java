// java-switches Lfx/java/switches/Switches;->fallthrough(I)I
// tier 1 (expression); verify: ok
package fx.java.switches;

public class Switches {
    public static int fallthrough(int x) {
        int y = 0;
        switch (x) {
            case 1:
                y = y + 1;
            case 2:
                y = y + 2;
                break;
            case 3:
                y = y + 3;
            case 4:
            case 5:
                y = y + 45;
                break;
            default:
                y = -1;
        }
        return y;
    }
}
