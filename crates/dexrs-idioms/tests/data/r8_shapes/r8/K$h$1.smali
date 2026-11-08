.class final Lr8/K$h$1;
.super Lr8/Lam;


.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lr8/K;->h(Ljava/lang/String;)Lr8/Lam;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = null
.end annotation

.field final synthetic $s:Ljava/lang/String;

.method constructor <init>(Ljava/lang/String;)V
    .registers 3
    iput-object p1, p0, Lr8/K$h$1;->$s:Ljava/lang/String;
    const/4 v0, 0x1
    invoke-direct {p0, v0}, Lr8/Lam;-><init>(I)V
    return-void
.end method

.method public final call()Ljava/lang/Object;
    .registers 2
    iget-object v0, p0, Lr8/K$h$1;->$s:Ljava/lang/String;
    return-object v0
.end method

.method public final copy()Lr8/Lam;
    .registers 3
    new-instance v0, Lr8/K$h$1;
    iget-object v1, p0, Lr8/K$h$1;->$s:Ljava/lang/String;
    invoke-direct {v0, v1}, Lr8/K$h$1;-><init>(Ljava/lang/String;)V
    return-object v0
.end method
