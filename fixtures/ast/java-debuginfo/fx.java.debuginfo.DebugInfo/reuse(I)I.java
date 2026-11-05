// java-debuginfo Lfx/java/debuginfo/DebugInfo;->reuse(I)I
// tier 1 (expression); verify: ok
package fx.java.debuginfo;

public class DebugInfo {
    public static int reuse(int n) {
        int x = n;
        n = n + 1;
        n = new StringBuilder().append("s").append(n).toString().length();
        n = (int) (long) n;
        return n;
    }
}
