// java-loops Lfx/java/loops/Loops;->totalLongs([J)J
// tier 1 (expression); verify: ok
package fx.java.loops;

public class Loops {
    public static long totalLongs(long[] xs) {
        long t = 0L;
        int i = xs.length;
        int i2 = 0;
        while (i2 < i) {
            t = t + xs[i2];
            i2 = i2 + 1;
        }
        return t;
    }
}
