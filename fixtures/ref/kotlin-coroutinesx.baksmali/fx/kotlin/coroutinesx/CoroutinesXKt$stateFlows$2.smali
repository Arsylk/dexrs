.class final Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;
.super Lkotlin/coroutines/jvm/internal/SuspendLambda;
.source "CoroutinesX.kt"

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
.method constructor <init>(Lkotlin/coroutines/Continuation;)V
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
    .registers 4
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

    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;

    invoke-direct {v0, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;-><init>(Lkotlin/coroutines/Continuation;)V

    iput-object p1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$0:Ljava/lang/Object;

    check-cast v0, Lkotlin/coroutines/Continuation;

    return-object v0
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    check-cast p1, Lkotlinx/coroutines/CoroutineScope;

    check-cast p2, Lkotlin/coroutines/Continuation;

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->invoke(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public final invoke(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 5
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

    move-result-object v0

    check-cast v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;

    sget-object v1, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    invoke-virtual {v0, v1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 14
    .param p1, "$result"    # Ljava/lang/Object;

    iget-object v0, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$0:Ljava/lang/Object;

    move-object v1, v0

    check-cast v1, Lkotlinx/coroutines/CoroutineScope;

    .local v1, "$this$coroutineScope":Lkotlinx/coroutines/CoroutineScope;
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v0

    .line 99
    iget v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->label:I

    const/4 v7, 0x1

    packed-switch v2, :pswitch_data_0

    .end local p0    # "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;
    new-instance v0, Ljava/lang/IllegalStateException;

    const-string v2, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {v0, v2}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v0

    .restart local p0    # "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;
    :pswitch_0
    iget-object v0, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$2:Ljava/lang/Object;

    check-cast v0, Lkotlinx/coroutines/Deferred;

    .local v0, "waiter":Lkotlinx/coroutines/Deferred;
    iget-object v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$1:Ljava/lang/Object;

    check-cast v2, Lfx/kotlin/coroutinesx/Model;

    .local v2, "model":Lfx/kotlin/coroutinesx/Model;
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v3, p0

    move-object v8, v2

    move-object v2, v1

    move-object v1, v0

    move-object v0, p1

    goto/16 :goto_2

    .end local v0    # "waiter":Lkotlinx/coroutines/Deferred;
    .end local v2    # "model":Lfx/kotlin/coroutinesx/Model;
    :pswitch_1
    const/4 v2, 0x0

    .local v2, "$i$a$-repeat-CoroutinesXKt$stateFlows$2$1":I
    iget v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->I$2:I

    .local v3, "it":I
    iget v4, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->I$1:I

    iget v5, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->I$0:I

    iget-object v6, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$2:Ljava/lang/Object;

    check-cast v6, Lkotlinx/coroutines/Deferred;

    .local v6, "waiter":Lkotlinx/coroutines/Deferred;
    iget-object v8, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$1:Ljava/lang/Object;

    check-cast v8, Lfx/kotlin/coroutinesx/Model;

    .local v8, "model":Lfx/kotlin/coroutinesx/Model;
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v9, v1

    move-object v1, v0

    move-object v0, v6

    move v6, v3

    move-object v3, v9

    move-object v9, v8

    move v8, v5

    move v5, v4

    move-object v4, p0

    goto :goto_1

    .end local v2    # "$i$a$-repeat-CoroutinesXKt$stateFlows$2$1":I
    .end local v3    # "it":I
    .end local v6    # "waiter":Lkotlinx/coroutines/Deferred;
    .end local v8    # "model":Lfx/kotlin/coroutinesx/Model;
    :pswitch_2
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    .line 100
    new-instance v2, Lfx/kotlin/coroutinesx/Model;

    invoke-direct {v2}, Lfx/kotlin/coroutinesx/Model;-><init>()V

    move-object v8, v2

    .line 101
    .restart local v8    # "model":Lfx/kotlin/coroutinesx/Model;
    new-instance v2, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2$waiter$1;

    const/4 v3, 0x0

    invoke-direct {v2, v8, v3}, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2$waiter$1;-><init>(Lfx/kotlin/coroutinesx/Model;Lkotlin/coroutines/Continuation;)V

    move-object v4, v2

    check-cast v4, Lkotlin/jvm/functions/Function2;

    const/4 v5, 0x3

    const/4 v6, 0x0

    const/4 v2, 0x0

    invoke-static/range {v1 .. v6}, Lkotlinx/coroutines/BuildersKt;->async$default(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/CoroutineContext;Lkotlinx/coroutines/CoroutineStart;Lkotlin/jvm/functions/Function2;ILjava/lang/Object;)Lkotlinx/coroutines/Deferred;

    move-result-object v2

    .line 102
    .local v2, "waiter":Lkotlinx/coroutines/Deferred;
    const/4 v3, 0x3

    const/4 v4, 0x0

    move-object v5, v1

    move-object v1, v0

    move-object v0, v2

    move-object v2, v5

    move v5, v3

    move-object v3, p0

    .end local v1    # "$this$coroutineScope":Lkotlinx/coroutines/CoroutineScope;
    .end local p0    # "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;
    .restart local v0    # "waiter":Lkotlinx/coroutines/Deferred;
    .local v2, "$this$coroutineScope":Lkotlinx/coroutines/CoroutineScope;
    .local v3, "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;
    :goto_0
    if-ge v4, v5, :cond_1

    move v6, v4

    .local v6, "it":I
    const/4 v9, 0x0

    .line 103
    .local v9, "$i$a$-repeat-CoroutinesXKt$stateFlows$2$1":I
    invoke-static {v2}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v10

    iput-object v10, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$0:Ljava/lang/Object;

    iput-object v8, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$1:Ljava/lang/Object;

    iput-object v0, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$2:Ljava/lang/Object;

    iput v5, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->I$0:I

    iput v4, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->I$1:I

    iput v6, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->I$2:I

    iput v7, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->label:I

    invoke-static {v3}, Lkotlinx/coroutines/YieldKt;->yield(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v10

    if-ne v10, v1, :cond_0

    .line 99
    return-object v1

    .line 103
    :cond_0
    move-object v11, v3

    move-object v3, v2

    move v2, v9

    move-object v9, v8

    move v8, v5

    move v5, v4

    move-object v4, v11

    .line 104
    .end local v8    # "model":Lfx/kotlin/coroutinesx/Model;
    .local v2, "$i$a$-repeat-CoroutinesXKt$stateFlows$2$1":I
    .local v3, "$this$coroutineScope":Lkotlinx/coroutines/CoroutineScope;
    .local v4, "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;
    .local v9, "model":Lfx/kotlin/coroutinesx/Model;
    :goto_1
    invoke-virtual {v9}, Lfx/kotlin/coroutinesx/Model;->increment()V

    .line 105
    nop

    .line 102
    .end local v2    # "$i$a$-repeat-CoroutinesXKt$stateFlows$2$1":I
    .end local v6    # "it":I
    add-int/lit8 v2, v5, 0x1

    move-object v5, v4

    move v4, v2

    move-object v2, v3

    move-object v3, v5

    move v5, v8

    move-object v8, v9

    goto :goto_0

    .line 106
    .end local v4    # "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;
    .end local v9    # "model":Lfx/kotlin/coroutinesx/Model;
    .local v2, "$this$coroutineScope":Lkotlinx/coroutines/CoroutineScope;
    .local v3, "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;
    .restart local v8    # "model":Lfx/kotlin/coroutinesx/Model;
    :cond_1
    move-object v4, v3

    check-cast v4, Lkotlin/coroutines/Continuation;

    invoke-static {v2}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v5

    iput-object v5, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$0:Ljava/lang/Object;

    iput-object v8, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$1:Ljava/lang/Object;

    invoke-static {v0}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v5

    iput-object v5, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->L$2:Ljava/lang/Object;

    const/4 v5, 0x2

    iput v5, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->label:I

    invoke-interface {v0, v4}, Lkotlinx/coroutines/Deferred;->await(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v4

    if-ne v4, v1, :cond_2

    .line 99
    return-object v1

    .line 106
    :cond_2
    move-object v1, v0

    move-object v0, p1

    move-object p1, v4

    .end local p1    # "$result":Ljava/lang/Object;
    .local v0, "$result":Ljava/lang/Object;
    .local v1, "waiter":Lkotlinx/coroutines/Deferred;
    :goto_2
    invoke-virtual {v8}, Lfx/kotlin/coroutinesx/Model;->getState()Lkotlinx/coroutines/flow/StateFlow;

    move-result-object v4

    invoke-interface {v4}, Lkotlinx/coroutines/flow/StateFlow;->getValue()Ljava/lang/Object;

    move-result-object v4

    new-instance v5, Ljava/lang/StringBuilder;

    invoke-direct {v5}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v5, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object p1

    const-string v5, " "

    invoke-virtual {p1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object p1

    invoke-virtual {p1, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object p1

    invoke-virtual {p1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p1

    return-object p1

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
