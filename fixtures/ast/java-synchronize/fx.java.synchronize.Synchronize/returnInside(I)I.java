// java-synchronize Lfx/java/synchronize/Synchronize;->returnInside(I)I
// tier 1 (expression); verify: ok
package fx.java.synchronize;

public class Synchronize {
    public int returnInside(int x) {
        synchronized (this.lock) {
            if (x > 0) {
                return x;
            }
            this.count = x;
        }
        return this.count;
    }
}
