.class public abstract Lfx/`a b`/`C d`;
.super Ljava/lang/Object;


# annotations
.annotation runtime Lfx/`A n`;
.end annotation


# instance fields
.field public `f g`:Lfx/`a b`/`C d`;


# virtual methods
.method public abstract `m n`(Lfx/`a b`/`E x`;)Lfx/`a b`/`C d`;
.end method

.method public t()V
    .registers 1

    :try_start_0
    nop
    :try_end_0
    .catch Lfx/`a b`/`E x`; {:try_start_0 .. :try_end_0} :catch_0

    return-void

    :catch_0
    move-exception p0

    return-void
.end method
