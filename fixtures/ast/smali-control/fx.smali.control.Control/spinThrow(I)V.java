// smali-control Lfx/smali/control/Control;->spinThrow(I)V
// tier 1 (expression); verify: ok
package fx.smali.control;

public class Control {
    public static void spinThrow(int i) {
        int i2 = i;
        while (true) {
            int i3 = i2 + -1;
            if (i3 <= 0) {
                break;
            }
            i2 = i3;
        }
        throw new RuntimeException();
    }
}
