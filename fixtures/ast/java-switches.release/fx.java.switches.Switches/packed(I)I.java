// java-switches.release Lfx/java/switches/Switches;->packed(I)I
// tier 1 (expression); verify: ok
package fx.java.switches;

public class Switches {
    public static int packed(int i) {
        if (i == 0) {
            return 10;
        }
        if (i == 1) {
            return 11;
        }
        if (i == 2) {
            return 12;
        }
        if (i == 3) {
            return 13;
        }
        if (i == 4) {
            return 14;
        }
        return -1;
    }
}
