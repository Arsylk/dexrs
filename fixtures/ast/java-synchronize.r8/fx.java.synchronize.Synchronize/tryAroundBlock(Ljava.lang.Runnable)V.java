// java-synchronize.r8 Lfx/java/synchronize/Synchronize;->tryAroundBlock(Ljava/lang/Runnable;)V
// tier 1 (expression); verify: ok
package fx.java.synchronize;

public class Synchronize {
    public void tryAroundBlock(Runnable runnable) {
        try {
            synchronized (this.lock) {
                runnable.run();
            }
        } finally {
            this.count = this.count + 1;
        }
    }
}
