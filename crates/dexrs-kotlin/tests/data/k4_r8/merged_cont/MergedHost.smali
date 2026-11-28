.class public final Lfx/r8test/MergedHost;
.super Ljava/lang/Object;

.method public static f1(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 3
    new-instance v0, Lfx/r8test/MergedCont;
    const/4 v1, 0x0
    invoke-direct {v0, p0, v1}, Lfx/r8test/MergedCont;-><init>(Lkotlin/coroutines/Continuation;B)V
    return-object v0
.end method

.method public static f2(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 3
    new-instance v0, Lfx/r8test/MergedCont;
    const/4 v1, 0x1
    invoke-direct {v0, p0, v1}, Lfx/r8test/MergedCont;-><init>(Lkotlin/coroutines/Continuation;B)V
    return-object v0
.end method

.method public static badCreate(Lkotlin/coroutines/Continuation;B)Ljava/lang/Object;
    .registers 3
    new-instance v0, Lfx/r8test/NonConstMergedCont;
    invoke-direct {v0, p0, p1}, Lfx/r8test/NonConstMergedCont;-><init>(Lkotlin/coroutines/Continuation;B)V
    return-object v0
.end method
