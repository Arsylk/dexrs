// java-conditions Lfx/java/conditions/Conditions;->isNull(Ljava/lang/Object;)Z
// tier 1 (expression); verify: ok
package fx.java.conditions;

public class Conditions {
    public static boolean isNull(Object o) {
        return o != null ? false : true;
    }
}
