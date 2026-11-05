// java-invokedynamic Lfx/java/invokedynamic/InvokeDynamic;->multiCapture(IJDLjava/lang/String;)Ljava/util/function/Supplier;
// tier 1 (expression); verify: no Java form: invoke-custom
package fx.java.invokedynamic;

import java.util.function.Supplier;

public class InvokeDynamic {
    public static Supplier multiCapture(int a, long b, double c, String d) {
        return /* invoke-custom call_site@8 in dex#0 */ dexrs$raw(d, a, b, c);
    }
}
