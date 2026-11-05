// smali-trycatch Lfx/smali/trycatch/TryCatch;->adjacent(I)I
// tier 1 (expression); verify: ok
package fx.smali.trycatch;

public class TryCatch {
    public static int adjacent(int i) {
        int i2 = 0;
        try {
            i2 = 0 / i;
        } catch (ArithmeticException e) {
            return 1;
        }
        int i3 = 0;
        try {
            i3 = i2 / i;
        } catch (ArithmeticException e) {
            return 2;
        }
        int i4 = 0;
        try {
            i4 = i3 / i;
        } catch (ArithmeticException e) {
            return 3;
        }
        return i4;
    }
}
