// java-trycatch Lfx/java/trycatch/TryCatch;->multiCatch(Ljava/lang/String;)I
// tier 1 (expression); verify: ok
package fx.java.trycatch;

public class TryCatch {
    public static int multiCatch(String s) {
        int i = 0;
        label0: {
            RuntimeException e = null;
            try {
                i = Integer.parseInt(s.trim());
                break label0;
            } catch (NumberFormatException e2) {
                e = e2;
            } catch (NullPointerException e3) {
                e = e3;
            }
            return e.getMessage() != null ? -2 : -1;
        }
        return i;
    }
}
