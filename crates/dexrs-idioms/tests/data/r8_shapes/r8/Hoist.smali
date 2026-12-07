.class public final Lr8/Hoist;
.super Ljava/lang/Object;

.implements Ljava/lang/Runnable;

.field public final a:I

.field public final b:Ljava/lang/Object;

.method public constructor <init>(Ljava/lang/Object;I)V
    .registers 3
    iput p2, p0, Lr8/Hoist;->a:I
    packed-switch p2, :cases
    iput-object p1, p0, Lr8/Hoist;->b:Ljava/lang/Object;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
    :first
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lr8/Hoist;->b:Ljava/lang/Object;
    return-void
    :cases
    .packed-switch 0x0
        :first
        :first
    .end packed-switch
.end method

.method public final run()V
    .registers 2
    iget-object v0, p0, Lr8/Hoist;->b:Ljava/lang/Object;
    invoke-virtual {v0}, Ljava/lang/Object;->hashCode()I
    return-void
.end method
