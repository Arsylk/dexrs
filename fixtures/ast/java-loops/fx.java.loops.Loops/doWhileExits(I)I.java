// java-loops Lfx/java/loops/Loops;->doWhileExits(I)I
// tier 1 (expression); verify: ok
package fx.java.loops;

public class Loops {
    public static int doWhileExits(int n) {
        int i = 0;
        int acc = 0;
        do {
            i = i + 1;
            if (i % 3 != 0) {
                if (acc > 50) {
                    break;
                }
                acc = acc + i;
            }
        } while (i < n);
        return acc;
    }
}
