// java-java17 Lfx/java/java17/Records;->localRecord(II)Ljava/lang/String;
// tier 1 (expression); verify: ok
package fx.java.java17;

public final class Records {
    public static String localRecord(int a, int b) {
        Records$1MinMax m = a >= b ? new Records$1MinMax(b, a) : new Records$1MinMax(a, b);
        String str = String.valueOf(m);
        int i = m.spread();
        return new StringBuilder().append(str).append("=").append(i).toString();
    }
}
