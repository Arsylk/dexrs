// smali-trycatch Lfx/smali/trycatch/TryCatch;->handlerInTry(I)I
// tier 1 (expression); verify: ok
package fx.smali.trycatch;

public class TryCatch {
    public static int handlerInTry(int i) {
        int i2 = 0;
        try {
            try {
                i2 = 0 / i;
            } catch (ArithmeticException e) {
                return 1 / i;
            }
        } catch (RuntimeException e) {
            int i3 = 0;
            try {
                i3 = e.getMessage().length();
            } catch (NullPointerException e2) {
                return 3;
            }
            return i3;
        }
        return i2;
    }
}
