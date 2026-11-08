.class public Lr8/W1;
.super Ljava/lang/Thread;

.method public constructor <init>(Ljava/lang/String;)V
    .registers 2
    invoke-virtual {p1}, Ljava/lang/String;->trim()Ljava/lang/String;
    invoke-direct {p0, p1}, Ljava/lang/Thread;-><init>(Ljava/lang/String;)V
    return-void
.end method
