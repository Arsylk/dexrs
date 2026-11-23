.class final Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;
.super Lkotlin/coroutines/jvm/internal/SuspendLambda;
.source "CoroutinesX.kt"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/coroutinesx/CoroutinesXKt;->launches(Ljava/util/List;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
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
        "Ljava/lang/Integer;",
        ">;",
        "Ljava/lang/Object;",
        ">;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\n\n\u0000\n\u0002\u0010\u0008\n\u0002\u0018\u0002\u0010\u0000\u001a\u00020\u0001*\u00020\u0002H\n"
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
    c = "fx.kotlin.coroutinesx.CoroutinesXKt$launches$2"
    f = "CoroutinesX.kt"
    i = {
        0x0,
        0x0,
        0x0,
        0x1,
        0x1,
        0x1
    }
    l = {
        0x35,
        0x36
    }
    m = "invokeSuspend"
    n = {
        "$this$coroutineScope",
        "a",
        "b",
        "$this$coroutineScope",
        "a",
        "b"
    }
    nl = {
        0x36,
        0x37
    }
    s = {
        "L$0",
        "L$1",
        "L$2",
        "L$0",
        "L$1",
        "L$2"
    }
    v = 0x2
.end annotation


# instance fields
.field final synthetic $log:Ljava/util/List;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation
.end field

.field private synthetic L$0:Ljava/lang/Object;

.field L$1:Ljava/lang/Object;

.field L$2:Ljava/lang/Object;

.field label:I


# direct methods
.method constructor <init>(Ljava/util/List;Lkotlin/coroutines/Continuation;)V
    .registers 4
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;",
            ">;)V"
        }
    .end annotation

    iput-object p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->$log:Ljava/util/List;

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

    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;

    iget-object v1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->$log:Ljava/util/List;

    invoke-direct {v0, v1, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;-><init>(Ljava/util/List;Lkotlin/coroutines/Continuation;)V

    iput-object p1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->L$0:Ljava/lang/Object;

    check-cast v0, Lkotlin/coroutines/Continuation;

    return-object v0
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    check-cast p1, Lkotlinx/coroutines/CoroutineScope;

    check-cast p2, Lkotlin/coroutines/Continuation;

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->invoke(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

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
            "Ljava/lang/Integer;",
            ">;)",
            "Ljava/lang/Object;"
        }
    .end annotation

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->create(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;

    move-result-object v0

    check-cast v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;

    sget-object v1, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    invoke-virtual {v0, v1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 11
    .param p1, "$result"    # Ljava/lang/Object;

    iget-object v0, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->L$0:Ljava/lang/Object;

    move-object v1, v0

    check-cast v1, Lkotlinx/coroutines/CoroutineScope;

    .local v1, "$this$coroutineScope":Lkotlinx/coroutines/CoroutineScope;
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v0

    .line 43
    iget v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->label:I

    packed-switch v2, :pswitch_data_0

    new-instance v0, Ljava/lang/IllegalStateException;

    const-string v2, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {v0, v2}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v0

    :pswitch_0
    iget-object v0, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->L$2:Ljava/lang/Object;

    check-cast v0, Lkotlinx/coroutines/Job;

    .local v0, "b":Lkotlinx/coroutines/Job;
    iget-object v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->L$1:Ljava/lang/Object;

    check-cast v2, Lkotlinx/coroutines/Job;

    .local v2, "a":Lkotlinx/coroutines/Job;
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto/16 :goto_1

    .end local v0    # "b":Lkotlinx/coroutines/Job;
    .end local v2    # "a":Lkotlinx/coroutines/Job;
    :pswitch_1
    iget-object v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->L$2:Ljava/lang/Object;

    check-cast v2, Lkotlinx/coroutines/Job;

    .local v2, "b":Lkotlinx/coroutines/Job;
    iget-object v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->L$1:Ljava/lang/Object;

    check-cast v3, Lkotlinx/coroutines/Job;

    .local v3, "a":Lkotlinx/coroutines/Job;
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto :goto_0

    .end local v2    # "b":Lkotlinx/coroutines/Job;
    .end local v3    # "a":Lkotlinx/coroutines/Job;
    :pswitch_2
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    .line 44
    new-instance v2, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2$a$1;

    iget-object v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->$log:Ljava/util/List;

    const/4 v7, 0x0

    invoke-direct {v2, v3, v7}, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2$a$1;-><init>(Ljava/util/List;Lkotlin/coroutines/Continuation;)V

    move-object v4, v2

    check-cast v4, Lkotlin/jvm/functions/Function2;

    const/4 v5, 0x3

    const/4 v6, 0x0

    const/4 v2, 0x0

    const/4 v3, 0x0

    invoke-static/range {v1 .. v6}, Lkotlinx/coroutines/BuildersKt;->launch$default(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/CoroutineContext;Lkotlinx/coroutines/CoroutineStart;Lkotlin/jvm/functions/Function2;ILjava/lang/Object;)Lkotlinx/coroutines/Job;

    move-result-object v8

    .line 48
    .local v8, "a":Lkotlinx/coroutines/Job;
    new-instance v2, Lkotlinx/coroutines/CoroutineName;

    const-string v3, "b"

    invoke-direct {v2, v3}, Lkotlinx/coroutines/CoroutineName;-><init>(Ljava/lang/String;)V

    check-cast v2, Lkotlin/coroutines/CoroutineContext;

    new-instance v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2$b$1;

    iget-object v4, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->$log:Ljava/util/List;

    invoke-direct {v3, v4, v7}, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2$b$1;-><init>(Ljava/util/List;Lkotlin/coroutines/Continuation;)V

    move-object v4, v3

    check-cast v4, Lkotlin/jvm/functions/Function2;

    const/4 v5, 0x2

    const/4 v3, 0x0

    invoke-static/range {v1 .. v6}, Lkotlinx/coroutines/BuildersKt;->launch$default(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/CoroutineContext;Lkotlinx/coroutines/CoroutineStart;Lkotlin/jvm/functions/Function2;ILjava/lang/Object;)Lkotlinx/coroutines/Job;

    move-result-object v2

    .line 53
    .restart local v2    # "b":Lkotlinx/coroutines/Job;
    move-object v3, p0

    check-cast v3, Lkotlin/coroutines/Continuation;

    invoke-static {v1}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v4

    iput-object v4, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->L$0:Ljava/lang/Object;

    invoke-static {v8}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v4

    iput-object v4, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->L$1:Ljava/lang/Object;

    iput-object v2, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->L$2:Ljava/lang/Object;

    const/4 v4, 0x1

    iput v4, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->label:I

    invoke-interface {v8, v3}, Lkotlinx/coroutines/Job;->join(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v3

    if-ne v3, v0, :cond_0

    .line 43
    return-object v0

    .line 53
    :cond_0
    move-object v3, v8

    .line 54
    .end local v8    # "a":Lkotlinx/coroutines/Job;
    .restart local v3    # "a":Lkotlinx/coroutines/Job;
    :goto_0
    move-object v4, p0

    check-cast v4, Lkotlin/coroutines/Continuation;

    invoke-static {v1}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v5

    iput-object v5, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->L$0:Ljava/lang/Object;

    invoke-static {v3}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v5

    iput-object v5, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->L$1:Ljava/lang/Object;

    invoke-static {v2}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v5

    iput-object v5, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->L$2:Ljava/lang/Object;

    const/4 v5, 0x2

    iput v5, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->label:I

    invoke-interface {v2, v4}, Lkotlinx/coroutines/Job;->join(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v4

    if-ne v4, v0, :cond_1

    .line 43
    return-object v0

    .line 54
    :cond_1
    move-object v0, v2

    move-object v2, v3

    .line 55
    .end local v3    # "a":Lkotlinx/coroutines/Job;
    .restart local v0    # "b":Lkotlinx/coroutines/Job;
    .local v2, "a":Lkotlinx/coroutines/Job;
    :goto_1
    iget-object v3, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->$log:Ljava/util/List;

    invoke-interface {v3}, Ljava/util/List;->size()I

    move-result v3

    invoke-static {v3}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object v3

    return-object v3

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
