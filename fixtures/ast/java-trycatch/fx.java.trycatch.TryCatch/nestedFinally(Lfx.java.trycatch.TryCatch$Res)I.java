// java-trycatch Lfx/java/trycatch/TryCatch;->nestedFinally(Lfx/java/trycatch/TryCatch$Res;)I
// tier 1 (expression); verify: ok
package fx.java.trycatch;

import java.io.IOException;

public class TryCatch {
    public static int nestedFinally(TryCatch$Res r) {
        int i;
        try {
            i = r.value();
        } finally {
            try {
                r.close();
            } catch (IOException e) {
                counter = counter + -1;
            } finally {
                counter = counter + 1;
            }
        }
        return i;
    }
}
