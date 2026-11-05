// java-trycatch Lfx/java/trycatch/TryCatch;->nestedFinally(Lfx/java/trycatch/TryCatch$Res;)I
// tier 1 (expression); verify: ok
package fx.java.trycatch;

import java.io.IOException;

public class TryCatch {
    public static int nestedFinally(TryCatch$Res r) {
        int i = 0;
        try {
            i = r.value();
        } catch (Throwable e) {
            try {
                try {
                    r.close();
                } catch (IOException e2) {
                    counter = counter + -1;
                }
            } catch (Throwable e3) {
                counter = counter + 1;
                throw e3;
            }
            counter = counter + 1;
            throw e;
        }
        try {
            try {
                r.close();
            } catch (IOException e) {
                counter = counter + -1;
            }
        } catch (Throwable e) {
            counter = counter + 1;
            throw e;
        }
        counter = counter + 1;
        return i;
    }
}
