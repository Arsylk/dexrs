.class public final Lfx/kotlin/coroutines/Fetcher;
.super Ljava/lang/Object;
.source "SourceFile"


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

    .line 68
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/coroutines/Fetcher;->base:I

    return-void
.end method


# virtual methods
.method public final both(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 7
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

    and-int v3, v1, v2

    if-eqz v3, :cond_0

    sub-int/2addr v1, v2

    iput v1, v0, Lfx/kotlin/coroutines/Fetcher$both$1;->label:I

    goto :goto_0

    :cond_0
    new-instance v0, Lfx/kotlin/coroutines/Fetcher$both$1;

    invoke-direct {v0, p0, p1}, Lfx/kotlin/coroutines/Fetcher$both$1;-><init>(Lfx/kotlin/coroutines/Fetcher;Lkotlin/coroutines/Continuation;)V

    :goto_0
    iget-object p1, v0, Lfx/kotlin/coroutines/Fetcher$both$1;->result:Ljava/lang/Object;

    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v1

    .line 71
    iget v2, v0, Lfx/kotlin/coroutines/Fetcher$both$1;->label:I

    const/4 v3, 0x2

    const/4 v4, 0x1

    if-eqz v2, :cond_3

    if-eq v2, v4, :cond_2

    if-ne v2, v3, :cond_1

    iget p0, v0, Lfx/kotlin/coroutines/Fetcher$both$1;->I$0:I

    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto :goto_2

    :cond_1
    new-instance p0, Ljava/lang/IllegalStateException;

    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw p0

    :cond_2
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto :goto_1

    :cond_3
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    iput v4, v0, Lfx/kotlin/coroutines/Fetcher$both$1;->label:I

    invoke-virtual {p0, v4, v0}, Lfx/kotlin/coroutines/Fetcher;->plusFetched(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p1

    if-eq p1, v1, :cond_4

    :goto_1
    check-cast p1, Ljava/lang/Number;

    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    move-result p0

    iput p0, v0, Lfx/kotlin/coroutines/Fetcher$both$1;->I$0:I

    iput v3, v0, Lfx/kotlin/coroutines/Fetcher$both$1;->label:I

    invoke-static {v0}, Lfx/kotlin/coroutines/CoroutinesKt;->intrinsic(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p1

    if-ne p1, v1, :cond_5

    :cond_4
    return-object v1

    :cond_5
    :goto_2
    check-cast p1, Ljava/lang/Number;

    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    move-result p1

    add-int/2addr p1, p0

    invoke-static {p1}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0
.end method

.method public final fetch(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 6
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

    and-int v3, v1, v2

    if-eqz v3, :cond_0

    sub-int/2addr v1, v2

    iput v1, v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;->label:I

    goto :goto_0

    :cond_0
    new-instance v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;

    invoke-direct {v0, p0, p1}, Lfx/kotlin/coroutines/Fetcher$fetch$1;-><init>(Lfx/kotlin/coroutines/Fetcher;Lkotlin/coroutines/Continuation;)V

    :goto_0
    iget-object p1, v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;->result:Ljava/lang/Object;

    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v1

    .line 69
    iget v2, v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;->label:I

    const/4 v3, 0x1

    if-eqz v2, :cond_2

    if-ne v2, v3, :cond_1

    iget p0, v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;->I$0:I

    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto :goto_1

    :cond_1
    new-instance p0, Ljava/lang/IllegalStateException;

    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw p0

    :cond_2
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    iget p0, p0, Lfx/kotlin/coroutines/Fetcher;->base:I

    iput p0, v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;->I$0:I

    iput v3, v0, Lfx/kotlin/coroutines/Fetcher$fetch$1;->label:I

    invoke-static {v0}, Lfx/kotlin/coroutines/CoroutinesKt;->await(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p1

    if-ne p1, v1, :cond_3

    return-object v1

    :cond_3
    :goto_1
    check-cast p1, Ljava/lang/Number;

    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    move-result p1

    add-int/2addr p1, p0

    invoke-static {p1}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0
.end method

.method public final getBase()I
    .registers 1

    .line 68
    iget p0, p0, Lfx/kotlin/coroutines/Fetcher;->base:I

    return p0
.end method

.method public final plusFetched(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 7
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

    and-int v3, v1, v2

    if-eqz v3, :cond_0

    sub-int/2addr v1, v2

    iput v1, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->label:I

    goto :goto_0

    :cond_0
    new-instance v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;

    invoke-direct {v0, p0, p2}, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;-><init>(Lfx/kotlin/coroutines/Fetcher;Lkotlin/coroutines/Continuation;)V

    :goto_0
    iget-object p2, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->result:Ljava/lang/Object;

    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v1

    .line 70
    iget v2, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->label:I

    const/4 v3, 0x1

    if-eqz v2, :cond_2

    if-ne v2, v3, :cond_1

    iget p1, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->I$1:I

    invoke-static {p2}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto :goto_1

    :cond_1
    new-instance p0, Ljava/lang/IllegalStateException;

    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw p0

    :cond_2
    invoke-static {p2}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    iput p1, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->I$0:I

    iput p1, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->I$1:I

    iput v3, v0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->label:I

    invoke-virtual {p0, v0}, Lfx/kotlin/coroutines/Fetcher;->fetch(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p2

    if-ne p2, v1, :cond_3

    return-object v1

    :cond_3
    :goto_1
    check-cast p2, Ljava/lang/Number;

    invoke-virtual {p2}, Ljava/lang/Number;->intValue()I

    move-result p0

    add-int/2addr p0, p1

    invoke-static {p0}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0
.end method
