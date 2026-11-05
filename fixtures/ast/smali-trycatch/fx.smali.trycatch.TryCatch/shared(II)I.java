// smali-trycatch Lfx/smali/trycatch/TryCatch;->shared(II)I
// tier 1 (expression); verify: ok
package fx.smali.trycatch;

public class TryCatch {
    public static int shared(int i, int i2) {
        int i3 = 0;
        try {
            i3 = i / i2 + 1 + i2 / i;
        } catch (ArithmeticException e) {
            return -1;
        } catch (Throwable e) {
            return -2;
        }
        return i3;
    }
}
