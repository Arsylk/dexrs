.class public Lr8/SB;
.super Ljava/lang/Object;

.field public h:I

.method public constructor <init>(Ljava/lang/Object;)V
    .registers 3
    const/4 v0, 0x0
    if-eqz p1, :null
    invoke-virtual {p1}, Ljava/lang/Object;->hashCode()I
    move-result v0
    :null
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput v0, p0, Lr8/SB;->h:I
    return-void
.end method
