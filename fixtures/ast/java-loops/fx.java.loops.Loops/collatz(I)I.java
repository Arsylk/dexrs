// java-loops Lfx/java/loops/Loops;->collatz(I)I
// tier 1 (expression); verify: ok
package fx.java.loops;

public class Loops {
    public static int collatz(int n) {
        int steps = 0;
        while (n != 1) {
            n = (n & 1) != 0 ? n * 3 + 1 : n / 2;
            steps = steps + 1;
        }
        return steps;
    }
}
