.class final Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;
.super Lkotlin/coroutines/jvm/internal/SuspendLambda;
.source "SourceFile"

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
.method public constructor <init>(Lkotlin/coroutines/Continuation;)V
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

    new-instance p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;

    invoke-direct {p0, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;-><init>(Lkotlin/coroutines/Continuation;)V

    iput-object p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$0:Ljava/lang/Object;

    return-object p0
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    check-cast p1, Lkotlinx/coroutines/CoroutineScope;

    check-cast p2, Lkotlin/coroutines/Continuation;

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->invoke(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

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

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->create(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;

    move-result-object p0

    check-cast p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;

    sget-object p1, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    invoke-virtual {p0, p1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 16

    iget-object v0, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$0:Ljava/lang/Object;

    move-object v1, v0

    check-cast v1, Lkotlinx/coroutines/CoroutineScope;

    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v0

    .line 110
    iget v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->label:I

    const/4 v7, 0x6

    const/4 v8, 0x1

    const/4 v9, 0x0

    const/4 v10, 0x0

    packed-switch v2, :pswitch_data_0

    new-instance p0, Ljava/lang/IllegalStateException;

    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw p0

    :pswitch_0
    iget v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$1:I

    iget v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    iget-object v4, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$5:Ljava/lang/Object;

    check-cast v4, Lkotlinx/coroutines/channels/ChannelIterator;

    iget-object v5, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$4:Ljava/lang/Object;

    check-cast v5, Lkotlinx/coroutines/channels/ReceiveChannel;

    iget-object v6, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$3:Ljava/lang/Object;

    check-cast v6, Ljava/lang/String;

    iget-object v8, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    check-cast v8, Lkotlinx/coroutines/channels/Channel;

    iget-object v9, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    check-cast v9, Lkotlinx/coroutines/channels/Channel;

    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto/16 :goto_9

    :pswitch_1
    iget v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    iget-object v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$3:Ljava/lang/Object;

    iget-object v4, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    check-cast v4, Lkotlinx/coroutines/channels/Channel;

    iget-object v5, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    check-cast v5, Lkotlinx/coroutines/channels/Channel;

    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    :goto_0
    move v8, v2

    move-object v11, v4

    move-object v12, v5

    goto/16 :goto_6

    :pswitch_2
    iget v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    iget-object v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    check-cast v3, Lkotlinx/coroutines/channels/Channel;

    iget-object v4, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    check-cast v4, Lkotlinx/coroutines/channels/Channel;

    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    :cond_0
    move-object v5, v4

    move-object v4, v3

    goto/16 :goto_5

    :pswitch_3
    iget v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    iget-object v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    check-cast v3, Lkotlinx/coroutines/channels/Channel;

    iget-object v4, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    check-cast v4, Lkotlinx/coroutines/channels/Channel;

    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto/16 :goto_4

    :pswitch_4
    iget v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    iget-object v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    check-cast v3, Lkotlinx/coroutines/channels/Channel;

    iget-object v4, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    check-cast v4, Lkotlinx/coroutines/channels/Channel;

    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto :goto_3

    :pswitch_5
    iget v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    iget-object v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    check-cast v3, Lkotlinx/coroutines/channels/ChannelIterator;

    iget-object v4, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    check-cast v4, Lkotlinx/coroutines/channels/Channel;

    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto :goto_2

    :pswitch_6
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    const/4 p1, 0x7

    .line 111
    invoke-static {v9, v10, v10, p1, v10}, Lkotlinx/coroutines/channels/ChannelKt;->Channel$default(ILkotlinx/coroutines/channels/BufferOverflow;Lkotlin/jvm/functions/Function1;ILjava/lang/Object;)Lkotlinx/coroutines/channels/Channel;

    move-result-object p1

    .line 112
    new-instance v4, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2$1;

    invoke-direct {v4, p1, v10}, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2$1;-><init>(Lkotlinx/coroutines/channels/Channel;Lkotlin/coroutines/Continuation;)V

    const/4 v5, 0x3

    const/4 v6, 0x0

    const/4 v2, 0x0

    const/4 v3, 0x0

    invoke-static/range {v1 .. v6}, Lkotlinx/coroutines/BuildersKt;->launch$default(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/CoroutineContext;Lkotlinx/coroutines/CoroutineStart;Lkotlin/jvm/functions/Function2;ILjava/lang/Object;)Lkotlinx/coroutines/Job;

    .line 117
    invoke-interface {p1}, Lkotlinx/coroutines/channels/Channel;->iterator()Lkotlinx/coroutines/channels/ChannelIterator;

    move-result-object v2

    move-object v4, p1

    move-object v3, v2

    move v2, v9

    :goto_1
    iput-object v1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$0:Ljava/lang/Object;

    invoke-static {v4}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object p1

    iput-object p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    iput-object v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    iput v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    iput v8, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->label:I

    invoke-interface {v3, p0}, Lkotlinx/coroutines/channels/ChannelIterator;->hasNext(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p1

    if-eq p1, v0, :cond_2

    :goto_2
    check-cast p1, Ljava/lang/Boolean;

    invoke-virtual {p1}, Ljava/lang/Boolean;->booleanValue()Z

    move-result p1

    if-eqz p1, :cond_1

    invoke-interface {v3}, Lkotlinx/coroutines/channels/ChannelIterator;->next()Ljava/lang/Object;

    move-result-object p1

    check-cast p1, Ljava/lang/Number;

    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    move-result p1

    add-int/2addr v2, p1

    goto :goto_1

    :cond_1
    const/4 p1, 0x2

    .line 118
    invoke-static {p1, v10, v10, v7, v10}, Lkotlinx/coroutines/channels/ChannelKt;->Channel$default(ILkotlinx/coroutines/channels/BufferOverflow;Lkotlin/jvm/functions/Function1;ILjava/lang/Object;)Lkotlinx/coroutines/channels/Channel;

    move-result-object v3

    .line 119
    iput-object v1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$0:Ljava/lang/Object;

    invoke-static {v4}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v5

    iput-object v5, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    iput-object v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    iput v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    iput p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->label:I

    const-string p1, "x"

    invoke-interface {v3, p1, p0}, Lkotlinx/coroutines/channels/Channel;->send(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p1

    if-eq p1, v0, :cond_2

    .line 120
    :goto_3
    iput-object v1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$0:Ljava/lang/Object;

    invoke-static {v4}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object p1

    iput-object p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    iput-object v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    iput v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    const/4 p1, 0x3

    iput p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->label:I

    const-string p1, "y"

    invoke-interface {v3, p1, p0}, Lkotlinx/coroutines/channels/Channel;->send(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p1

    if-eq p1, v0, :cond_2

    .line 121
    :goto_4
    invoke-static {v3, v10, v8, v10}, Lkotlinx/coroutines/channels/SendChannel$DefaultImpls;->close$default(Lkotlinx/coroutines/channels/SendChannel;Ljava/lang/Throwable;ILjava/lang/Object;)Z

    .line 122
    iput-object v1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$0:Ljava/lang/Object;

    invoke-static {v4}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object p1

    iput-object p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    iput-object v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    iput v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    const/4 p1, 0x4

    iput p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->label:I

    invoke-interface {v3, p0}, Lkotlinx/coroutines/channels/Channel;->receive(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p1

    if-ne p1, v0, :cond_0

    goto/16 :goto_8

    :goto_5
    iput-object v1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$0:Ljava/lang/Object;

    invoke-static {v5}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v3

    iput-object v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    invoke-static {v4}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v3

    iput-object v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    iput-object p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$3:Ljava/lang/Object;

    iput v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    const/4 v3, 0x5

    iput v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->label:I

    invoke-interface {v4, p0}, Lkotlinx/coroutines/channels/Channel;->receive(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v3

    if-eq v3, v0, :cond_2

    move-object v8, v3

    move-object v3, p1

    move-object p1, v8

    goto/16 :goto_0

    .line 110
    :goto_6
    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v2, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p1

    .line 123
    new-instance v4, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2$squares$1;

    invoke-direct {v4, v10}, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2$squares$1;-><init>(Lkotlin/coroutines/Continuation;)V

    const/4 v5, 0x3

    const/4 v6, 0x0

    const/4 v2, 0x0

    const/4 v3, 0x0

    invoke-static/range {v1 .. v6}, Lkotlinx/coroutines/channels/ProduceKt;->produce$default(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/CoroutineContext;ILkotlin/jvm/functions/Function2;ILjava/lang/Object;)Lkotlinx/coroutines/channels/ReceiveChannel;

    move-result-object v2

    .line 125
    invoke-interface {v2}, Lkotlinx/coroutines/channels/ReceiveChannel;->iterator()Lkotlinx/coroutines/channels/ChannelIterator;

    move-result-object v3

    move-object v6, p1

    move-object v5, v2

    move-object v4, v3

    move v3, v8

    move p1, v9

    move-object v8, v11

    move-object v9, v12

    :goto_7
    invoke-static {v1}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v2

    iput-object v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$0:Ljava/lang/Object;

    invoke-static {v9}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v2

    iput-object v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$1:Ljava/lang/Object;

    invoke-static {v8}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v2

    iput-object v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$2:Ljava/lang/Object;

    iput-object v6, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$3:Ljava/lang/Object;

    invoke-static {v5}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v2

    iput-object v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$4:Ljava/lang/Object;

    iput-object v4, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->L$5:Ljava/lang/Object;

    iput v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$0:I

    iput p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->I$1:I

    iput v7, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->label:I

    invoke-interface {v4, p0}, Lkotlinx/coroutines/channels/ChannelIterator;->hasNext(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v2

    if-ne v2, v0, :cond_3

    :cond_2
    :goto_8
    return-object v0

    :cond_3
    move-object v13, v2

    move v2, p1

    move-object p1, v13

    :goto_9
    check-cast p1, Ljava/lang/Boolean;

    invoke-virtual {p1}, Ljava/lang/Boolean;->booleanValue()Z

    move-result p1

    if-eqz p1, :cond_4

    invoke-interface {v4}, Lkotlinx/coroutines/channels/ChannelIterator;->next()Ljava/lang/Object;

    move-result-object p1

    check-cast p1, Ljava/lang/Number;

    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    move-result p1

    add-int/2addr p1, v2

    goto :goto_7

    .line 126
    :cond_4
    new-instance p0, Ljava/lang/StringBuilder;

    invoke-direct {p0}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {p0, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string p1, " "

    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0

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
