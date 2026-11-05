// java-trycatch Lfx/java/trycatch/TryCatch;->handlerThrows(Ljava/lang/String;)I
// tier 1 (expression); verify: ok
package fx.java.trycatch;

public class TryCatch {
    public static int handlerThrows(String s) {
        int i = 0;
        try {
            try {
                i = Integer.parseInt(s);
            } catch (NumberFormatException e) {
                throw new UnsupportedOperationException(e);
            }
        } catch (UnsupportedOperationException e) {
            return -1;
        }
        return i;
    }
}
