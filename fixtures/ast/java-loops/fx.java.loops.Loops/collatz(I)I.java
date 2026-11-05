// java-loops Lfx/java/loops/Loops;->collatz(I)I
// tier 1 (expression); verify: ok
package fx.java.loops;

public class Loops {
    public static int collatz(int n) {
        int n2 = n;
        int steps = 0;
        while (n2 != 1) {
            n2 = (n2 & 1) != 0 ? n2 * 3 + 1 : n2 / 2;
            steps = steps + 1;
        }
        return steps;
    }
}
