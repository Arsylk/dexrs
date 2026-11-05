// java-switches Lfx/java/switches/Switches;->sparse(I)I
// tier 1 (expression); verify: ok
package fx.java.switches;

public class Switches {
    public static int sparse(int x) {
        switch (x) {
            case -1000:
                return 1;
            case 1:
                return 2;
            case 100:
                return 3;
            case 1000:
                return 4;
            case 100000:
                return 5;
            case Integer.MAX_VALUE:
                return 6;
            default:
                return 0;
        }
    }
}
