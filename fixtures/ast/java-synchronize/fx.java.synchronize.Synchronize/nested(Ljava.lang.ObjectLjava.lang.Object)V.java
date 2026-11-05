// java-synchronize Lfx/java/synchronize/Synchronize;->nested(Ljava/lang/Object;Ljava/lang/Object;)V
// tier 1 (expression); verify: ok
package fx.java.synchronize;

public class Synchronize {
    public void nested(Object a, Object b) {
        synchronized (a) {
            this.count = this.count + 1;
            synchronized (b) {
                this.count = this.count + 1;
            }
            this.count = this.count + 1;
        }
    }
}
