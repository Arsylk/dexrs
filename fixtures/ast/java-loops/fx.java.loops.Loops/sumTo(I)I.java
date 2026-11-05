// java-loops Lfx/java/loops/Loops;->sumTo(I)I
// tier 1 (expression); verify: ok
package fx.java.loops;

public class Loops {
    public static int sumTo(int n) {
        int s = 0;
        int i = 1;
        while (i <= n) {
            s = s + i;
            i = i + 1;
        }
        return s;
    }
}
