// java-trycatch Lfx/java/trycatch/TryCatch;->sharedHandlers(Ljava/lang/String;Ljava/lang/String;)I
// tier 1 (expression); verify: ok
package fx.java.trycatch;

public class TryCatch {
    public static int sharedHandlers(String a, String b) {
        int x = 0;
        label0: {
            int x2 = 0;
            try {
                x2 = Integer.parseInt(a);
            } catch (NumberFormatException e) {
                x = 0;
                break label0;
            }
            x = x2;
        }
        int y = 0;
        label2: {
            int y2 = 0;
            try {
                y2 = Integer.parseInt(b);
            } catch (NumberFormatException e) {
                y = 0;
                break label2;
            }
            y = y2;
        }
        return x + y;
    }
}
