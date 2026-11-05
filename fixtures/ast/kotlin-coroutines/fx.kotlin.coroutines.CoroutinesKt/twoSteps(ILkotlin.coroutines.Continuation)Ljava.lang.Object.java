// kotlin-coroutines Lfx/kotlin/coroutines/CoroutinesKt;->twoSteps(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;
// tier 1 (expression); verify: ok
package fx.kotlin.coroutines;

import kotlin.ResultKt;
import kotlin.coroutines.Continuation;
import kotlin.coroutines.intrinsics.IntrinsicsKt;
import kotlin.coroutines.jvm.internal.Boxing;

public final class CoroutinesKt {
    public static final Object twoSteps(int x, Continuation $completion) {
        Continuation $continuation;
        label0: {
            if ($completion instanceof CoroutinesKt$twoSteps$1) {
                CoroutinesKt$twoSteps$1 obj = (CoroutinesKt$twoSteps$1) $completion;
                if ((obj.label & Integer.MIN_VALUE) != 0) {
                    obj.label = obj.label - Integer.MIN_VALUE;
                    $continuation = obj;
                    break label0;
                }
            }
            $continuation = new CoroutinesKt$twoSteps$1($completion);
        }
        Object $result;
        int a;
        int b;
        label2: {
            Object obj;
            label3: {
                $result = $continuation.result;
                obj = IntrinsicsKt.getCOROUTINE_SUSPENDED();
                switch ($continuation.label) {
                    case 0:
                        ResultKt.throwOnFailure($result);
                        $continuation.I$0 = x;
                        $continuation.label = 1;
                        $result = await($continuation);
                        if ($result != obj) {
                            break;
                        }
                        return obj;
                    case 1:
                        x = $continuation.I$0;
                        ResultKt.throwOnFailure($result);
                        break;
                    case 2:
                        a = $continuation.I$1;
                        x = $continuation.I$0;
                        ResultKt.throwOnFailure($result);
                        break label3;
                    case 3:
                        b = $continuation.I$2;
                        a = $continuation.I$1;
                        x = $continuation.I$0;
                        ResultKt.throwOnFailure($result);
                        break label2;
                    default:
                        throw new IllegalStateException("call to 'resume' before 'invoke' with coroutine");
                }
                a = ((Number) $result).intValue();
                $continuation.I$0 = x;
                $continuation.I$1 = a;
                $continuation.label = 2;
                $result = immediate(a, $continuation);
                if ($result == obj) {
                    return obj;
                }
            }
            b = ((Number) $result).intValue();
            $continuation.I$0 = x;
            $continuation.I$1 = a;
            $continuation.I$2 = b;
            $continuation.label = 3;
            $result = await($continuation);
            if ($result == obj) {
                return obj;
            }
        }
        return Boxing.boxInt(x + a + b + ((Number) $result).intValue());
    }
}
