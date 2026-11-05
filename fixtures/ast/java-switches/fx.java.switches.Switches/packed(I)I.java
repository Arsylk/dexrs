// java-switches Lfx/java/switches/Switches;->packed(I)I
// tier 1 (expression); verify: ok
package fx.java.switches;

public class Switches {
    public static int packed(int x) {
        switch (x) {
            case 0:
                return 10;
            case 1:
                return 11;
            case 2:
                return 12;
            case 3:
                return 13;
            case 4:
                return 14;
            default:
                return -1;
        }
    }
}
