.class public Lr8/MgBase;
.super Ljava/lang/Object;

# Its constructor computes, so no call may move before code with an effect.

.field public final s:Ljava/lang/String;
.field public final n:I

.method public constructor <init>(Ljava/lang/String;I)V
    .registers 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    invoke-virtual {p1}, Ljava/lang/String;->trim()Ljava/lang/String;
    move-result-object v0
    iput-object v0, p0, Lr8/MgBase;->s:Ljava/lang/String;
    iput p2, p0, Lr8/MgBase;->n:I
    return-void
.end method
