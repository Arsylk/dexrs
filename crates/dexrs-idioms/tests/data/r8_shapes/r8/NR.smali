.class public abstract Lr8/NR;
.super Ljava/lang/Object;
.implements Ljava/lang/Runnable;

# OkHttp's NamedRunnable (hink m7.b): a varargs constructor formatting its name.

.field public final c:Ljava/lang/String;

.method public varargs constructor <init>(Ljava/lang/String;[Ljava/lang/Object;)V
    .registers 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    invoke-static {p1, p2}, Ljava/lang/String;->format(Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;
    move-result-object p1
    iput-object p1, p0, Lr8/NR;->c:Ljava/lang/String;
    return-void
.end method

.method public abstract a()V
.end method

.method public final run()V
    .registers 1
    invoke-virtual {p0}, Lr8/NR;->a()V
    return-void
.end method
