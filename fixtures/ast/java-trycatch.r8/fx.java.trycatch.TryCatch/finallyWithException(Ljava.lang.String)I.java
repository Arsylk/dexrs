// java-trycatch.r8 Lfx/java/trycatch/TryCatch;->finallyWithException(Ljava/lang/String;)I
// tier 1 (expression); verify: ok
package fx.java.trycatch;

public class TryCatch {
    public static int finallyWithException(String str) {
        int i;
        try {
            i = Integer.parseInt(str);
        } catch (NumberFormatException e) {
            return -1;
        } finally {
            counter = counter + 1;
        }
        return i;
    }
}
