// java-synchronize Lfx/java/synchronize/Synchronize;->block()V
// tier 1 (expression); verify: ok
package fx.java.synchronize;

public class Synchronize {
    public void block() {
        synchronized (this.lock) {
            this.count = this.count + 1;
        }
    }
}
