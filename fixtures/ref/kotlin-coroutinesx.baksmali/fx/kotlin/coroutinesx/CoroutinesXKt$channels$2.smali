.class final Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;
.super Lkotlin/coroutines/jvm/internal/SuspendLambda;
.source "CoroutinesX.kt"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/coroutinesx/CoroutinesXKt;->channels(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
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
    c = "fx.kotlin.coroutinesx.CoroutinesXKt$channels$2"
    f = "CoroutinesX.kt"
    i = {
        0x0,
        0x0,
        0x0,
        0x1,
        0x1,
        0x1,
        0x1,
        0x2,
        0x2,
        0x2,
        0x2,
        0x3,
        0x3,
        0x3,
        0x3,
        0x4,
        0x4,
        0x4,
        0x4,
        0x5,
        0x5,
        0x5,
        0x5,
        0x5,
        0x5,
        0x5
    }
    l = {
        0x75,
        0x77,
        0x78,
        0x7a,
        0x7a,
        0x7d
    }
    m = "invokeSuspend"
    n = {
        "$this$coroutineScope",
        "ch",
        "sum",
        "$this$coroutineScope",
        "ch",
        "buffered",
        "sum",
        "$this$coroutineScope",
        "ch",
        "buffered",
        "sum",
        "$this$coroutineScope",
        "ch",
        "buffered",
        "sum",
        "$this$coroutineScope",
        "ch",
        "buffered",
        "sum",
        "$this$coroutineScope",
        "ch",
        "buffered",
        "got",
        "squares",
        "sum",
        "total"
    }
    nl = {
        0x76,
        0x78,
        0x79,
        0x7a,
        0x7b,
        0x7e
    }
    s = {
        "L$0",
        "L$1",
        "I$0",
        "L$0",
        "L$1",
        "L$2",
        "I$0",
        "L$0",
        "L$1",
        "L$2",
        "I$0",
        "L$0",
        "L$1",
        "L$2",
        "I$0",
        "L$0",
        "L$1",
        "L$2",
        "I$0",
        "L$0",
        "L$1",
        "L$2",
        "L$3",
        "L$4",
        "I$0",
        "I$1"
    }
    v = 0x2
.end annotation


# instance fields
.field I$0:I

.field I$1:I

.field private synthetic L$0:Ljava/lang/Object;

.field L$1:Ljava/lang/Object;

.field L$2:Ljava/lang/Object;

.field L$3:Ljava/lang/Object;

.field L$4:Ljava/lang/Object;

.field L$5:Ljava/lang/Object;

.field label:I


# direct methods
.method constructor <init>(Lkotlin/coroutines/Continuation;)V
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;",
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

    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;

    invoke-direct {v0, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;-><init>(Lkotlin/coroutines/Continuation;)V

    iput-object p1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$0:Ljava/lang/Object;

    check-cast v0, Lkotlin/coroutines/Continuation;

    return-object v0
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    check-cast p1, Lkotlinx/coroutines/CoroutineScope;

    check-cast p2, Lkotlin/coroutines/Continuation;

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->invoke(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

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

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->create(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;

    move-result-object v0

    check-cast v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;

    sget-object v1, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    invoke-virtual {v0, v1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 21
    .param p1, "$result"    # Ljava/lang/Object;

    move-object/from16 v0, p0

    iget-object v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$0:Ljava/lang/Object;

    move-object v2, v1

    check-cast v2, Lkotlinx/coroutines/CoroutineScope;

    .local v2, "$this$coroutineScope":Lkotlinx/coroutines/CoroutineScope;
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v1

    .line 110
    iget v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->label:I

    const/4 v8, 0x6

    const/4 v9, 0x1

    const/4 v10, 0x0

    packed-switch v3, :pswitch_data_0

    .end local p0    # "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;
    new-instance v1, Ljava/lang/IllegalStateException;

    const-string v3, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {v1, v3}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v1

    .restart local p0    # "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;
    :pswitch_0
    iget v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$1:I

    .local v3, "total":I
    iget v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    .local v4, "sum":I
    iget-object v5, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$5:Ljava/lang/Object;

    check-cast v5, Lkotlinx/coroutines/channels/ChannelIterator;

    iget-object v6, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$4:Ljava/lang/Object;

    check-cast v6, Lkotlinx/coroutines/channels/ReceiveChannel;

    .local v6, "squares":Lkotlinx/coroutines/channels/ReceiveChannel;
    iget-object v7, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$3:Ljava/lang/Object;

    check-cast v7, Ljava/lang/String;

    .local v7, "got":Ljava/lang/String;
    iget-object v9, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    check-cast v9, Lkotlinx/coroutines/channels/Channel;

    .local v9, "buffered":Lkotlinx/coroutines/channels/Channel;
    iget-object v10, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    check-cast v10, Lkotlinx/coroutines/channels/Channel;

    .local v10, "ch":Lkotlinx/coroutines/channels/Channel;
    invoke-static/range {p1 .. p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object/from16 v13, p1

    move-object v12, v2

    move-object v11, v10

    move-object v2, v1

    move-object v10, v9

    move-object v1, v13

    move-object v9, v6

    move-object v6, v0

    goto/16 :goto_7

    .end local v3    # "total":I
    .end local v4    # "sum":I
    .end local v6    # "squares":Lkotlinx/coroutines/channels/ReceiveChannel;
    .end local v7    # "got":Ljava/lang/String;
    .end local v9    # "buffered":Lkotlinx/coroutines/channels/Channel;
    .end local v10    # "ch":Lkotlinx/coroutines/channels/Channel;
    :pswitch_1
    iget v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    .local v3, "sum":I
    iget-object v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$3:Ljava/lang/Object;

    iget-object v5, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    check-cast v5, Lkotlinx/coroutines/channels/Channel;

    .local v5, "buffered":Lkotlinx/coroutines/channels/Channel;
    iget-object v6, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    check-cast v6, Lkotlinx/coroutines/channels/Channel;

    .local v6, "ch":Lkotlinx/coroutines/channels/Channel;
    invoke-static/range {p1 .. p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object/from16 v11, p1

    move-object v12, v2

    move-object v7, v6

    move-object v6, v0

    move-object v2, v1

    move-object v1, v11

    goto/16 :goto_5

    .end local v3    # "sum":I
    .end local v5    # "buffered":Lkotlinx/coroutines/channels/Channel;
    .end local v6    # "ch":Lkotlinx/coroutines/channels/Channel;
    :pswitch_2
    iget v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    .restart local v3    # "sum":I
    iget-object v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    check-cast v4, Lkotlinx/coroutines/channels/Channel;

    .local v4, "buffered":Lkotlinx/coroutines/channels/Channel;
    iget-object v5, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    check-cast v5, Lkotlinx/coroutines/channels/Channel;

    .local v5, "ch":Lkotlinx/coroutines/channels/Channel;
    invoke-static/range {p1 .. p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object/from16 v9, p1

    move-object v6, v0

    move-object v7, v5

    move-object v5, v4

    move v4, v3

    move-object v3, v2

    move-object v2, v1

    move-object v1, v9

    goto/16 :goto_4

    .end local v3    # "sum":I
    .end local v4    # "buffered":Lkotlinx/coroutines/channels/Channel;
    .end local v5    # "ch":Lkotlinx/coroutines/channels/Channel;
    :pswitch_3
    iget v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    .restart local v3    # "sum":I
    iget-object v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    check-cast v4, Lkotlinx/coroutines/channels/Channel;

    .restart local v4    # "buffered":Lkotlinx/coroutines/channels/Channel;
    iget-object v5, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    check-cast v5, Lkotlinx/coroutines/channels/Channel;

    .restart local v5    # "ch":Lkotlinx/coroutines/channels/Channel;
    invoke-static/range {p1 .. p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v6, v0

    move-object v7, v4

    move v4, v3

    move-object v3, v2

    move-object v2, v1

    move-object/from16 v1, p1

    goto/16 :goto_3

    .end local v3    # "sum":I
    .end local v4    # "buffered":Lkotlinx/coroutines/channels/Channel;
    .end local v5    # "ch":Lkotlinx/coroutines/channels/Channel;
    :pswitch_4
    iget v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    .restart local v3    # "sum":I
    iget-object v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    check-cast v4, Lkotlinx/coroutines/channels/Channel;

    .restart local v4    # "buffered":Lkotlinx/coroutines/channels/Channel;
    iget-object v5, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    check-cast v5, Lkotlinx/coroutines/channels/Channel;

    .restart local v5    # "ch":Lkotlinx/coroutines/channels/Channel;
    invoke-static/range {p1 .. p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v6, v0

    move-object v7, v4

    move v4, v3

    move-object v3, v2

    move-object v2, v1

    move-object/from16 v1, p1

    goto/16 :goto_2

    .end local v3    # "sum":I
    .end local v4    # "buffered":Lkotlinx/coroutines/channels/Channel;
    .end local v5    # "ch":Lkotlinx/coroutines/channels/Channel;
    :pswitch_5
    iget v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    .restart local v3    # "sum":I
    iget-object v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    check-cast v4, Lkotlinx/coroutines/channels/ChannelIterator;

    iget-object v5, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    check-cast v5, Lkotlinx/coroutines/channels/Channel;

    .restart local v5    # "ch":Lkotlinx/coroutines/channels/Channel;
    invoke-static/range {p1 .. p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object/from16 v7, p1

    move-object v6, v0

    move-object v11, v5

    move-object v5, v4

    move v4, v3

    move-object v3, v2

    move-object v2, v1

    move-object v1, v7

    goto :goto_1

    .end local v3    # "sum":I
    .end local v5    # "ch":Lkotlinx/coroutines/channels/Channel;
    :pswitch_6
    invoke-static/range {p1 .. p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    .line 111
    const/4 v3, 0x0

    const/4 v4, 0x7

    invoke-static {v3, v10, v10, v4, v10}, Lkotlinx/coroutines/channels/ChannelKt;->Channel$default(ILkotlinx/coroutines/channels/BufferOverflow;Lkotlin/jvm/functions/Function1;ILjava/lang/Object;)Lkotlinx/coroutines/channels/Channel;

    move-result-object v11

    .line 112
    .local v11, "ch":Lkotlinx/coroutines/channels/Channel;
    new-instance v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2$1;

    invoke-direct {v3, v11, v10}, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2$1;-><init>(Lkotlinx/coroutines/channels/Channel;Lkotlin/coroutines/Continuation;)V

    move-object v5, v3

    check-cast v5, Lkotlin/jvm/functions/Function2;

    const/4 v6, 0x3

    const/4 v7, 0x0

    const/4 v3, 0x0

    const/4 v4, 0x0

    invoke-static/range {v2 .. v7}, Lkotlinx/coroutines/BuildersKt;->launch$default(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/CoroutineContext;Lkotlinx/coroutines/CoroutineStart;Lkotlin/jvm/functions/Function2;ILjava/lang/Object;)Lkotlinx/coroutines/Job;

    .line 116
    const/4 v3, 0x0

    .line 117
    .restart local v3    # "sum":I
    invoke-interface {v11}, Lkotlinx/coroutines/channels/Channel;->iterator()Lkotlinx/coroutines/channels/ChannelIterator;

    move-result-object v4

    move-object v6, v0

    move-object v5, v4

    move v4, v3

    move-object v3, v2

    move-object v2, v1

    move-object/from16 v1, p1

    .end local v2    # "$this$coroutineScope":Lkotlinx/coroutines/CoroutineScope;
    .end local p0    # "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;
    .end local p1    # "$result":Ljava/lang/Object;
    .local v1, "$result":Ljava/lang/Object;
    .local v3, "$this$coroutineScope":Lkotlinx/coroutines/CoroutineScope;
    .local v4, "sum":I
    .local v6, "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;
    :goto_0
    move-object v7, v6

    check-cast v7, Lkotlin/coroutines/Continuation;

    iput-object v3, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$0:Ljava/lang/Object;

    invoke-static {v11}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v12

    iput-object v12, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    iput-object v5, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    iput v4, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    iput v9, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->label:I

    invoke-interface {v5, v7}, Lkotlinx/coroutines/channels/ChannelIterator;->hasNext(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v7

    if-ne v7, v2, :cond_0

    .line 110
    return-object v2

    .line 117
    :cond_0
    :goto_1
    check-cast v7, Ljava/lang/Boolean;

    invoke-virtual {v7}, Ljava/lang/Boolean;->booleanValue()Z

    move-result v7

    if-eqz v7, :cond_1

    invoke-interface {v5}, Lkotlinx/coroutines/channels/ChannelIterator;->next()Ljava/lang/Object;

    move-result-object v7

    check-cast v7, Ljava/lang/Number;

    invoke-virtual {v7}, Ljava/lang/Number;->intValue()I

    move-result v7

    .local v7, "v":I
    add-int/2addr v4, v7

    .end local v7    # "v":I
    goto :goto_0

    .line 118
    :cond_1
    const/4 v5, 0x2

    invoke-static {v5, v10, v10, v8, v10}, Lkotlinx/coroutines/channels/ChannelKt;->Channel$default(ILkotlinx/coroutines/channels/BufferOverflow;Lkotlin/jvm/functions/Function1;ILjava/lang/Object;)Lkotlinx/coroutines/channels/Channel;

    move-result-object v7

    .line 119
    .local v7, "buffered":Lkotlinx/coroutines/channels/Channel;
    move-object v12, v6

    check-cast v12, Lkotlin/coroutines/Continuation;

    iput-object v3, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$0:Ljava/lang/Object;

    invoke-static {v11}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v13

    iput-object v13, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    iput-object v7, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    iput v4, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    iput v5, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->label:I

    const-string v5, "x"

    invoke-interface {v7, v5, v12}, Lkotlinx/coroutines/channels/Channel;->send(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v5

    if-ne v5, v2, :cond_2

    .line 110
    return-object v2

    .line 119
    :cond_2
    move-object v5, v11

    .line 120
    .end local v11    # "ch":Lkotlinx/coroutines/channels/Channel;
    .restart local v5    # "ch":Lkotlinx/coroutines/channels/Channel;
    :goto_2
    move-object v11, v6

    check-cast v11, Lkotlin/coroutines/Continuation;

    iput-object v3, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$0:Ljava/lang/Object;

    invoke-static {v5}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v12

    iput-object v12, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    iput-object v7, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    iput v4, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    const/4 v12, 0x3

    iput v12, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->label:I

    const-string v12, "y"

    invoke-interface {v7, v12, v11}, Lkotlinx/coroutines/channels/Channel;->send(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v11

    if-ne v11, v2, :cond_3

    .line 110
    return-object v2

    .line 121
    :cond_3
    :goto_3
    move-object v11, v7

    check-cast v11, Lkotlinx/coroutines/channels/SendChannel;

    invoke-static {v11, v10, v9, v10}, Lkotlinx/coroutines/channels/SendChannel$DefaultImpls;->close$default(Lkotlinx/coroutines/channels/SendChannel;Ljava/lang/Throwable;ILjava/lang/Object;)Z

    .line 122
    move-object v9, v6

    check-cast v9, Lkotlin/coroutines/Continuation;

    iput-object v3, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$0:Ljava/lang/Object;

    invoke-static {v5}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v11

    iput-object v11, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    iput-object v7, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    iput v4, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    const/4 v11, 0x4

    iput v11, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->label:I

    invoke-interface {v7, v9}, Lkotlinx/coroutines/channels/Channel;->receive(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v9

    if-ne v9, v2, :cond_4

    .line 110
    return-object v2

    .line 122
    :cond_4
    move-object/from16 v18, v7

    move-object v7, v5

    move-object/from16 v5, v18

    .line 110
    .local v5, "buffered":Lkotlinx/coroutines/channels/Channel;
    .local v7, "ch":Lkotlinx/coroutines/channels/Channel;
    :goto_4
    move-object v11, v6

    check-cast v11, Lkotlin/coroutines/Continuation;

    .line 122
    iput-object v3, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$0:Ljava/lang/Object;

    invoke-static {v7}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v12

    iput-object v12, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    invoke-static {v5}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v12

    iput-object v12, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    iput-object v9, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$3:Ljava/lang/Object;

    iput v4, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    const/4 v12, 0x5

    iput v12, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->label:I

    invoke-interface {v5, v11}, Lkotlinx/coroutines/channels/Channel;->receive(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v11

    if-ne v11, v2, :cond_5

    .line 110
    return-object v2

    .line 122
    :cond_5
    move-object v12, v3

    move v3, v4

    move-object v4, v9

    .line 110
    .end local v4    # "sum":I
    .local v3, "sum":I
    .local v12, "$this$coroutineScope":Lkotlinx/coroutines/CoroutineScope;
    :goto_5
    new-instance v9, Ljava/lang/StringBuilder;

    invoke-direct {v9}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v9, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v4

    .line 123
    .local v4, "got":Ljava/lang/String;
    new-instance v9, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2$squares$1;

    invoke-direct {v9, v10}, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2$squares$1;-><init>(Lkotlin/coroutines/Continuation;)V

    move-object v15, v9

    check-cast v15, Lkotlin/jvm/functions/Function2;

    const/16 v16, 0x3

    const/16 v17, 0x0

    const/4 v13, 0x0

    const/4 v14, 0x0

    invoke-static/range {v12 .. v17}, Lkotlinx/coroutines/channels/ProduceKt;->produce$default(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/CoroutineContext;ILkotlin/jvm/functions/Function2;ILjava/lang/Object;)Lkotlinx/coroutines/channels/ReceiveChannel;

    move-result-object v9

    .line 124
    .local v9, "squares":Lkotlinx/coroutines/channels/ReceiveChannel;
    const/4 v10, 0x0

    .line 125
    .local v10, "total":I
    invoke-interface {v9}, Lkotlinx/coroutines/channels/ReceiveChannel;->iterator()Lkotlinx/coroutines/channels/ChannelIterator;

    move-result-object v11

    move-object/from16 v18, v4

    move v4, v3

    move v3, v10

    move-object v10, v5

    move-object v5, v11

    move-object v11, v7

    move-object/from16 v7, v18

    .end local v5    # "buffered":Lkotlinx/coroutines/channels/Channel;
    .local v3, "total":I
    .local v4, "sum":I
    .local v7, "got":Ljava/lang/String;
    .local v10, "buffered":Lkotlinx/coroutines/channels/Channel;
    .restart local v11    # "ch":Lkotlinx/coroutines/channels/Channel;
    :goto_6
    move-object v13, v6

    check-cast v13, Lkotlin/coroutines/Continuation;

    invoke-static {v12}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v14

    iput-object v14, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$0:Ljava/lang/Object;

    invoke-static {v11}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v14

    iput-object v14, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    invoke-static {v10}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v14

    iput-object v14, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    iput-object v7, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$3:Ljava/lang/Object;

    invoke-static {v9}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v14

    iput-object v14, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$4:Ljava/lang/Object;

    iput-object v5, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$5:Ljava/lang/Object;

    iput v4, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    iput v3, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$1:I

    iput v8, v6, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->label:I

    invoke-interface {v5, v13}, Lkotlinx/coroutines/channels/ChannelIterator;->hasNext(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v13

    if-ne v13, v2, :cond_6

    .line 110
    return-object v2

    .line 125
    :cond_6
    :goto_7
    check-cast v13, Ljava/lang/Boolean;

    invoke-virtual {v13}, Ljava/lang/Boolean;->booleanValue()Z

    move-result v13

    if-eqz v13, :cond_7

    invoke-interface {v5}, Lkotlinx/coroutines/channels/ChannelIterator;->next()Ljava/lang/Object;

    move-result-object v13

    check-cast v13, Ljava/lang/Number;

    invoke-virtual {v13}, Ljava/lang/Number;->intValue()I

    move-result v13

    .local v13, "s":I
    add-int/2addr v3, v13

    .end local v13    # "s":I
    goto :goto_6

    .line 126
    :cond_7
    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v2, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v2

    const-string v5, " "

    invoke-virtual {v2, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v2

    return-object v2

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_6
        :pswitch_5
        :pswitch_4
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
