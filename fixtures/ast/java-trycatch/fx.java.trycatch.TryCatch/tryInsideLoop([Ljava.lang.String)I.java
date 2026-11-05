// java-trycatch Lfx/java/trycatch/TryCatch;->tryInsideLoop([Ljava/lang/String;)I
// tier 1 (expression); verify: ok
package fx.java.trycatch;

public class TryCatch {
    public static int tryInsideLoop(String[] xs) {
        int i = xs.length;
        int i2 = 0;
        int acc = 0;
        while (i2 < i) {
            String s = xs[i2];
            int acc2 = 0;
            label2: {
                int i3 = 0;
                try {
                    i3 = Integer.parseInt(s);
                } catch (NumberFormatException e) {
                    acc2 = acc;
                    break label2;
                }
                acc2 = acc + i3 + 1;
            }
            i2 = i2 + 1;
            acc = acc2;
        }
        return acc;
    }
}
