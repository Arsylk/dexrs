.class final Lr8/K$f$1;
.super Lr8/Lam;
.implements Lr8/Fn1;

.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lr8/K;->f(Ljava/lang/String;)Lr8/Fn1;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = null
.end annotation

.field final synthetic $s:Ljava/lang/String;

.method constructor <init>(Ljava/lang/String;)V
    .registers 3
    iput-object p1, p0, Lr8/K$f$1;->$s:Ljava/lang/String;
    const/4 v0, 0x1
    invoke-direct {p0, v0}, Lr8/Lam;-><init>(I)V
    return-void
.end method

.method public final call()Ljava/lang/Object;
    .registers 2
    iget-object v0, p0, Lr8/K$f$1;->$s:Ljava/lang/String;
    return-object v0
.end method

.method public final invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3
    iget-object v0, p0, Lr8/K$f$1;->$s:Ljava/lang/String;
    return-object v0
.end method
