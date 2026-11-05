// kotlin-control.r8 Lfx/kotlin/control/ControlKt;->labeled([[I)I
// tier 1 (expression); verify: ok
package fx.kotlin.control;

public final class ControlKt {
    public static final int labeled(int[][] arr) {
        arr.getClass();
        int i = arr.length;
        int i2 = 0;
        label0: {
            int i3 = 0;
            label2: while (true) {
                if (i2 >= i) {
                    break label0;
                }
                int i4 = arr[i2].length;
                i3 = 0;
                while (i3 < i4) {
                    int i5 = arr[i2][i3];
                    if (i5 < 0) {
                        break;
                    }
                    if (i5 == 0) {
                        break label2;
                    }
                    i3 = i3 + 1;
                }
                i2 = i2 + 1;
            }
            return i2 * 10 + i3;
        }
        return -1;
    }
}
