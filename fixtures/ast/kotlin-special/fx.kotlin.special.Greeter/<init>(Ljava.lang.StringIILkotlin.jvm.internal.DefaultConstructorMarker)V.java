// kotlin-special Lfx/kotlin/special/Greeter;-><init>(Ljava/lang/String;IILkotlin/jvm/internal/DefaultConstructorMarker;)V
// tier 1 (expression); verify: ok
package fx.kotlin.special;

import kotlin.jvm.internal.DefaultConstructorMarker;

public final class Greeter {
    /* synthetic */
    public Greeter(String str, int i, int i2, DefaultConstructorMarker defaultConstructorMarker) {
        this((i2 & 1) == 0 ? str : "hi", (i2 & 2) == 0 ? i : 1);
    }
}
