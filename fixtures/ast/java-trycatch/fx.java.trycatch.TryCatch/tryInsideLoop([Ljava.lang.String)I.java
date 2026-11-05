// java-trycatch Lfx/java/trycatch/TryCatch;->tryInsideLoop([Ljava/lang/String;)I
// tier 1 (expression); verify: ok
package fx.java.trycatch;

public class TryCatch {
    public static int tryInsideLoop(String[] xs) {
        int acc = 0;
        int i = xs.length;
        int i2 = 0;
        while (i2 < i) {
            String s = xs[i2];
            label2: {
                int i3;
                try {
                    i3 = Integer.parseInt(s);
                } catch (NumberFormatException e) {
                    break label2;
                }
                acc = acc + i3;
                acc = acc + 1;
            }
            i2 = i2 + 1;
        }
        return acc;
    }
}
