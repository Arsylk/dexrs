// java-synchronize Lfx/java/synchronize/Synchronize;->blockWithTry(Ljava/lang/String;)I
// tier 1 (expression); verify: ok
package fx.java.synchronize;

public class Synchronize {
    public int blockWithTry(String s) {
        synchronized (this.lock) {
            int i = 0;
            try {
                i = Integer.parseInt(s);
            } catch (NumberFormatException e) {
                return -1;
            }
            return i;
        }
    }
}
