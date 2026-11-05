// kotlin-control Lfx/kotlin/control/ControlKt;->whileLoops(I)I
// tier 1 (expression); verify: ok
package fx.kotlin.control;

public final class ControlKt {
    public static final int whileLoops(int n) {
        int i = 0;
        int acc = 0;
        while (i < n) {
            acc = acc + i;
            i = i + 1;
        }
        do {
            acc = acc + -1;
            i = i + -1;
        } while (i > 0);
        return acc;
    }
}
