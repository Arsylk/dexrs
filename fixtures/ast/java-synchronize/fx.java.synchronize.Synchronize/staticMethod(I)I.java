// java-synchronize Lfx/java/synchronize/Synchronize;->staticMethod(I)I
// tier 1 (expression); verify: ok
package fx.java.synchronize;

public class Synchronize {
    public static synchronized int staticMethod(int x) {
        total = total + x;
        return total;
    }
}
