// java-loops Lfx/java/loops/Loops;->totalLongs([J)J
// tier 1 (expression); verify: ok
package fx.java.loops;

public class Loops {
    public static long totalLongs(long[] xs) {
        int i = xs.length;
        int i2 = 0;
        long t = 0L;
        while (i2 < i) {
            long t2 = t + xs[i2];
            i2 = i2 + 1;
            t = t2;
        }
        return t;
    }
}
