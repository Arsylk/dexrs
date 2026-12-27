.class public final Lr8/BOver;
.super Lr8/BStub;

.field final a:Ljava/lang/Object;

.method public constructor <init>(Ljava/lang/Object;)V
    .registers 2
    iput-object p1, p0, Lr8/BOver;->a:Ljava/lang/Object;
    invoke-direct {p0}, Lr8/BStub;-><init>()V
    return-void
.end method

.method public toString()Ljava/lang/String;
    .registers 2
    iget-object v0, p0, Lr8/BOver;->a:Ljava/lang/Object;
    invoke-virtual {v0}, Ljava/lang/Object;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public attachInterface(Landroid/os/IInterface;Ljava/lang/String;)V
    .registers 4
    iget-object v0, p0, Lr8/BOver;->a:Ljava/lang/Object;
    invoke-virtual {v0}, Ljava/lang/Object;->hashCode()I
    return-void
.end method
