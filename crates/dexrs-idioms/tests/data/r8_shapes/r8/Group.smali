.class public final synthetic Lr8/Group;
.super Ljava/lang/Object;

.implements Ljava/lang/Runnable;

.field public final synthetic a:I

.field public final synthetic b:Ljava/lang/Object;

.method public synthetic constructor <init>(Ljava/lang/Object;I)V
    .registers 3
    iput p2, p0, Lr8/Group;->a:I
    iput-object p1, p0, Lr8/Group;->b:Ljava/lang/Object;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public final run()V
    .registers 3
    iget v0, p0, Lr8/Group;->a:I
    iget-object v1, p0, Lr8/Group;->b:Ljava/lang/Object;
    if-nez v0, :other
    invoke-virtual {v1}, Ljava/lang/Object;->hashCode()I
    return-void
    :other
    invoke-virtual {v1}, Ljava/lang/Object;->toString()Ljava/lang/String;
    return-void
.end method
