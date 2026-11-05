// java-conditions Lfx/java/conditions/Conditions;->mixed(ZZZ)I
// tier 1 (expression); verify: ok
package fx.java.conditions;

public class Conditions {
    public static int mixed(boolean a, boolean b, boolean c) {
        if ((a && b) || (!a && c)) {
            return 1;
        }
        if (!a && (!b || c)) {
            if (b || !c) {
                return 0;
            }
        }
        return 2;
    }
}
