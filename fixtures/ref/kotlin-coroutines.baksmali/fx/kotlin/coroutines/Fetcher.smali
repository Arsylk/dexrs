.class public final Lfx/kotlin/coroutines/Fetcher;
.super Ljava/lang/Object;
.source "Coroutines.kt"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0012\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\t\u0018\u00002\u00020\u0001B\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005J\u000e\u0010\u0008\u001a\u00020\u0003H\u0086@\u00a2\u0006\u0002\u0010\tJ\u0012\u0010\n\u001a\u00020\u0003*\u00020\u0003H\u0086@\u00a2\u0006\u0002\u0010\u000bJ\u000e\u0010\u000c\u001a\u00020\u0003H\u0086@\u00a2\u0006\u0002\u0010\tR\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007"
    }
    d2 = {
        "Lfx/kotlin/coroutines/Fetcher;",
        "",
        "base",
        "",
        "<init>",
        "(I)V",
        "getBase",
        "()I",
        "fetch",
        "(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        "plusFetched",
        "(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        "both"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# instance fields
.field private final base:I


# direct methods
.method public constructor <init>(I)V
    .registers 2
    .param p1, "base"    # I

    .line 68
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/coroutines/Fetcher;->base:I

    return-void
.end method


# virtual methods
.method public final both(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 7
    .param p1, "$completion"    # Lkotlin/coroutines/Continuation;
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

    instance-of v0, p1, Lfx/kotlin/coroutines/Fetcher$both$1;

    if-eqz v0, :cond_0

    move-object v0, p1

    check-cast v0, Lfx/kotlin/coroutines/Fetcher$both$1;

    iget v1, v0, Lfx/kotlin/coroutines/Fetcher$both$1;->label:I

    const/high16 v2, -0x80000000

    and-int/2addr v1, v2

    if-eqz v1, :cond_0

    iget v1, v0, Lfx/kotlin/coroutines/Fetcher$both$1;->label:I

    sub-int/2addr v1, v2

    iput v1, v0, Lfx/kotlin/coroutines/Fetcher$both$1;->label:I

    goto :goto_0

    :cond_0
    new-instance v0, Lfx/kotlin/coroutines/Fetcher$both$1;

    invoke-direct {v0, p0, p1}, Lfx/kotlin/coroutines/Fetcher$both$1;-><init>(Lfx/kotlin/coroutines/Fetcher;Lkotlin/coroutines/Continuation;)V

    .local v0, "$continuation":Lkotlin/coroutines/Continuation;
    :goto_0
    iget-object v1, v0, Lfx/kotlin/coroutines/Fetcher$both$1;->result:Ljava/lang/Object;

    .local v1, "$result":Ljava/lang/Object;
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v2

    .line 71
    iget v3, v0, Lfx/kotlin/coroutines/Fetcher$both$1;->label:I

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
    iget v2, v0, Lfx/kotlin/coroutines/Fetcher$both$1;->I$0:I

    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v4, v1

    goto :goto_2

    :pswitch_1
    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v3, v1

    goto :goto_1

    :pswitch_2
    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    const/4 v3, 0x1

    iput v3, v0, Lfx/kotlin/coroutines/Fetcher$both$1;->label:I

    invoke-virtual {p0, v3, v0}, Lfx/kotlin/coroutines/Fetcher;->plusFetched(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v3

    if-ne v3, v2, :cond_1

    return-object v2

    :cond_1
    :goto_1
    check-cast v3, Ljava/lang/Number;

    invoke-virtual {v3}, Ljava/lang/Number;->intValue()I

    move-result v3

    iput v3, v0, Lfx/kotlin/coroutines/Fetcher$both$1;->I$0:I

    const/4 v4, 0x2

    iput v4, v0, Lfx/kotlin/coroutines/Fetcher$both$1;->label:I

    invoke-static {v0}, Lfx/kotlin/coroutines/CoroutinesKt;->intrinsic(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v4

    if-ne v4, v2, :cond_2

    return-object v2

    :cond_2
    move v2, v3

    :goto_2
    check-cast v4, Ljava/lang/Number;

    invoke-virtual {v4}, Ljava/lang/Number;->intValue()I

    move-result v3

    add-int/2addr v2, v3

    invoke-static {v2}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object v2

    return-object v2

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public final fetch(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 7
    .param p1, "$completion"    # Lkotlin/coroutines/Continuation;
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

    instance-of v0, p1, Lfx/kotlin/coroutines/Fetcher$fetch$1;

    if-eqz v0, :cond_0

    move-object v0, p1

    check-cast v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;

    iget v1, v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;->label:I

    const/high16 v2, -0x80000000

    and-int/2addr v1, v2

    if-eqz v1, :cond_0

    iget v1, v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;->label:I

    sub-int/2addr v1, v2

    iput v1, v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;->label:I

    goto :goto_0

    :cond_0
    new-instance v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;

    invoke-direct {v0, p0, p1}, Lfx/kotlin/coroutines/Fetcher$fetch$1;-><init>(Lfx/kotlin/coroutines/Fetcher;Lkotlin/coroutines/Continuation;)V

    .local v0, "$continuation":Lkotlin/coroutines/Continuation;
    :goto_0
    iget-object v1, v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;->result:Ljava/lang/Object;

    .local v1, "$result":Ljava/lang/Object;
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v2

    .line 69
    iget v3, v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;->label:I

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
    iget v2, v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;->I$0:I

    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v4, v1

    goto :goto_1

    :pswitch_1
    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    iget v3, p0, Lfx/kotlin/coroutines/Fetcher;->base:I

    iput v3, v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;->I$0:I

    const/4 v4, 0x1

    iput v4, v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;->label:I

    invoke-static {v0}, Lfx/kotlin/coroutines/CoroutinesKt;->await(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v4

    if-ne v4, v2, :cond_1

    return-object v2

    :cond_1
    move v2, v3

    :goto_1
    check-cast v4, Ljava/lang/Number;

    invoke-virtual {v4}, Ljava/lang/Number;->intValue()I

    move-result v3

    add-int/2addr v2, v3

    invoke-static {v2}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object v2

    return-object v2

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public final getBase()I
    .registers 2

    .line 68
    iget v0, p0, Lfx/kotlin/coroutines/Fetcher;->base:I

    return v0
.end method

.method public final plusFetched(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 7
    .param p1, "$this$plusFetched"    # I
    .param p2, "$completion"    # Lkotlin/coroutines/Continuation;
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

    instance-of v0, p2, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;

    if-eqz v0, :cond_0

    move-object v0, p2

    check-cast v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;

    iget v1, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->label:I

    const/high16 v2, -0x80000000

    and-int/2addr v1, v2

    if-eqz v1, :cond_0

    iget v1, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->label:I

    sub-int/2addr v1, v2

    iput v1, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->label:I

    goto :goto_0

    :cond_0
    new-instance v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;

    invoke-direct {v0, p0, p2}, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;-><init>(Lfx/kotlin/coroutines/Fetcher;Lkotlin/coroutines/Continuation;)V

    .local v0, "$continuation":Lkotlin/coroutines/Continuation;
    :goto_0
    iget-object v1, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->result:Ljava/lang/Object;

    .local v1, "$result":Ljava/lang/Object;
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v2

    .line 70
    iget v3, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->label:I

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
    iget v2, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->I$1:I

    iget p1, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->I$0:I

    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move v3, v2

    move v2, p1

    move p1, v3

    move-object v3, v1

    goto :goto_1

    :pswitch_1
    invoke-static {v1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    iput p1, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->I$0:I

    iput p1, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->I$1:I

    const/4 v3, 0x1

    iput v3, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->label:I

    invoke-virtual {p0, v0}, Lfx/kotlin/coroutines/Fetcher;->fetch(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v3

    if-ne v3, v2, :cond_1

    return-object v2

    :cond_1
    move v2, p1

    .end local p1    # "$this$plusFetched":I
    .local v2, "$this$plusFetched":I
    :goto_1
    check-cast v3, Ljava/lang/Number;

    invoke-virtual {v3}, Ljava/lang/Number;->intValue()I

    move-result v3

    add-int/2addr p1, v3

    invoke-static {p1}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object p1

    return-object p1

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
