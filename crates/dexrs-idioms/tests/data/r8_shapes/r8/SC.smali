.class public Lr8/SC;
.super Lr8/SB;

.field public final f:Ljava/lang/String;

.method public constructor <init>(Ljava/lang/String;Ljava/lang/Object;)V
    .registers 3
    iput-object p1, p0, Lr8/SC;->f:Ljava/lang/String;
    invoke-direct {p0, p2}, Lr8/SB;-><init>(Ljava/lang/Object;)V
    return-void
.end method

.method public toString()Ljava/lang/String;
    .registers 2
    iget-object v0, p0, Lr8/SC;->f:Ljava/lang/String;
    return-object v0
.end method
