// java-debuginfo Lfx/java/debuginfo/DebugInfo;->loops(I)I
// tier 1 (expression); verify: ok
package fx.java.debuginfo;

public class DebugInfo {
    public static int loops(int n) {
        int acc = 0;
        int i = 0;
        while (i < n) {
            acc = acc + i;
            i = i + 1;
        }
        long j = (long) n;
        while (j > 0L) {
            acc = acc + (int) j;
            j = j - 1L;
        }
        int k = 0;
        while (k < n) {
            acc = acc + k * 2;
            k = k + 1;
        }
        return acc;
    }
}
