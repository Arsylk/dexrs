// java-trycatch Lfx/java/trycatch/TryCatch;->sharedHandlers(Ljava/lang/String;Ljava/lang/String;)I
// tier 1 (expression); verify: ok
package fx.java.trycatch;

public class TryCatch {
    public static int sharedHandlers(String a, String b) {
        int x;
        try {
            x = Integer.parseInt(a);
        } catch (NumberFormatException e) {
            x = 0;
        }
        int y;
        try {
            y = Integer.parseInt(b);
        } catch (NumberFormatException e) {
            y = 0;
        }
        return x + y;
    }
}
