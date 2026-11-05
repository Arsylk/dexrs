// java-trycatch Lfx/java/trycatch/TryCatch;->oneResource(Lfx/java/trycatch/TryCatch$Res;)I
// tier 1 (expression); verify: ok
package fx.java.trycatch;

public class TryCatch {
    public static int oneResource(TryCatch$Res r) {
        int i;
        try {
            TryCatch$Res x = r;
            i = r.value();
        } catch (Throwable e) {
            if (r != null) {
                try {
                    r.close();
                } catch (Throwable e2) {
                    e.addSuppressed(e2);
                }
            }
            throw e;
        }
        if (r != null) {
            r.close();
        }
        return i;
    }
}
