// smali-payloads Lfx/smali/payloads/Payloads;->interleaved(I)I
// tier 1 (expression); verify: ok
package fx.smali.payloads;

public class Payloads {
    public static int interleaved(int i) {
        int[] arr = new int[2];
        arr[0] = 10;
        arr[1] = 11;
        label1: switch (i) {
            case 1:
                switch (i) {
                    case 1:
                    default:
                        break label1;
                }
            case 2:
                break;
            default:
                return 0;
        }
        return 1;
    }
}
