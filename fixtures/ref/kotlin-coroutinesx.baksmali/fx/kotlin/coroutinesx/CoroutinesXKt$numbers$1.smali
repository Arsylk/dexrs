.class final Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;
.super Lkotlin/coroutines/jvm/internal/SuspendLambda;
.source "CoroutinesX.kt"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/coroutinesx/CoroutinesXKt;->numbers(I)Lkotlinx/coroutines/flow/Flow;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = null
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Lkotlin/coroutines/jvm/internal/SuspendLambda;",
        "Lkotlin/jvm/functions/Function2<",
        "Lkotlinx/coroutines/flow/FlowCollector<",
        "-",
        "Ljava/lang/Integer;",
        ">;",
        "Lkotlin/coroutines/Continuation<",
        "-",
        "Lkotlin/Unit;",
        ">;",
        "Ljava/lang/Object;",
        ">;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u000e\n\u0000\n\u0002\u0010\u0002\n\u0002\u0018\u0002\n\u0002\u0010\u0008\u0010\u0000\u001a\u00020\u0001*\u0008\u0012\u0004\u0012\u00020\u00030\u0002H\n"
    }
    d2 = {
        "<anonymous>",
        "",
        "Lkotlinx/coroutines/flow/FlowCollector;",
        ""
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
    c = "fx.kotlin.coroutinesx.CoroutinesXKt$numbers$1"
    f = "CoroutinesX.kt"
    i = {
        0x0,
        0x0,
        0x1,
        0x1
    }
    l = {
        0x4b,
        0x4c
    }
    m = "invokeSuspend"
    n = {
        "$this$flow",
        "i",
        "$this$flow",
        "i"
    }
    nl = {
        0x4c,
        0x4a
    }
    s = {
        "L$0",
        "I$0",
        "L$0",
        "I$0"
    }
    v = 0x2
.end annotation


# instance fields
.field final synthetic $limit:I

.field I$0:I

.field private synthetic L$0:Ljava/lang/Object;

.field label:I


# direct methods
.method constructor <init>(ILkotlin/coroutines/Continuation;)V
    .registers 4
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(I",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;",
            ">;)V"
        }
    .end annotation

    iput p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->$limit:I

    const/4 v0, 0x2

    invoke-direct {p0, v0, p2}, Lkotlin/coroutines/jvm/internal/SuspendLambda;-><init>(ILkotlin/coroutines/Continuation;)V

    return-void
.end method


# virtual methods
.method public final create(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;
    .registers 5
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

    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;

    iget v1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->$limit:I

    invoke-direct {v0, v1, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;-><init>(ILkotlin/coroutines/Continuation;)V

    iput-object p1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->L$0:Ljava/lang/Object;

    check-cast v0, Lkotlin/coroutines/Continuation;

    return-object v0
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    check-cast p1, Lkotlinx/coroutines/flow/FlowCollector;

    check-cast p2, Lkotlin/coroutines/Continuation;

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->invoke(Lkotlinx/coroutines/flow/FlowCollector;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public final invoke(Lkotlinx/coroutines/flow/FlowCollector;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 5
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlinx/coroutines/flow/FlowCollector<",
            "-",
            "Ljava/lang/Integer;",
            ">;",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Lkotlin/Unit;",
            ">;)",
            "Ljava/lang/Object;"
        }
    .end annotation

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->create(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;

    move-result-object v0

    check-cast v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;

    sget-object v1, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    invoke-virtual {v0, v1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 9
    .param p1, "$result"    # Ljava/lang/Object;

    iget-object v0, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->L$0:Ljava/lang/Object;

    check-cast v0, Lkotlinx/coroutines/flow/FlowCollector;

    .local v0, "$this$flow":Lkotlinx/coroutines/flow/FlowCollector;
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v1

    .line 73
    iget v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->label:I

    packed-switch v2, :pswitch_data_0

    .end local p0    # "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;
    new-instance v1, Ljava/lang/IllegalStateException;

    const-string v2, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {v1, v2}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v1

    .restart local p0    # "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;
    :pswitch_0
    iget v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->I$0:I

    .local v2, "i":I
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v3, p0

    goto :goto_2

    .end local v2    # "i":I
    :pswitch_1
    iget v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->I$0:I

    .restart local v2    # "i":I
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v3, p0

    goto :goto_1

    .end local v2    # "i":I
    :pswitch_2
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    .line 74
    const/4 v2, 0x1

    .restart local v2    # "i":I
    iget v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->$limit:I

    if-gt v2, v3, :cond_3

    move-object v3, p0

    .line 75
    .end local p0    # "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;
    .local v3, "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;
    :goto_0
    invoke-static {v2}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object v4

    move-object v5, v3

    check-cast v5, Lkotlin/coroutines/Continuation;

    iput-object v0, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->L$0:Ljava/lang/Object;

    iput v2, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->I$0:I

    const/4 v6, 0x1

    iput v6, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->label:I

    invoke-interface {v0, v4, v5}, Lkotlinx/coroutines/flow/FlowCollector;->emit(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v4

    if-ne v4, v1, :cond_0

    .line 73
    return-object v1

    .line 76
    :cond_0
    :goto_1
    rem-int/lit8 v4, v2, 0x2

    if-nez v4, :cond_2

    move-object v4, v3

    check-cast v4, Lkotlin/coroutines/Continuation;

    iput-object v0, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->L$0:Ljava/lang/Object;

    iput v2, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->I$0:I

    const/4 v5, 0x2

    iput v5, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->label:I

    const-wide/16 v5, 0x1

    invoke-static {v5, v6, v4}, Lkotlinx/coroutines/DelayKt;->delay(JLkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v4

    if-ne v4, v1, :cond_1

    .line 73
    return-object v1

    .line 74
    :cond_1
    :goto_2
    nop

    :cond_2
    iget v4, v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;->$limit:I

    if-eq v2, v4, :cond_4

    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .end local v3    # "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;
    :cond_3
    move-object v3, p0

    .line 78
    .end local v2    # "i":I
    .restart local v3    # "this":Lfx/kotlin/coroutinesx/CoroutinesXKt$numbers$1;
    :cond_4
    sget-object v1, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object v1

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
