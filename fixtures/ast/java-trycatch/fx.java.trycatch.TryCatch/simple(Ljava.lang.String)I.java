// java-trycatch Lfx/java/trycatch/TryCatch;->simple(Ljava/lang/String;)I
// tier 1 (expression); verify: ok
package fx.java.trycatch;

public class TryCatch {
    public static int simple(String s) {
        int i = 0;
        try {
            i = Integer.parseInt(s);
        } catch (NumberFormatException e) {
            return -1;
        }
        return i;
    }
}
