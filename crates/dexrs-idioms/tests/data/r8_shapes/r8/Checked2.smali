.class public Lr8/Checked2;
.super Ljava/lang/Thread;

.method public constructor <init>(Ljava/lang/String;)V
    .registers 3
    invoke-static {p1}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;
    invoke-static {}, Lr8/Checked2;->group()Ljava/lang/ThreadGroup;
    move-result-object v0
    invoke-direct {p0, v0, p1}, Ljava/lang/Thread;-><init>(Ljava/lang/ThreadGroup;Ljava/lang/String;)V
    return-void
.end method

.method public static group()Ljava/lang/ThreadGroup;
    .registers 1
    const/4 v0, 0x0
    return-object v0
.end method
