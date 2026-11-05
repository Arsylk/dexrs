// java-trycatch Lfx/java/trycatch/TryCatch;->nested(Ljava/lang/String;)I
// tier 1 (expression); verify: ok
package fx.java.trycatch;

public class TryCatch {
    public static int nested(String s) {
        int i = 0;
        try {
            try {
                i = Integer.parseInt(s);
            } catch (NumberFormatException e) {
                if (s.isEmpty()) {
                    throw new IllegalStateException("empty", e);
                }
                return -1;
            }
        } catch (IllegalStateException e) {
            return -2;
        }
        return i;
    }
}
