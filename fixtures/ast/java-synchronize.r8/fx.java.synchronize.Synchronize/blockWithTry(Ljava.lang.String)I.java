// java-synchronize.r8 Lfx/java/synchronize/Synchronize;->blockWithTry(Ljava/lang/String;)I
// tier 1 (expression); verify: ok
package fx.java.synchronize;

public class Synchronize {
    public int blockWithTry(String str) {
        synchronized (this.lock) {
            int i = 0;
            try {
                i = Integer.parseInt(str);
            } catch (NumberFormatException e) {
                return -1;
            }
            return i;
        }
    }
}
