// kotlin-control Lfx/kotlin/control/ControlKt;->whileLoops(I)I
// tier 1 (expression); verify: ok
package fx.kotlin.control;

public final class ControlKt {
    public static final int whileLoops(int n) {
        int i = 0;
        int acc = 0;
        int acc2 = 0;
        int i2 = 0;
        while (true) {
            if (i >= n) {
                acc2 = acc;
                i2 = i;
                break;
            }
            acc = acc + i;
            i = i + 1;
        }
        int acc3 = 0;
        while (true) {
            acc3 = acc2 + -1;
            int i3 = i2 + -1;
            if (i3 <= 0) {
                break;
            }
            acc2 = acc3;
            i2 = i3;
        }
        return acc3;
    }
}
