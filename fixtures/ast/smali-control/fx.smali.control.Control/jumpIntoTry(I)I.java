// smali-control Lfx/smali/control/Control;->jumpIntoTry(I)I
// tier 1 (expression); verify: ok
package fx.smali.control;

public class Control {
    public static int jumpIntoTry(int i) {
        int i2 = 0;
        try {
            i2 = ((i == 0 ? 0 : 1 / i) + 5) / i;
        } catch (ArithmeticException e) {
            return -1;
        }
        return i2;
    }
}
