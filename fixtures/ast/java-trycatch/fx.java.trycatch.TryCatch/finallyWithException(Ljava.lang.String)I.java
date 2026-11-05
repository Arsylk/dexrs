// java-trycatch Lfx/java/trycatch/TryCatch;->finallyWithException(Ljava/lang/String;)I
// tier 1 (expression); verify: ok
package fx.java.trycatch;

public class TryCatch {
    public static int finallyWithException(String s) {
        int i = 0;
        try {
            i = Integer.parseInt(s);
        } catch (NumberFormatException e) {
            counter = counter + 1;
            return -1;
        } catch (Throwable e) {
            counter = counter + 1;
            throw e;
        }
        counter = counter + 1;
        return i;
    }
}
