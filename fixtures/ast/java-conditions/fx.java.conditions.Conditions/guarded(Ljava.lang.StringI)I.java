// java-conditions Lfx/java/conditions/Conditions;->guarded(Ljava/lang/String;I)I
// tier 1 (expression); verify: ok
package fx.java.conditions;

public class Conditions {
    public static int guarded(String s, int n) {
        if (s != null && s.length() > n) {
            return 1;
        }
        if (s != null) {
            if (!s.isEmpty()) {
                return 3;
            }
        }
        return 2;
    }
}
