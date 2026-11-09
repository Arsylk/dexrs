.class public Lr8/Oid;
.super Ljava/lang/Object;

.field public final id:Ljava/lang/String;

.method public constructor <init>(Ljava/lang/String;)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lr8/Oid;->id:Ljava/lang/String;
    return-void
.end method

.method public branch(Ljava/lang/String;)Lr8/Oid;
    .registers 4
    new-instance v0, Lr8/Oid;
    iget-object v1, p0, Lr8/Oid;->id:Ljava/lang/String;
    invoke-virtual {v1, p1}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v1
    invoke-direct {v0, v1}, Lr8/Oid;-><init>(Ljava/lang/String;)V
    return-object v0
.end method
