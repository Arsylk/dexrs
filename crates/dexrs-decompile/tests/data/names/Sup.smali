.class public Ln/Sup;
.super Ljava/lang/Thread;

.method public constructor <init>()V
    .registers 2
    new-instance v0, Ln/Sup$1;
    invoke-direct {v0}, Ln/Sup$1;-><init>()V
    invoke-direct {p0, v0}, Ljava/lang/Thread;-><init>(Ljava/lang/Runnable;)V
    return-void
.end method
