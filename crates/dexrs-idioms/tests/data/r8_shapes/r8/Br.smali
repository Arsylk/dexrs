.class public Lr8/Br;
.super Ljava/lang/Thread;

.method public static log()V
    .registers 0
    return-void
.end method

.method public constructor <init>(Ljava/lang/String;)V
    .registers 3
    if-nez p1, :nonnull
    invoke-static {}, Lr8/Br;->log()V
    const-string v0, "none"
    goto :call
    :nonnull
    invoke-virtual {p1}, Ljava/lang/String;->trim()Ljava/lang/String;
    move-result-object v0
    :call
    invoke-direct {p0, v0}, Ljava/lang/Thread;-><init>(Ljava/lang/String;)V
    return-void
.end method
