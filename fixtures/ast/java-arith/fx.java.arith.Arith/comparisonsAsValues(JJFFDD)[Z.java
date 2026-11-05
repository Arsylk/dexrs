// java-arith Lfx/java/arith/Arith;->comparisonsAsValues(JJFFDD)[Z
// tier 1 (expression); verify: ok
package fx.java.arith;

public class Arith {
    public static boolean[] comparisonsAsValues(long l, long m, float f, float g, double d, double e) {
        boolean z = l >= m ? false : true;
        boolean z2 = l < m ? false : true;
        boolean z3 = !(f < g) ? false : true;
        boolean z4 = !(f > g) ? false : true;
        boolean z5 = !(d <= e) ? false : true;
        boolean[] arr = new boolean[6];
        arr[0] = z;
        arr[1] = z2;
        arr[2] = z3;
        arr[3] = z4;
        arr[4] = z5;
        arr[5] = d == e ? false : true;
        return arr;
    }
}
