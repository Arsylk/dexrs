// kotlin-control Lfx/kotlin/control/ControlKt;->classify(I)Ljava/lang/String;
// tier 1 (expression); verify: ok
package fx.kotlin.control;

public final class ControlKt {
    public static final String classify(int x) {
        String str = null;
        label0: {
            if (x != 0) {
                if (x != 1 && x != 2) {
                    if (x != 3) {
                        if (!(4 <= x && x < 10 ? true : false)) {
                            if (!(10 <= x && x < 100 ? true : false)) {
                                if (x >= 0 && x < 1001 ? true : false) {
                                    str = "lots";
                                    break label0;
                                }
                                str = "out of range";
                                break label0;
                            }
                            str = "many";
                            break label0;
                        }
                        str = "several";
                        break label0;
                    }
                }
                str = "few";
            } else {
                str = "zero";
            }
        }
        return str;
    }
}
