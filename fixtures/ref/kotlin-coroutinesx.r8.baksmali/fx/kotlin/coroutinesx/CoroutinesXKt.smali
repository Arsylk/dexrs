.class public final Lfx/kotlin/coroutinesx/CoroutinesXKt;
.super Ljava/lang/Object;
.source "SourceFile"


# annotations
.annotation system Ldalvik/annotation/SourceDebugExtension;
    value = "SMAP\nCoroutinesX.kt\nKotlin\n*S Kotlin\n*F\n+ 1 CoroutinesX.kt\nfx/kotlin/coroutinesx/CoroutinesXKt\n+ 2 Transform.kt\nkotlinx/coroutines/flow/FlowKt__TransformKt\n+ 3 Emitters.kt\nkotlinx/coroutines/flow/FlowKt__EmittersKt\n+ 4 SafeCollector.common.kt\nkotlinx/coroutines/flow/internal/SafeCollector_commonKt\n+ 5 Reduce.kt\nkotlinx/coroutines/flow/FlowKt__ReduceKt\n+ 6 CancellableContinuation.kt\nkotlinx/coroutines/CancellableContinuationKt\n*L\n1#1,177:1\n17#2:178\n19#2:182\n49#2,3:183\n46#3:179\n51#3:181\n105#4:180\n39#5,5:186\n426#6,11:191\n*S KotlinDebug\n*F\n+ 1 CoroutinesX.kt\nfx/kotlin/coroutinesx/CoroutinesXKt\n*L\n81#1:178\n81#1:182\n81#1:183,3\n81#1:179\n81#1:181\n81#1:180\n82#1:186,5\n140#1:191,11\n*E\n"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u00006\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u0004\n\u0002\u0010!\n\u0002\u0010\u000e\n\u0002\u0008\u0006\n\u0002\u0018\u0002\n\u0002\u0008\u0005\n\u0002\u0018\u0002\n\u0002\u0008\u0003\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0003\n\u0002\u0010\u0002\u001a\u0016\u0010\u0000\u001a\u00020\u00012\u0006\u0010\u0002\u001a\u00020\u0001H\u0086@\u00a2\u0006\u0002\u0010\u0003\u001a\u001c\u0010\u0004\u001a\u00020\u00012\u000c\u0010\u0005\u001a\u0008\u0012\u0004\u0012\u00020\u00070\u0006H\u0086@\u00a2\u0006\u0002\u0010\u0008\u001a\u000e\u0010\t\u001a\u00020\u0001H\u0086@\u00a2\u0006\u0002\u0010\n\u001a\u0016\u0010\u000b\u001a\u00020\u00072\u0006\u0010\u000c\u001a\u00020\u0001H\u0086@\u00a2\u0006\u0002\u0010\u0003\u001a\u0014\u0010\r\u001a\u0008\u0012\u0004\u0012\u00020\u00010\u000e2\u0006\u0010\u000f\u001a\u00020\u0001\u001a\u000e\u0010\u0010\u001a\u00020\u0007H\u0086@\u00a2\u0006\u0002\u0010\n\u001a\u000e\u0010\u0011\u001a\u00020\u0007H\u0086@\u00a2\u0006\u0002\u0010\n\u001a\u000e\u0010\u0012\u001a\u00020\u0007H\u0086@\u00a2\u0006\u0002\u0010\n\u001a\u001a\u0010\u0013\u001a\u00020\u0001*\u00020\u00142\u0006\u0010\u000c\u001a\u00020\u0001H\u0086@\u00a2\u0006\u0002\u0010\u0015\u001a\u000e\u0010\u0016\u001a\u00020\u0007H\u0086@\u00a2\u0006\u0002\u0010\n\u001a \u0010\u0017\u001a\u00020\u0018*\u00020\u00192\u000c\u0010\u0005\u001a\u0008\u0012\u0004\u0012\u00020\u00070\u00062\u0006\u0010\u001a\u001a\u00020\u0007\u001a\u0006\u0010\u001b\u001a\u00020\u0007\u001a\u0006\u0010\u001c\u001a\u00020\u001d"
    }
    d2 = {
        "countDown",
        "",
        "n",
        "(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        "launches",
        "log",
        "",
        "",
        "(Ljava/util/List;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        "asyncs",
        "(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        "switched",
        "x",
        "numbers",
        "Lkotlinx/coroutines/flow/Flow;",
        "limit",
        "flows",
        "stateFlows",
        "channels",
        "await",
        "Lfx/kotlin/coroutinesx/Service;",
        "(Lfx/kotlin/coroutinesx/Service;ILkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        "timeouts",
        "spawn",
        "Lkotlinx/coroutines/Job;",
        "Lkotlinx/coroutines/CoroutineScope;",
        "tag",
        "useAll",
        "main",
        ""
    }
    k = 0x2
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# direct methods
.method public static final asyncs(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Ljava/lang/Integer;",
            ">;)",
            "Ljava/lang/Object;"
        }
    .end annotation

    .line 59
    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;

    const/4 v1, 0x0

    invoke-direct {v0, v1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;-><init>(Lkotlin/coroutines/Continuation;)V

    invoke-static {v0, p0}, Lkotlinx/coroutines/CoroutineScopeKt;->coroutineScope(Lkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public static final await(Lfx/kotlin/coroutinesx/Service;ILkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 6
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lfx/kotlin/coroutinesx/Service;",
            "I",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Ljava/lang/Integer;",
            ">;)",
            "Ljava/lang/Object;"
        }
    .end annotation

    .line 192
    new-instance v0, Lkotlinx/coroutines/CancellableContinuationImpl;

    invoke-static {p2}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->intercepted(Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;

    move-result-object v1

    const/4 v2, 0x1

    invoke-direct {v0, v1, v2}, Lkotlinx/coroutines/CancellableContinuationImpl;-><init>(Lkotlin/coroutines/Continuation;I)V

    .line 198
    invoke-virtual {v0}, Lkotlinx/coroutines/CancellableContinuationImpl;->initCancellability()V

    .line 141
    sget-object v1, Lfx/kotlin/coroutinesx/CoroutinesXKt$await$2$1;->INSTANCE:Lfx/kotlin/coroutinesx/CoroutinesXKt$await$2$1;

    invoke-interface {v0, v1}, Lkotlinx/coroutines/CancellableContinuation;->invokeOnCancellation(Lkotlin/jvm/functions/Function1;)V

    .line 142
    new-instance v1, Lfx/kotlin/coroutinesx/CoroutinesXKt$await$2$2;

    invoke-direct {v1, v0}, Lfx/kotlin/coroutinesx/CoroutinesXKt$await$2$2;-><init>(Lkotlinx/coroutines/CancellableContinuation;)V

    invoke-virtual {p0, p1, v1}, Lfx/kotlin/coroutinesx/Service;->request(ILfx/kotlin/coroutinesx/Callback;)V

    .line 200
    invoke-virtual {v0}, Lkotlinx/coroutines/CancellableContinuationImpl;->getResult()Ljava/lang/Object;

    move-result-object p0

    .line 191
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object p1

    if-ne p0, p1, :cond_0

    invoke-static {p2}, Lkotlin/coroutines/jvm/internal/DebugProbesKt;->probeCoroutineSuspended(Lkotlin/coroutines/Continuation;)V

    :cond_0
    return-object p0
.end method

.method public static final channels(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Ljava/lang/String;",
            ">;)",
            "Ljava/lang/Object;"
        }
    .end annotation

    .line 110
    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;

    const/4 v1, 0x0

    invoke-direct {v0, v1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;-><init>(Lkotlin/coroutines/Continuation;)V

    invoke-static {v0, p0}, Lkotlinx/coroutines/CoroutineScopeKt;->coroutineScope(Lkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public static final countDown(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 8
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(I",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Ljava/lang/Integer;",
            ">;)",
            "Ljava/lang/Object;"
        }
    .end annotation

    instance-of v0, p1, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;

    if-eqz v0, :cond_0

    move-object v0, p1

    check-cast v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;

    iget v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->label:I

    const/high16 v2, -0x80000000

    and-int v3, v1, v2

    if-eqz v3, :cond_0

    sub-int/2addr v1, v2

    iput v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->label:I

    goto :goto_0

    :cond_0
    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;

    invoke-direct {v0, p1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;-><init>(Lkotlin/coroutines/Continuation;)V

    :goto_0
    iget-object p1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->result:Ljava/lang/Object;

    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v1

    .line 33
    iget v2, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->label:I

    const/4 v3, 0x1

    if-eqz v2, :cond_2

    if-ne v2, v3, :cond_1

    iget p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->I$2:I

    iget v2, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->I$1:I

    iget v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->I$0:I

    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move p1, v4

    goto :goto_2

    :cond_1
    new-instance p0, Ljava/lang/IllegalStateException;

    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw p0

    :cond_2
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    const/4 p1, 0x0

    move v2, p1

    move p1, p0

    :goto_1
    if-lez p0, :cond_4

    .line 36
    iput p1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->I$0:I

    iput v2, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->I$1:I

    iput p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->I$2:I

    iput v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->label:I

    const-wide/16 v4, 0x1

    invoke-static {v4, v5, v0}, Lkotlinx/coroutines/DelayKt;->delay(JLkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v4

    if-ne v4, v1, :cond_3

    return-object v1

    :cond_3
    :goto_2
    add-int/2addr v2, p0

    add-int/lit8 p0, p0, -0x1

    goto :goto_1

    .line 39
    :cond_4
    invoke-static {v2}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0
.end method

.method public static final flows(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 11
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Ljava/lang/String;",
            ">;)",
            "Ljava/lang/Object;"
        }
    .end annotation

    instance-of v0, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;

    if-eqz v0, :cond_0

    move-object v0, p0

    check-cast v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;

    iget v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->label:I

    const/high16 v2, -0x80000000

    and-int v3, v1, v2

    if-eqz v3, :cond_0

    sub-int/2addr v1, v2

    iput v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->label:I

    goto :goto_0

    :cond_0
    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;

    invoke-direct {v0, p0}, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;-><init>(Lkotlin/coroutines/Continuation;)V

    :goto_0
    iget-object p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->result:Ljava/lang/Object;

    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v1

    .line 80
    iget v2, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->label:I

    const/4 v3, 0x2

    const/4 v4, 0x3

    const/4 v5, 0x1

    const/4 v6, 0x0

    if-eqz v2, :cond_4

    if-eq v2, v5, :cond_3

    if-eq v2, v3, :cond_2

    if-ne v2, v4, :cond_1

    iget v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->I$0:I

    iget-object v0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$0:Ljava/lang/Object;

    check-cast v0, Ljava/util/List;

    invoke-static {p0}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto/16 :goto_3

    :cond_1
    new-instance p0, Ljava/lang/IllegalStateException;

    const-string v0, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {p0, v0}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw p0

    :cond_2
    iget-object v2, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$3:Ljava/lang/Object;

    check-cast v2, Lkotlin/jvm/internal/Ref$ObjectRef;

    iget-object v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$2:Ljava/lang/Object;

    check-cast v3, Ljava/lang/Integer;

    iget-object v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$1:Ljava/lang/Object;

    check-cast v3, Lkotlinx/coroutines/flow/Flow;

    iget-object v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$0:Ljava/lang/Object;

    check-cast v3, Ljava/util/List;

    invoke-static {p0}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object p0, v3

    goto :goto_2

    :cond_3
    invoke-static {p0}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto :goto_1

    :cond_4
    invoke-static {p0}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    const/4 p0, 0x6

    .line 81
    invoke-static {p0}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->numbers(I)Lkotlinx/coroutines/flow/Flow;

    move-result-object p0

    .line 180
    new-instance v2, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1;

    invoke-direct {v2, p0}, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1;-><init>(Lkotlinx/coroutines/flow/Flow;)V

    new-instance p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$map$1;

    invoke-direct {p0, v2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$map$1;-><init>(Lkotlinx/coroutines/flow/Flow;)V

    .line 81
    iput v5, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->label:I

    invoke-static {p0, v6, v0, v5, v6}, Lkotlinx/coroutines/flow/FlowKt;->toList$default(Lkotlinx/coroutines/flow/Flow;Ljava/util/List;Lkotlin/coroutines/Continuation;ILjava/lang/Object;)Ljava/lang/Object;

    move-result-object p0

    if-eq p0, v1, :cond_5

    .line 80
    :goto_1
    check-cast p0, Ljava/util/List;

    const/4 v2, 0x4

    .line 82
    invoke-static {v2}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->numbers(I)Lkotlinx/coroutines/flow/Flow;

    move-result-object v2

    const/4 v5, 0x0

    invoke-static {v5}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object v5

    .line 186
    new-instance v7, Lkotlin/jvm/internal/Ref$ObjectRef;

    invoke-direct {v7}, Lkotlin/jvm/internal/Ref$ObjectRef;-><init>()V

    iput-object v5, v7, Lkotlin/jvm/internal/Ref$ObjectRef;->element:Ljava/lang/Object;

    .line 187
    new-instance v8, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$fold$1;

    invoke-direct {v8, v7}, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$fold$1;-><init>(Lkotlin/jvm/internal/Ref$ObjectRef;)V

    iput-object p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$0:Ljava/lang/Object;

    invoke-static {v2}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v9

    iput-object v9, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$1:Ljava/lang/Object;

    invoke-static {v5}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v5

    iput-object v5, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$2:Ljava/lang/Object;

    iput-object v7, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$3:Ljava/lang/Object;

    iput v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->label:I

    invoke-interface {v2, v8, v0}, Lkotlinx/coroutines/flow/Flow;->collect(Lkotlinx/coroutines/flow/FlowCollector;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v2

    if-eq v2, v1, :cond_5

    move-object v2, v7

    .line 190
    :goto_2
    iget-object v2, v2, Lkotlin/jvm/internal/Ref$ObjectRef;->element:Ljava/lang/Object;

    .line 82
    check-cast v2, Ljava/lang/Number;

    invoke-virtual {v2}, Ljava/lang/Number;->intValue()I

    move-result v2

    const/16 v3, 0x64

    .line 83
    invoke-static {v3}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->numbers(I)Lkotlinx/coroutines/flow/Flow;

    move-result-object v3

    invoke-static {v3, v4}, Lkotlinx/coroutines/flow/FlowKt;->take(Lkotlinx/coroutines/flow/Flow;I)Lkotlinx/coroutines/flow/Flow;

    move-result-object v3

    new-instance v5, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$first$1;

    invoke-direct {v5, v6}, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$first$1;-><init>(Lkotlin/coroutines/Continuation;)V

    iput-object p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$0:Ljava/lang/Object;

    iput-object v6, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$1:Ljava/lang/Object;

    iput-object v6, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$2:Ljava/lang/Object;

    iput-object v6, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$3:Ljava/lang/Object;

    iput v2, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->I$0:I

    iput v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->label:I

    invoke-static {v3, v5, v0}, Lkotlinx/coroutines/flow/FlowKt;->first(Lkotlinx/coroutines/flow/Flow;Lkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v0

    if-ne v0, v1, :cond_6

    :cond_5
    return-object v1

    :cond_6
    move-object v1, v0

    move-object v0, p0

    move-object p0, v1

    move v1, v2

    :goto_3
    check-cast p0, Ljava/lang/Number;

    invoke-virtual {p0}, Ljava/lang/Number;->intValue()I

    move-result p0

    .line 84
    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    const-string v0, " "

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v2, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static final launches(Ljava/util/List;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 4
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Ljava/lang/Integer;",
            ">;)",
            "Ljava/lang/Object;"
        }
    .end annotation

    .line 43
    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;

    const/4 v1, 0x0

    invoke-direct {v0, p0, v1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;-><init>(Ljava/util/List;Lkotlin/coroutines/Continuation;)V

    invoke-static {v0, p1}, Lkotlinx/coroutines/CoroutineScopeKt;->coroutineScope(Lkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public static final main()V
    .registers 2

    .line 175
    invoke-static {}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->useAll()Ljava/lang/String;

    move-result-object v0

    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->main()V

    return-void
.end method

.method public static final numbers(I)Lkotlinx/coroutines/flow/Flow;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(I)",
            "Lkotlinx/coroutines/flow/Flow<",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 73
    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;

    const/4 v1, 0x0

    invoke-direct {v0, p0, v1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;-><init>(ILkotlin/coroutines/Continuation;)V

    invoke-static {v0}, Lkotlinx/coroutines/flow/FlowKt;->flow(Lkotlin/jvm/functions/Function2;)Lkotlinx/coroutines/flow/Flow;

    move-result-object p0

    return-object p0
.end method

.method public static final spawn(Lkotlinx/coroutines/CoroutineScope;Ljava/util/List;Ljava/lang/String;)Lkotlinx/coroutines/Job;
    .registers 9
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlinx/coroutines/CoroutineScope;",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;",
            "Ljava/lang/String;",
            ")",
            "Lkotlinx/coroutines/Job;"
        }
    .end annotation

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 157
    new-instance v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$spawn$1;

    const/4 v0, 0x0

    invoke-direct {v3, p1, p2, v0}, Lfx/kotlin/coroutinesx/CoroutinesXKt$spawn$1;-><init>(Ljava/util/List;Ljava/lang/String;Lkotlin/coroutines/Continuation;)V

    const/4 v4, 0x3

    const/4 v5, 0x0

    const/4 v1, 0x0

    const/4 v2, 0x0

    move-object v0, p0

    invoke-static/range {v0 .. v5}, Lkotlinx/coroutines/BuildersKt;->launch$default(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/CoroutineContext;Lkotlinx/coroutines/CoroutineStart;Lkotlin/jvm/functions/Function2;ILjava/lang/Object;)Lkotlinx/coroutines/Job;

    move-result-object p0

    return-object p0
.end method

.method public static final stateFlows(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Ljava/lang/String;",
            ">;)",
            "Ljava/lang/Object;"
        }
    .end annotation

    .line 99
    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;

    const/4 v1, 0x0

    invoke-direct {v0, v1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;-><init>(Lkotlin/coroutines/Continuation;)V

    invoke-static {v0, p0}, Lkotlinx/coroutines/CoroutineScopeKt;->coroutineScope(Lkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public static final switched(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 9
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(I",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Ljava/lang/String;",
            ">;)",
            "Ljava/lang/Object;"
        }
    .end annotation

    instance-of v0, p1, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;

    if-eqz v0, :cond_0

    move-object v0, p1

    check-cast v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;

    iget v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->label:I

    const/high16 v2, -0x80000000

    and-int v3, v1, v2

    if-eqz v3, :cond_0

    sub-int/2addr v1, v2

    iput v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->label:I

    goto :goto_0

    :cond_0
    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;

    invoke-direct {v0, p1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;-><init>(Lkotlin/coroutines/Continuation;)V

    :goto_0
    iget-object p1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->result:Ljava/lang/Object;

    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v1

    .line 66
    iget v2, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->label:I

    const/4 v3, 0x0

    const/4 v4, 0x2

    const/4 v5, 0x1

    if-eqz v2, :cond_3

    if-eq v2, v5, :cond_2

    if-ne v2, v4, :cond_1

    iget p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->I$1:I

    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto :goto_2

    :cond_1
    new-instance p0, Ljava/lang/IllegalStateException;

    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw p0

    :cond_2
    iget p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->I$0:I

    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto :goto_1

    :cond_3
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    .line 67
    invoke-static {}, Lkotlinx/coroutines/Dispatchers;->getDefault()Lkotlinx/coroutines/CoroutineDispatcher;

    move-result-object p1

    new-instance v2, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$off$1;

    invoke-direct {v2, p0, v3}, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$off$1;-><init>(ILkotlin/coroutines/Continuation;)V

    iput p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->I$0:I

    iput v5, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->label:I

    invoke-static {p1, v2, v0}, Lkotlinx/coroutines/BuildersKt;->withContext(Lkotlin/coroutines/CoroutineContext;Lkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p1

    if-eq p1, v1, :cond_4

    :goto_1
    check-cast p1, Ljava/lang/Number;

    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    move-result p1

    .line 68
    new-instance v2, Lkotlinx/coroutines/CoroutineName;

    const-string v5, "named"

    invoke-direct {v2, v5}, Lkotlinx/coroutines/CoroutineName;-><init>(Ljava/lang/String;)V

    new-instance v5, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$name$1;

    invoke-direct {v5, v3}, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$name$1;-><init>(Lkotlin/coroutines/Continuation;)V

    iput p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->I$0:I

    iput p1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->I$1:I

    iput v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->label:I

    invoke-static {v2, v5, v0}, Lkotlinx/coroutines/BuildersKt;->withContext(Lkotlin/coroutines/CoroutineContext;Lkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p0

    if-ne p0, v1, :cond_5

    :cond_4
    return-object v1

    :cond_5
    move v6, p1

    move-object p1, p0

    move p0, v6

    .line 66
    :goto_2
    check-cast p1, Ljava/lang/String;

    .line 69
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string p0, " "

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static final timeouts(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 9
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Ljava/lang/String;",
            ">;)",
            "Ljava/lang/Object;"
        }
    .end annotation

    instance-of v0, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;

    if-eqz v0, :cond_0

    move-object v0, p0

    check-cast v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;

    iget v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;->label:I

    const/high16 v2, -0x80000000

    and-int v3, v1, v2

    if-eqz v3, :cond_0

    sub-int/2addr v1, v2

    iput v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;->label:I

    goto :goto_0

    :cond_0
    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;

    invoke-direct {v0, p0}, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;-><init>(Lkotlin/coroutines/Continuation;)V

    :goto_0
    iget-object p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;->result:Ljava/lang/Object;

    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v1

    .line 150
    iget v2, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;->label:I

    const/4 v3, 0x0

    const/4 v4, 0x2

    const/4 v5, 0x1

    if-eqz v2, :cond_3

    if-eq v2, v5, :cond_2

    if-ne v2, v4, :cond_1

    iget-object v0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;->L$0:Ljava/lang/Object;

    check-cast v0, Ljava/lang/String;

    invoke-static {p0}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto :goto_2

    :cond_1
    new-instance p0, Ljava/lang/IllegalStateException;

    const-string v0, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {p0, v0}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw p0

    :cond_2
    invoke-static {p0}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto :goto_1

    :cond_3
    invoke-static {p0}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    .line 151
    new-instance p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$fast$1;

    invoke-direct {p0, v3}, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$fast$1;-><init>(Lkotlin/coroutines/Continuation;)V

    iput v5, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;->label:I

    const-wide/16 v5, 0x3e8

    invoke-static {v5, v6, p0, v0}, Lkotlinx/coroutines/TimeoutKt;->withTimeoutOrNull(JLkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p0

    if-eq p0, v1, :cond_4

    .line 150
    :goto_1
    check-cast p0, Ljava/lang/String;

    .line 152
    new-instance v2, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$slow$1;

    invoke-direct {v2, v3}, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$slow$1;-><init>(Lkotlin/coroutines/Continuation;)V

    iput-object p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;->L$0:Ljava/lang/Object;

    iput v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;->label:I

    const-wide/16 v3, 0x5

    invoke-static {v3, v4, v2, v0}, Lkotlinx/coroutines/TimeoutKt;->withTimeoutOrNull(JLkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v0

    if-ne v0, v1, :cond_5

    :cond_4
    return-object v1

    :cond_5
    move-object v7, v0

    move-object v0, p0

    move-object p0, v7

    .line 150
    :goto_2
    check-cast p0, Ljava/lang/String;

    .line 153
    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v0, " "

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 3

    .line 159
    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$useAll$1;

    const/4 v1, 0x0

    invoke-direct {v0, v1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$useAll$1;-><init>(Lkotlin/coroutines/Continuation;)V

    const/4 v2, 0x1

    invoke-static {v1, v0, v2, v1}, Lkotlinx/coroutines/BuildersKt;->runBlocking$default(Lkotlin/coroutines/CoroutineContext;Lkotlin/jvm/functions/Function2;ILjava/lang/Object;)Ljava/lang/Object;

    move-result-object v0

    check-cast v0, Ljava/lang/String;

    return-object v0
.end method
