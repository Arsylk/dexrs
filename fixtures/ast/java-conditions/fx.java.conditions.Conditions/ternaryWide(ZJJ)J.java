// java-conditions Lfx/java/conditions/Conditions;->ternaryWide(ZJJ)J
// tier 1 (expression); verify: ok
package fx.java.conditions;

public class Conditions {
    public static long ternaryWide(boolean f, long a, long b) {
        return Math.max(!f ? b : a, !f ? a : b);
    }
}
