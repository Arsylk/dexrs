.class public abstract Lkotlin/coroutines/jvm/internal/ContinuationImpl;
.super Ljava/lang/Object;
.implements Lkotlin/coroutines/Continuation;

.field private final completion:Lkotlin/coroutines/Continuation;

.method public constructor <init>(Lkotlin/coroutines/Continuation;)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lkotlin/coroutines/jvm/internal/ContinuationImpl;->completion:Lkotlin/coroutines/Continuation;
    return-void
.end method

.method public getContext()Ljava/lang/Object;
    .registers 2
    const/4 v0, 0x0
    return-object v0
.end method

.method public resumeWith(Ljava/lang/Object;)V
    .registers 2
    return-void
.end method

.method protected abstract invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
.end method
