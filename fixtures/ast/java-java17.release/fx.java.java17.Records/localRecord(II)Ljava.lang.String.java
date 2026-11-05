// java-java17.release Lfx/java/java17/Records;->localRecord(II)Ljava/lang/String;
// tier 1 (expression); verify: ok
package fx.java.java17;

public final class Records {
    public static String localRecord(int i, int i2) {
        Records$1MinMax obj = i >= i2 ? new Records$1MinMax(i2, i) : new Records$1MinMax(i, i2);
        String str = String.valueOf(obj);
        int i3 = obj.spread();
        StringBuilder sb = new StringBuilder();
        sb.append(str);
        sb.append("=");
        sb.append(i3);
        return sb.toString();
    }
}
