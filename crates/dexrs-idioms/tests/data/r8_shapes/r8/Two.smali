.class public Lr8/Two;
.super Ljava/lang/Thread;

.method public static log(Ljava/lang/Object;)V
    .registers 1
    return-void
.end method

.method public constructor <init>(Ljava/lang/String;)V
    .registers 4
    invoke-static {}, Lr8/Checked2;->group()Ljava/lang/ThreadGroup;
    move-result-object v0
    invoke-static {v0}, Lr8/Two;->log(Ljava/lang/Object;)V
    invoke-virtual {p1}, Ljava/lang/String;->trim()Ljava/lang/String;
    move-result-object v1
    invoke-static {v1}, Lr8/Two;->log(Ljava/lang/Object;)V
    invoke-direct {p0, v0, v1}, Ljava/lang/Thread;-><init>(Ljava/lang/ThreadGroup;Ljava/lang/String;)V
    return-void
.end method
