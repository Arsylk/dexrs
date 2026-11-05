// smali-payloads Lfx/smali/payloads/Payloads;->interleaved(I)I
// tier 1 (expression); verify: ok
package fx.smali.payloads;

public class Payloads {
    public static int interleaved(int i) {
        int[] arr = new int[2];
        arr[0] = 10;
        arr[1] = 11;
        switch (i) {
            case 1:
                switch (i) {
                    case 1:
                    default:
                }
            case 2:
                return 1;
            default:
                return 0;
        }
    }
}
