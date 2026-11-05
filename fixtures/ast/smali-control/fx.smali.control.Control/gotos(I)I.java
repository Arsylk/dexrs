// smali-control Lfx/smali/control/Control;->gotos(I)I
// tier 1 (expression); verify: ok
package fx.smali.control;

public class Control {
    public static int gotos(int i) {
        if (i == 0) {
            return 0;
        }
        return 1;
    }
}
