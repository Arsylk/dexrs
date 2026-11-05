// java-synchronize Lfx/java/synchronize/Synchronize;->tryAroundBlock(Ljava/lang/Runnable;)V
// tier 1 (expression); verify: ok
package fx.java.synchronize;

public class Synchronize {
    public void tryAroundBlock(Runnable r) {
        try {
            synchronized (this.lock) {
                r.run();
            }
        } finally {
            this.count = this.count + 1;
        }
    }
}
