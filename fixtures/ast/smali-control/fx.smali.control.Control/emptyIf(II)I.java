// smali-control Lfx/smali/control/Control;->emptyIf(II)I
// tier 1 (expression); verify: ok
package fx.smali.control;

public class Control {
    public static int emptyIf(int i, int i2) {
        if (i == i2) {
        }
        if (i != i2) {
        }
        return i;
    }
}
