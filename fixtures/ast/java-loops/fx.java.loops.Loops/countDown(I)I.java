// java-loops Lfx/java/loops/Loops;->countDown(I)I
// tier 1 (expression); verify: ok
package fx.java.loops;

public class Loops {
    public static int countDown(int n) {
        int steps = 0;
        int i = n;
        while (i > 0) {
            steps = steps + 1;
            i = i + -3;
        }
        return steps;
    }
}
