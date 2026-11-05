// smali-control Lfx/smali/control/Control;->spinThrow(I)V
// tier 1 (expression); verify: ok
package fx.smali.control;

public class Control {
    public static void spinThrow(int i) {
        int i2 = i;
        do {
            i2 = i2 + -1;
        } while (i2 > 0);
        throw new RuntimeException();
    }
}
