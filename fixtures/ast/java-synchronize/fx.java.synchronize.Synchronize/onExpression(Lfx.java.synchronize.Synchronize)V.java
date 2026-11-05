// java-synchronize Lfx/java/synchronize/Synchronize;->onExpression(Lfx/java/synchronize/Synchronize;)V
// tier 1 (expression); verify: ok
package fx.java.synchronize;

public class Synchronize {
    public void onExpression(Synchronize other) {
        synchronized (other != null ? other.lock : this.lock) {
            this.count = this.count + 1;
        }
    }
}
