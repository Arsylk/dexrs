// java-conditions Lfx/java/conditions/Conditions;->and(II)Z
// tier 1 (expression); verify: ok
package fx.java.conditions;

public class Conditions {
    public static boolean and(int a, int b) {
        return a > 0 && b > 0 ? true : false;
    }
}
