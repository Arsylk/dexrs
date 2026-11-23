.class final Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;
.super Lkotlin/coroutines/jvm/internal/SuspendLambda;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/coroutinesx/CoroutinesXKt;->stateFlows(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = null
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Lkotlin/coroutines/jvm/internal/SuspendLambda;",
        "Lkotlin/jvm/functions/Function2<",
        "Lkotlinx/coroutines/CoroutineScope;",
        "Lkotlin/coroutines/Continuation<",
        "-",
        "Ljava/lang/String;",
        ">;",
        "Ljava/lang/Object;",
        ">;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\n\n\u0000\n\u0002\u0010\u000e\n\u0002\u0018\u0002\u0010\u0000\u001a\u00020\u0001*\u00020\u0002H\n"
    }
    d2 = {
        "<anonymous>",
        "",
        "Lkotlinx/coroutines/CoroutineScope;"
    }
    k = 0x3
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x530
.end annotation

.annotation runtime Lkotlin/coroutines/jvm/internal/DebugMetadata;
    c = "fx.kotlin.coroutinesx.CoroutinesXKt$stateFlows$2"
    f = "CoroutinesX.kt"
    i = {
        0x0,
        0x0,
        0x0,
        0x0,
        0x1,
        0x1,
        0x1
    }
    l = {
        0x67,
        0x6a
    }
    m = "invokeSuspend"
    n = {
        "$this$coroutineScope",
        "model",
        "waiter",
        "it",
        "$this$coroutineScope",
        "model",
        "waiter"
    }
    nl = {
        0x68,
        -0x1
    }
    s = {
        "L$0",
        "L$1",
        "L$2",
        "I$2",
        "L$0",
        "L$1",
        "L$2"
    }
    v = 0x2
.end annotation


# instance fields
.field I$0:I

.field I$1:I

.field I$2:I

.field private synthetic L$0:Ljava/lang/Object;

.field L$1:Ljava/lang/Object;

.field L$2:Ljava/lang/Object;

.field label:I


# direct methods
.method public constructor <init>(Lkotlin/coroutines/Continuation;)V
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;",
            ">;)V"
        }
    .end annotation

    const/4 v0, 0x2

    invoke-direct {p0, v0, p1}, Lkotlin/coroutines/jvm/internal/SuspendLambda;-><init>(ILkotlin/coroutines/Continuation;)V

    return-void
.end method


# virtual methods
.method public final create(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/lang/Object;",
            "Lkotlin/coroutines/Continuation<",
            "*>;)",
            "Lkotlin/coroutines/Continuation<",
            "Lkotlin/Unit;",
            ">;"
        }
    .end annotation

    new-instance p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;

    invoke-direct {p0, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;-><init>(Lkotlin/coroutines/Continuation;)V

    iput-object p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$0:Ljava/lang/Object;

    return-object p0
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    check-cast p1, Lkotlinx/coroutines/CoroutineScope;

    check-cast p2, Lkotlin/coroutines/Continuation;

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->invoke(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public final invoke(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlinx/coroutines/CoroutineScope;",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Ljava/lang/String;",
            ">;)",
            "Ljava/lang/Object;"
        }
    .end annotation

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->create(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;

    move-result-object p0

    check-cast p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;

    sget-object p1, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    invoke-virtual {p0, p1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 12

    iget-object v0, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$0:Ljava/lang/Object;

    move-object v1, v0

    check-cast v1, Lkotlinx/coroutines/CoroutineScope;

    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v0

    .line 99
    iget v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->label:I

    const/4 v7, 0x2

    const/4 v8, 0x1

    if-eqz v2, :cond_2

    if-eq v2, v8, :cond_1

    if-ne v2, v7, :cond_0

    iget-object v0, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$2:Ljava/lang/Object;

    check-cast v0, Lkotlinx/coroutines/Deferred;

    iget-object p0, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$1:Ljava/lang/Object;

    check-cast p0, Lfx/kotlin/coroutinesx/Model;

    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto/16 :goto_2

    :cond_0
    new-instance p0, Ljava/lang/IllegalStateException;

    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw p0

    :cond_1
    iget v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->I$1:I

    iget v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->I$0:I

    iget-object v4, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$2:Ljava/lang/Object;

    check-cast v4, Lkotlinx/coroutines/Deferred;

    iget-object v5, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$1:Ljava/lang/Object;

    check-cast v5, Lfx/kotlin/coroutinesx/Model;

    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object p1, v5

    goto :goto_1

    :cond_2
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    .line 100
    new-instance p1, Lfx/kotlin/coroutinesx/Model;

    invoke-direct {p1}, Lfx/kotlin/coroutinesx/Model;-><init>()V

    .line 101
    new-instance v4, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2$waiter$1;

    const/4 v2, 0x0

    invoke-direct {v4, p1, v2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2$waiter$1;-><init>(Lfx/kotlin/coroutinesx/Model;Lkotlin/coroutines/Continuation;)V

    const/4 v5, 0x3

    const/4 v6, 0x0

    const/4 v3, 0x0

    invoke-static/range {v1 .. v6}, Lkotlinx/coroutines/BuildersKt;->async$default(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/CoroutineContext;Lkotlinx/coroutines/CoroutineStart;Lkotlin/jvm/functions/Function2;ILjava/lang/Object;)Lkotlinx/coroutines/Deferred;

    move-result-object v2

    const/4 v3, 0x3

    const/4 v4, 0x0

    move v9, v4

    move-object v4, v2

    move v2, v9

    :goto_0
    if-ge v2, v3, :cond_3

    .line 103
    invoke-static {v1}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v5

    iput-object v5, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$0:Ljava/lang/Object;

    iput-object p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$1:Ljava/lang/Object;

    iput-object v4, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$2:Ljava/lang/Object;

    iput v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->I$0:I

    iput v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->I$1:I

    iput v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->I$2:I

    iput v8, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->label:I

    invoke-static {p0}, Lkotlinx/coroutines/YieldKt;->yield(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v5

    if-eq v5, v0, :cond_4

    .line 104
    :goto_1
    invoke-virtual {p1}, Lfx/kotlin/coroutinesx/Model;->increment()V

    add-int/2addr v2, v8

    goto :goto_0

    .line 106
    :cond_3
    invoke-static {v1}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v1

    iput-object v1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$0:Ljava/lang/Object;

    iput-object p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$1:Ljava/lang/Object;

    invoke-static {v4}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v1

    iput-object v1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$2:Ljava/lang/Object;

    iput v7, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->label:I

    invoke-interface {v4, p0}, Lkotlinx/coroutines/Deferred;->await(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p0

    if-ne p0, v0, :cond_5

    :cond_4
    return-object v0

    :cond_5
    move-object v9, p1

    move-object p1, p0

    move-object p0, v9

    :goto_2
    invoke-virtual {p0}, Lfx/kotlin/coroutinesx/Model;->getState()Lkotlinx/coroutines/flow/StateFlow;

    move-result-object p0

    invoke-interface {p0}, Lkotlinx/coroutines/flow/StateFlow;->getValue()Ljava/lang/Object;

    move-result-object p0

    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    const-string p1, " "

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
