.class public final Lfx/kotlin/coroutinesx/CoroutinesXKt;
.super Ljava/lang/Object;
.source "CoroutinesX.kt"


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
    .param p0, "$completion"    # Lkotlin/coroutines/Continuation;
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

    check-cast v0, Lkotlin/jvm/functions/Function2;

    invoke-static {v0, p0}, Lkotlinx/coroutines/CoroutineScopeKt;->coroutineScope(Lkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v0

    .line 63
    return-object v0
.end method

.method public static final await(Lfx/kotlin/coroutinesx/Service;ILkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 10
    .param p0, "$this$await"    # Lfx/kotlin/coroutinesx/Service;
    .param p1, "x"    # I
    .param p2, "$completion"    # Lkotlin/coroutines/Continuation;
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

    .line 140
    const/4 v0, 0x0

    .line 191
    .local v0, "$i$f$suspendCancellableCoroutine":I
    move-object v1, p2

    .local v1, "uCont$iv":Lkotlin/coroutines/Continuation;
    const/4 v2, 0x0

    .line 192
    .local v2, "$i$a$-suspendCoroutineUninterceptedOrReturn-CancellableContinuationKt$suspendCancellableCoroutine$2$iv":I
    new-instance v3, Lkotlinx/coroutines/CancellableContinuationImpl;

    invoke-static {v1}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->intercepted(Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;

    move-result-object v4

    const/4 v5, 0x1

    invoke-direct {v3, v4, v5}, Lkotlinx/coroutines/CancellableContinuationImpl;-><init>(Lkotlin/coroutines/Continuation;I)V

    .line 198
    .local v3, "cancellable$iv":Lkotlinx/coroutines/CancellableContinuationImpl;
    invoke-virtual {v3}, Lkotlinx/coroutines/CancellableContinuationImpl;->initCancellability()V

    .line 199
    move-object v4, v3

    check-cast v4, Lkotlinx/coroutines/CancellableContinuation;

    .local v4, "cont":Lkotlinx/coroutines/CancellableContinuation;
    const/4 v5, 0x0

    .line 141
    .local v5, "$i$a$-suspendCancellableCoroutine-CoroutinesXKt$await$2":I
    sget-object v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$await$2$1;->INSTANCE:Lfx/kotlin/coroutinesx/CoroutinesXKt$await$2$1;

    check-cast v6, Lkotlin/jvm/functions/Function1;

    invoke-interface {v4, v6}, Lkotlinx/coroutines/CancellableContinuation;->invokeOnCancellation(Lkotlin/jvm/functions/Function1;)V

    .line 142
    new-instance v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$await$2$2;

    invoke-direct {v6, v4}, Lfx/kotlin/coroutinesx/CoroutinesXKt$await$2$2;-><init>(Lkotlinx/coroutines/CancellableContinuation;)V

    check-cast v6, Lfx/kotlin/coroutinesx/Callback;

    invoke-virtual {p0, p1, v6}, Lfx/kotlin/coroutinesx/Service;->request(ILfx/kotlin/coroutinesx/Callback;)V

    .line 147
    nop

    .line 199
    .end local v4    # "cont":Lkotlinx/coroutines/CancellableContinuation;
    .end local v5    # "$i$a$-suspendCancellableCoroutine-CoroutinesXKt$await$2":I
    nop

    .line 200
    invoke-virtual {v3}, Lkotlinx/coroutines/CancellableContinuationImpl;->getResult()Ljava/lang/Object;

    move-result-object v1

    .line 191
    .end local v1    # "uCont$iv":Lkotlin/coroutines/Continuation;
    .end local v2    # "$i$a$-suspendCoroutineUninterceptedOrReturn-CancellableContinuationKt$suspendCancellableCoroutine$2$iv":I
    .end local v3    # "cancellable$iv":Lkotlinx/coroutines/CancellableContinuationImpl;
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v2

    if-ne v1, v2, :cond_0

    invoke-static {p2}, Lkotlin/coroutines/jvm/internal/DebugProbesKt;->probeCoroutineSuspended(Lkotlin/coroutines/Continuation;)V

    .line 201
    :cond_0
    nop

    .line 147
    .end local v0    # "$i$f$suspendCancellableCoroutine":I
    return-object v1
.end method

.method public static final channels(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 3
    .param p0, "$completion"    # Lkotlin/coroutines/Continuation;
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

    check-cast v0, Lkotlin/jvm/functions/Function2;

    invoke-static {v0, p0}, Lkotlinx/coroutines/CoroutineScopeKt;->coroutineScope(Lkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v0

    .line 127
    return-object v0
.end method

.method public static final countDown(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 10
    .param p0, "n"    # I
    .param p1, "$completion"    # Lkotlin/coroutines/Continuation;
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

    and-int/2addr v1, v2

    if-eqz v1, :cond_0

    iget v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->label:I

    sub-int/2addr v1, v2

    iput v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->label:I

    goto :goto_0

    :cond_0
    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;

    invoke-direct {v0, p1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;-><init>(Lkotlin/coroutines/Continuation;)V

    .local v0, "$continuation":Lkotlin/coroutines/Continuation;
    :goto_0
    iget-object v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->result:Ljava/lang/Object;

    .local v1, "$result":Ljava/lang/Object;
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v2

    .line 33
    iget v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->label:I

    packed-switch v3, :pswitch_data_0

    .end local v0    # "$continuation":Lkotlin/coroutines/Continuation;
    .end local v1    # "$result":Ljava/lang/Object;
    new-instance v0, Ljava/lang/IllegalStateException;

    const-string v1, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {v0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v0

    .restart local v0    # "$continuation":Lkotlin/coroutines/Continuation;
    .restart local v1    # "$result":Ljava/lang/Object;
    :pswitch_0
    iget v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->I$2:I

    .local v3, "i":I
    iget v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->I$1:I

    .local v4, "sum":I
    iget p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->I$0:I

    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto :goto_2

    .end local v3    # "i":I
    .end local v4    # "sum":I
    :pswitch_1
    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    .line 34
    const/4 v3, 0x0

    .line 35
    .local v3, "sum":I
    move v4, p0

    move v7, v4

    move v4, v3

    move v3, v7

    .local v3, "i":I
    .restart local v4    # "sum":I
    :goto_1
    if-lez v3, :cond_2

    .line 36
    iput p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->I$0:I

    iput v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->I$1:I

    iput v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->I$2:I

    const/4 v5, 0x1

    iput v5, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->label:I

    const-wide/16 v5, 0x1

    invoke-static {v5, v6, v0}, Lkotlinx/coroutines/DelayKt;->delay(JLkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v5

    if-ne v5, v2, :cond_1

    .line 33
    return-object v2

    .line 37
    :cond_1
    :goto_2
    add-int/2addr v4, v3

    .line 35
    add-int/lit8 v3, v3, -0x1

    goto :goto_1

    .line 39
    .end local v3    # "i":I
    :cond_2
    invoke-static {v4}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object v2

    return-object v2

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static final flows(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 13
    .param p0, "$completion"    # Lkotlin/coroutines/Continuation;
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

    and-int/2addr v1, v2

    if-eqz v1, :cond_0

    iget v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->label:I

    sub-int/2addr v1, v2

    iput v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->label:I

    goto :goto_0

    :cond_0
    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;

    invoke-direct {v0, p0}, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;-><init>(Lkotlin/coroutines/Continuation;)V

    .local v0, "$continuation":Lkotlin/coroutines/Continuation;
    :goto_0
    iget-object v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->result:Ljava/lang/Object;

    .local v1, "$result":Ljava/lang/Object;
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v2

    .line 80
    iget v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->label:I

    const/4 v4, 0x0

    packed-switch v3, :pswitch_data_0

    .end local v0    # "$continuation":Lkotlin/coroutines/Continuation;
    .end local v1    # "$result":Ljava/lang/Object;
    new-instance v0, Ljava/lang/IllegalStateException;

    const-string v1, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {v0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v0

    .restart local v0    # "$continuation":Lkotlin/coroutines/Continuation;
    .restart local v1    # "$result":Ljava/lang/Object;
    :pswitch_0
    iget v2, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->I$0:I

    .local v2, "folded":I
    iget-object v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$0:Ljava/lang/Object;

    check-cast v3, Ljava/util/List;

    .local v3, "list":Ljava/util/List;
    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v4, v1

    goto/16 :goto_3

    .end local v2    # "folded":I
    .end local v3    # "list":Ljava/util/List;
    :pswitch_1
    const/4 v3, 0x0

    .local v3, "$i$f$fold":I
    iget-object v5, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$3:Ljava/lang/Object;

    check-cast v5, Lkotlin/jvm/internal/Ref$ObjectRef;

    .local v5, "accumulator$iv":Lkotlin/jvm/internal/Ref$ObjectRef;
    iget-object v6, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$2:Ljava/lang/Object;

    check-cast v6, Ljava/lang/Integer;

    .local v6, "initial$iv":Ljava/lang/Object;
    iget-object v7, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$1:Ljava/lang/Object;

    check-cast v7, Lkotlinx/coroutines/flow/Flow;

    .local v7, "$this$fold$iv":Lkotlinx/coroutines/flow/Flow;
    iget-object v8, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$0:Ljava/lang/Object;

    check-cast v8, Ljava/util/List;

    .local v8, "list":Ljava/util/List;
    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto/16 :goto_2

    .end local v3    # "$i$f$fold":I
    .end local v5    # "accumulator$iv":Lkotlin/jvm/internal/Ref$ObjectRef;
    .end local v6    # "initial$iv":Ljava/lang/Object;
    .end local v7    # "$this$fold$iv":Lkotlinx/coroutines/flow/Flow;
    .end local v8    # "list":Ljava/util/List;
    :pswitch_2
    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v3, v1

    goto :goto_1

    :pswitch_3
    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    .line 81
    const/4 v3, 0x6

    invoke-static {v3}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->numbers(I)Lkotlinx/coroutines/flow/Flow;

    move-result-object v3

    .local v3, "$this$filter$iv":Lkotlinx/coroutines/flow/Flow;
    const/4 v5, 0x0

    .line 178
    .local v5, "$i$f$filter":I
    move-object v6, v3

    .local v6, "$this$unsafeTransform$iv$iv":Lkotlinx/coroutines/flow/Flow;
    const/4 v7, 0x0

    .line 179
    .local v7, "$i$f$unsafeTransform":I
    const/4 v8, 0x0

    .line 180
    .local v8, "$i$f$unsafeFlow":I
    new-instance v9, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1;

    invoke-direct {v9, v6}, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1;-><init>(Lkotlinx/coroutines/flow/Flow;)V

    check-cast v9, Lkotlinx/coroutines/flow/Flow;

    .line 181
    .end local v8    # "$i$f$unsafeFlow":I
    nop

    .line 182
    .end local v6    # "$this$unsafeTransform$iv$iv":Lkotlinx/coroutines/flow/Flow;
    .end local v7    # "$i$f$unsafeTransform":I
    nop

    .line 81
    .end local v3    # "$this$filter$iv":Lkotlinx/coroutines/flow/Flow;
    .end local v5    # "$i$f$filter":I
    nop

    .local v9, "$this$map$iv":Lkotlinx/coroutines/flow/Flow;
    const/4 v3, 0x0

    .line 183
    .local v3, "$i$f$map":I
    move-object v5, v9

    .local v5, "$this$unsafeTransform$iv$iv":Lkotlinx/coroutines/flow/Flow;
    const/4 v6, 0x0

    .line 179
    .local v6, "$i$f$unsafeTransform":I
    const/4 v7, 0x0

    .line 180
    .local v7, "$i$f$unsafeFlow":I
    new-instance v8, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$map$1;

    invoke-direct {v8, v5}, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$map$1;-><init>(Lkotlinx/coroutines/flow/Flow;)V

    check-cast v8, Lkotlinx/coroutines/flow/Flow;

    .line 181
    .end local v7    # "$i$f$unsafeFlow":I
    nop

    .line 185
    .end local v5    # "$this$unsafeTransform$iv$iv":Lkotlinx/coroutines/flow/Flow;
    .end local v6    # "$i$f$unsafeTransform":I
    nop

    .line 81
    .end local v3    # "$i$f$map":I
    .end local v9    # "$this$map$iv":Lkotlinx/coroutines/flow/Flow;
    const/4 v3, 0x1

    iput v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->label:I

    invoke-static {v8, v4, v0, v3, v4}, Lkotlinx/coroutines/flow/FlowKt;->toList$default(Lkotlinx/coroutines/flow/Flow;Ljava/util/List;Lkotlin/coroutines/Continuation;ILjava/lang/Object;)Ljava/lang/Object;

    move-result-object v3

    if-ne v3, v2, :cond_1

    .line 80
    return-object v2

    :cond_1
    :goto_1
    check-cast v3, Ljava/util/List;

    .line 82
    .local v3, "list":Ljava/util/List;
    const/4 v5, 0x4

    invoke-static {v5}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->numbers(I)Lkotlinx/coroutines/flow/Flow;

    move-result-object v7

    .local v7, "$this$fold$iv":Lkotlinx/coroutines/flow/Flow;
    const/4 v5, 0x0

    invoke-static {v5}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object v6

    .local v6, "initial$iv":Ljava/lang/Object;
    const/4 v5, 0x0

    .line 186
    .local v5, "$i$f$fold":I
    new-instance v8, Lkotlin/jvm/internal/Ref$ObjectRef;

    invoke-direct {v8}, Lkotlin/jvm/internal/Ref$ObjectRef;-><init>()V

    .local v8, "accumulator$iv":Lkotlin/jvm/internal/Ref$ObjectRef;
    iput-object v6, v8, Lkotlin/jvm/internal/Ref$ObjectRef;->element:Ljava/lang/Object;

    .line 187
    new-instance v9, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$fold$1;

    invoke-direct {v9, v8}, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$fold$1;-><init>(Lkotlin/jvm/internal/Ref$ObjectRef;)V

    check-cast v9, Lkotlinx/coroutines/flow/FlowCollector;

    iput-object v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$0:Ljava/lang/Object;

    invoke-static {v7}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v10

    iput-object v10, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$1:Ljava/lang/Object;

    invoke-static {v6}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v10

    iput-object v10, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$2:Ljava/lang/Object;

    iput-object v8, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$3:Ljava/lang/Object;

    const/4 v10, 0x2

    iput v10, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->label:I

    invoke-interface {v7, v9, v0}, Lkotlinx/coroutines/flow/Flow;->collect(Lkotlinx/coroutines/flow/FlowCollector;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v9

    if-ne v9, v2, :cond_2

    .line 80
    return-object v2

    .line 187
    :cond_2
    move-object v11, v8

    move-object v8, v3

    move v3, v5

    move-object v5, v11

    .line 190
    .local v3, "$i$f$fold":I
    .local v5, "accumulator$iv":Lkotlin/jvm/internal/Ref$ObjectRef;
    .local v8, "list":Ljava/util/List;
    :goto_2
    iget-object v3, v5, Lkotlin/jvm/internal/Ref$ObjectRef;->element:Ljava/lang/Object;

    .line 82
    .end local v3    # "$i$f$fold":I
    .end local v5    # "accumulator$iv":Lkotlin/jvm/internal/Ref$ObjectRef;
    .end local v6    # "initial$iv":Ljava/lang/Object;
    .end local v7    # "$this$fold$iv":Lkotlinx/coroutines/flow/Flow;
    check-cast v3, Ljava/lang/Number;

    invoke-virtual {v3}, Ljava/lang/Number;->intValue()I

    move-result v3

    .line 83
    .local v3, "folded":I
    const/16 v5, 0x64

    invoke-static {v5}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->numbers(I)Lkotlinx/coroutines/flow/Flow;

    move-result-object v5

    const/4 v6, 0x3

    invoke-static {v5, v6}, Lkotlinx/coroutines/flow/FlowKt;->take(Lkotlinx/coroutines/flow/Flow;I)Lkotlinx/coroutines/flow/Flow;

    move-result-object v5

    new-instance v7, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$first$1;

    invoke-direct {v7, v4}, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$first$1;-><init>(Lkotlin/coroutines/Continuation;)V

    check-cast v7, Lkotlin/jvm/functions/Function2;

    iput-object v8, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$0:Ljava/lang/Object;

    iput-object v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$1:Ljava/lang/Object;

    iput-object v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$2:Ljava/lang/Object;

    iput-object v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->L$3:Ljava/lang/Object;

    iput v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->I$0:I

    iput v6, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$1;->label:I

    invoke-static {v5, v7, v0}, Lkotlinx/coroutines/flow/FlowKt;->first(Lkotlinx/coroutines/flow/Flow;Lkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v4

    if-ne v4, v2, :cond_3

    .line 80
    return-object v2

    .line 83
    :cond_3
    move v2, v3

    move-object v3, v8

    .end local v8    # "list":Ljava/util/List;
    .restart local v2    # "folded":I
    .local v3, "list":Ljava/util/List;
    :goto_3
    check-cast v4, Ljava/lang/Number;

    invoke-virtual {v4}, Ljava/lang/Number;->intValue()I

    move-result v4

    .line 84
    .local v4, "first":I
    new-instance v5, Ljava/lang/StringBuilder;

    invoke-direct {v5}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v5, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v5

    const-string v6, " "

    invoke-virtual {v5, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v5

    return-object v5

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static final launches(Ljava/util/List;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 4
    .param p0, "log"    # Ljava/util/List;
    .param p1, "$completion"    # Lkotlin/coroutines/Continuation;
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

    check-cast v0, Lkotlin/jvm/functions/Function2;

    invoke-static {v0, p1}, Lkotlinx/coroutines/CoroutineScopeKt;->coroutineScope(Lkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v0

    .line 56
    return-object v0
.end method

.method public static final main()V
    .registers 2

    .line 175
    invoke-static {}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->useAll()Ljava/lang/String;

    move-result-object v0

    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    .line 176
    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->main()V

    return-void
.end method

.method public static final numbers(I)Lkotlinx/coroutines/flow/Flow;
    .registers 3
    .param p0, "limit"    # I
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

    check-cast v0, Lkotlin/jvm/functions/Function2;

    invoke-static {v0}, Lkotlinx/coroutines/flow/FlowKt;->flow(Lkotlin/jvm/functions/Function2;)Lkotlinx/coroutines/flow/Flow;

    move-result-object v0

    .line 78
    return-object v0
.end method

.method public static final spawn(Lkotlinx/coroutines/CoroutineScope;Ljava/util/List;Ljava/lang/String;)Lkotlinx/coroutines/Job;
    .registers 11
    .param p0, "$this$spawn"    # Lkotlinx/coroutines/CoroutineScope;
    .param p1, "log"    # Ljava/util/List;
    .param p2, "tag"    # Ljava/lang/String;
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

    const-string v0, "<this>"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    const-string v0, "log"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    const-string v0, "tag"

    invoke-static {p2, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 157
    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$spawn$1;

    const/4 v1, 0x0

    invoke-direct {v0, p1, p2, v1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$spawn$1;-><init>(Ljava/util/List;Ljava/lang/String;Lkotlin/coroutines/Continuation;)V

    move-object v5, v0

    check-cast v5, Lkotlin/jvm/functions/Function2;

    const/4 v6, 0x3

    const/4 v7, 0x0

    const/4 v3, 0x0

    const/4 v4, 0x0

    move-object v2, p0

    .end local p0    # "$this$spawn":Lkotlinx/coroutines/CoroutineScope;
    .local v2, "$this$spawn":Lkotlinx/coroutines/CoroutineScope;
    invoke-static/range {v2 .. v7}, Lkotlinx/coroutines/BuildersKt;->launch$default(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/CoroutineContext;Lkotlinx/coroutines/CoroutineStart;Lkotlin/jvm/functions/Function2;ILjava/lang/Object;)Lkotlinx/coroutines/Job;

    move-result-object p0

    return-object p0
.end method

.method public static final stateFlows(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 3
    .param p0, "$completion"    # Lkotlin/coroutines/Continuation;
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

    check-cast v0, Lkotlin/jvm/functions/Function2;

    invoke-static {v0, p0}, Lkotlinx/coroutines/CoroutineScopeKt;->coroutineScope(Lkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v0

    .line 107
    return-object v0
.end method

.method public static final switched(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 9
    .param p0, "x"    # I
    .param p1, "$completion"    # Lkotlin/coroutines/Continuation;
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

    and-int/2addr v1, v2

    if-eqz v1, :cond_0

    iget v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->label:I

    sub-int/2addr v1, v2

    iput v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->label:I

    goto :goto_0

    :cond_0
    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;

    invoke-direct {v0, p1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;-><init>(Lkotlin/coroutines/Continuation;)V

    .local v0, "$continuation":Lkotlin/coroutines/Continuation;
    :goto_0
    iget-object v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->result:Ljava/lang/Object;

    .local v1, "$result":Ljava/lang/Object;
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v2

    .line 66
    iget v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->label:I

    const/4 v4, 0x0

    packed-switch v3, :pswitch_data_0

    .end local v0    # "$continuation":Lkotlin/coroutines/Continuation;
    .end local v1    # "$result":Ljava/lang/Object;
    new-instance v0, Ljava/lang/IllegalStateException;

    const-string v1, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {v0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v0

    .restart local v0    # "$continuation":Lkotlin/coroutines/Continuation;
    .restart local v1    # "$result":Ljava/lang/Object;
    :pswitch_0
    iget v2, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->I$1:I

    .local v2, "off":I
    iget p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->I$0:I

    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v4, v1

    goto :goto_2

    .end local v2    # "off":I
    :pswitch_1
    iget p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->I$0:I

    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v3, v1

    goto :goto_1

    :pswitch_2
    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    .line 67
    invoke-static {}, Lkotlinx/coroutines/Dispatchers;->getDefault()Lkotlinx/coroutines/CoroutineDispatcher;

    move-result-object v3

    check-cast v3, Lkotlin/coroutines/CoroutineContext;

    new-instance v5, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$off$1;

    invoke-direct {v5, p0, v4}, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$off$1;-><init>(ILkotlin/coroutines/Continuation;)V

    check-cast v5, Lkotlin/jvm/functions/Function2;

    iput p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->I$0:I

    const/4 v6, 0x1

    iput v6, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->label:I

    invoke-static {v3, v5, v0}, Lkotlinx/coroutines/BuildersKt;->withContext(Lkotlin/coroutines/CoroutineContext;Lkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v3

    if-ne v3, v2, :cond_1

    .line 66
    return-object v2

    .line 67
    :cond_1
    :goto_1
    check-cast v3, Ljava/lang/Number;

    invoke-virtual {v3}, Ljava/lang/Number;->intValue()I

    move-result v3

    .line 68
    .local v3, "off":I
    new-instance v5, Lkotlinx/coroutines/CoroutineName;

    const-string v6, "named"

    invoke-direct {v5, v6}, Lkotlinx/coroutines/CoroutineName;-><init>(Ljava/lang/String;)V

    check-cast v5, Lkotlin/coroutines/CoroutineContext;

    new-instance v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$name$1;

    invoke-direct {v6, v4}, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$name$1;-><init>(Lkotlin/coroutines/Continuation;)V

    check-cast v6, Lkotlin/jvm/functions/Function2;

    iput p0, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->I$0:I

    iput v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->I$1:I

    const/4 v4, 0x2

    iput v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$switched$1;->label:I

    invoke-static {v5, v6, v0}, Lkotlinx/coroutines/BuildersKt;->withContext(Lkotlin/coroutines/CoroutineContext;Lkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v4

    if-ne v4, v2, :cond_2

    .line 66
    return-object v2

    .line 68
    :cond_2
    move v2, v3

    .line 66
    .end local v3    # "off":I
    .restart local v2    # "off":I
    :goto_2
    move-object v3, v4

    check-cast v3, Ljava/lang/String;

    .line 69
    .local v3, "name":Ljava/lang/String;
    new-instance v4, Ljava/lang/StringBuilder;

    invoke-direct {v4}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v4, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v4

    const-string v5, " "

    invoke-virtual {v4, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v4

    return-object v4

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static final timeouts(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 9
    .param p0, "$completion"    # Lkotlin/coroutines/Continuation;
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

    and-int/2addr v1, v2

    if-eqz v1, :cond_0

    iget v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;->label:I

    sub-int/2addr v1, v2

    iput v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;->label:I

    goto :goto_0

    :cond_0
    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;

    invoke-direct {v0, p0}, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;-><init>(Lkotlin/coroutines/Continuation;)V

    .local v0, "$continuation":Lkotlin/coroutines/Continuation;
    :goto_0
    iget-object v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;->result:Ljava/lang/Object;

    .local v1, "$result":Ljava/lang/Object;
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v2

    .line 150
    iget v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;->label:I

    const/4 v4, 0x0

    packed-switch v3, :pswitch_data_0

    .end local v0    # "$continuation":Lkotlin/coroutines/Continuation;
    .end local v1    # "$result":Ljava/lang/Object;
    new-instance v0, Ljava/lang/IllegalStateException;

    const-string v1, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {v0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v0

    .restart local v0    # "$continuation":Lkotlin/coroutines/Continuation;
    .restart local v1    # "$result":Ljava/lang/Object;
    :pswitch_0
    iget-object v2, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;->L$0:Ljava/lang/Object;

    check-cast v2, Ljava/lang/String;

    .local v2, "fast":Ljava/lang/String;
    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v4, v1

    goto :goto_2

    .end local v2    # "fast":Ljava/lang/String;
    :pswitch_1
    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v3, v1

    goto :goto_1

    :pswitch_2
    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    .line 151
    new-instance v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$fast$1;

    invoke-direct {v3, v4}, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$fast$1;-><init>(Lkotlin/coroutines/Continuation;)V

    check-cast v3, Lkotlin/jvm/functions/Function2;

    const/4 v5, 0x1

    iput v5, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;->label:I

    const-wide/16 v5, 0x3e8

    invoke-static {v5, v6, v3, v0}, Lkotlinx/coroutines/TimeoutKt;->withTimeoutOrNull(JLkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v3

    if-ne v3, v2, :cond_1

    .line 150
    return-object v2

    :cond_1
    :goto_1
    check-cast v3, Ljava/lang/String;

    .line 152
    .local v3, "fast":Ljava/lang/String;
    new-instance v5, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$slow$1;

    invoke-direct {v5, v4}, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$slow$1;-><init>(Lkotlin/coroutines/Continuation;)V

    check-cast v5, Lkotlin/jvm/functions/Function2;

    iput-object v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;->L$0:Ljava/lang/Object;

    const/4 v4, 0x2

    iput v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$timeouts$1;->label:I

    const-wide/16 v6, 0x5

    invoke-static {v6, v7, v5, v0}, Lkotlinx/coroutines/TimeoutKt;->withTimeoutOrNull(JLkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v4

    if-ne v4, v2, :cond_2

    .line 150
    return-object v2

    .line 152
    :cond_2
    move-object v2, v3

    .line 150
    .end local v3    # "fast":Ljava/lang/String;
    .restart local v2    # "fast":Ljava/lang/String;
    :goto_2
    move-object v3, v4

    check-cast v3, Ljava/lang/String;

    .line 153
    .local v3, "slow":Ljava/lang/String;
    new-instance v4, Ljava/lang/StringBuilder;

    invoke-direct {v4}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v4, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v4

    const-string v5, " "

    invoke-virtual {v4, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v4

    return-object v4

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 3

    .line 159
    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$useAll$1;

    const/4 v1, 0x0

    invoke-direct {v0, v1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$useAll$1;-><init>(Lkotlin/coroutines/Continuation;)V

    check-cast v0, Lkotlin/jvm/functions/Function2;

    const/4 v2, 0x1

    invoke-static {v1, v0, v2, v1}, Lkotlinx/coroutines/BuildersKt;->runBlocking$default(Lkotlin/coroutines/CoroutineContext;Lkotlin/jvm/functions/Function2;ILjava/lang/Object;)Ljava/lang/Object;

    move-result-object v0

    check-cast v0, Ljava/lang/String;

    .line 172
    return-object v0
.end method
