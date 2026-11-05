// kotlin-coroutines Lfx/kotlin/coroutines/CoroutinesKt;->twoSteps(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;
// tier 1 (expression); verify: ok
package fx.kotlin.coroutines;

import kotlin.ResultKt;
import kotlin.coroutines.Continuation;
import kotlin.coroutines.intrinsics.IntrinsicsKt;
import kotlin.coroutines.jvm.internal.Boxing;

public final class CoroutinesKt {
    public static final Object twoSteps(int x, Continuation $completion) {
        Continuation $continuation = null;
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
        Object obj = null;
        int x2 = 0;
        int a = 0;
        int b = 0;
        label2: {
            Object obj2 = null;
            Object obj3 = null;
            int x3 = 0;
            int a2 = 0;
            label3: {
                Object $result = $continuation.result;
                obj2 = IntrinsicsKt.getCOROUTINE_SUSPENDED();
                Object obj4 = null;
                int x4 = 0;
                switch ($continuation.label) {
                    case 0: {
                        ResultKt.throwOnFailure($result);
                        $continuation.I$0 = x;
                        $continuation.label = 1;
                        Object obj5 = await($continuation);
                        if (obj5 != obj2) {
                            obj4 = obj5;
                            x4 = x;
                            break;
                        }
                        return obj2;
                    }
                    case 1: {
                        int x5 = $continuation.I$0;
                        ResultKt.throwOnFailure($result);
                        obj4 = $result;
                        x4 = x5;
                        break;
                    }
                    case 2: {
                        int a3 = $continuation.I$1;
                        int x6 = $continuation.I$0;
                        ResultKt.throwOnFailure($result);
                        obj3 = $result;
                        x3 = x6;
                        a2 = a3;
                        break label3;
                    }
                    case 3: {
                        int b2 = $continuation.I$2;
                        int a4 = $continuation.I$1;
                        int x7 = $continuation.I$0;
                        ResultKt.throwOnFailure($result);
                        obj = $result;
                        x2 = x7;
                        a = a4;
                        b = b2;
                        break label2;
                    }
                    default:
                        throw new IllegalStateException("call to 'resume' before 'invoke' with coroutine");
                }
                int a5 = ((Number) obj4).intValue();
                $continuation.I$0 = x4;
                $continuation.I$1 = a5;
                $continuation.label = 2;
                Object obj6 = immediate(a5, $continuation);
                if (obj6 == obj2) {
                    return obj2;
                }
                obj3 = obj6;
                x3 = x4;
                a2 = a5;
            }
            int b3 = ((Number) obj3).intValue();
            $continuation.I$0 = x3;
            $continuation.I$1 = a2;
            $continuation.I$2 = b3;
            $continuation.label = 3;
            Object obj7 = await($continuation);
            if (obj7 == obj2) {
                return obj2;
            }
            obj = obj7;
            x2 = x3;
            a = a2;
            b = b3;
        }
        return Boxing.boxInt(x2 + a + b + ((Number) obj).intValue());
    }
}
