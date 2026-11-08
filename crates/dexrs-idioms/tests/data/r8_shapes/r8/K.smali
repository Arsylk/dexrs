.class public final Lr8/K;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static f(Ljava/lang/String;)Lr8/Fn1;
    .registers 2
    new-instance v0, Lr8/K$f$1;
    invoke-direct {v0, p0}, Lr8/K$f$1;-><init>(Ljava/lang/String;)V
    return-object v0
.end method

.method public static g(Ljava/lang/String;)Lr8/Lam;
    .registers 2
    new-instance v0, Lr8/K$g$1;
    invoke-direct {v0, p0}, Lr8/K$g$1;-><init>(Ljava/lang/String;)V
    return-object v0
.end method

.method public static h(Ljava/lang/String;)Lr8/Lam;
    .registers 2
    new-instance v0, Lr8/K$h$1;
    invoke-direct {v0, p0}, Lr8/K$h$1;-><init>(Ljava/lang/String;)V
    return-object v0
.end method

.method public static group(Ljava/lang/Object;)Ljava/lang/Runnable;
    .registers 3
    new-instance v0, Lr8/Group;
    const/4 v1, 0x1
    invoke-direct {v0, p0, v1}, Lr8/Group;-><init>(Ljava/lang/Object;I)V
    return-object v0
.end method
