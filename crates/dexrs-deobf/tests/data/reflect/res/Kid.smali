# A subclass with a covariant override (and javac's synthetic bridge) and an interface.
.class public Lr/Kid;
.super Lr/Base;
.implements Lr/Iface;

.field public kid:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lr/Base;-><init>()V
    return-void
.end method

.method public n(I)Ljava/lang/String;
    .registers 2
    const-string v0, "k"
    return-object v0
.end method

.method public bridge synthetic n(I)Ljava/lang/Object;
    .registers 2
    invoke-virtual {p0, p1}, Lr/Kid;->n(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public im()V
    .registers 1
    return-void
.end method
