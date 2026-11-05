// java-synchronize Lfx/java/synchronize/Synchronize;->waitNotify()V
// tier 1 (expression); verify: ok
package fx.java.synchronize;

public class Synchronize {
    public void waitNotify() {
        synchronized (this.lock) {
            Object obj = null;
            while (true) {
                int i = this.count;
                obj = this.lock;
                if (i != 0) {
                    break;
                }
                obj.wait();
            }
            obj.notifyAll();
        }
    }
}
