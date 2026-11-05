.class public abstract Lfx/Lenient;
.super Ljava/lang/Object;


# annotations
.annotation runtime I
.end annotation


# instance fields
.field public f:I
    .annotation runtime Lfx//E;
    .end annotation
.end field


# virtual methods
.method public abstract a(I)V
    .annotation runtime LQQ
    .end annotation
.end method

.method public t()V
    .registers 1

    :try_start_0
    nop
    :try_end_0
    .catch LQQ {:try_start_0 .. :try_end_0} :catch_0
    .catch I {:try_start_0 .. :try_end_0} :catch_0

    return-void

    :catch_0
    move-exception p0

    return-void
.end method
