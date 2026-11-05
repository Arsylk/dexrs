// java-arith Lfx/java/arith/Arith;->comparisonsAsValues(JJFFDD)[Z
// tier 1 (expression); verify: ok
package fx.java.arith;

public class Arith {
    public static boolean[] comparisonsAsValues(long l, long m, float f, float g, double d, double e) {
        boolean[] arr = new boolean[6];
        arr[0] = l >= m ? false : true;
        arr[1] = l < m ? false : true;
        arr[2] = !(f < g) ? false : true;
        arr[3] = !(f > g) ? false : true;
        arr[4] = !(d <= e) ? false : true;
        arr[5] = d == e ? false : true;
        return arr;
    }
}
