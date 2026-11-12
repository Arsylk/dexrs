# A superclass constructor that uses this only for its own field (DEOBF 4.7: benign).
.class public Lf/Base2;
.super Ljava/lang/Object;

.field b:I

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const/4 v0, 1
    iput v0, p0, Lf/Base2;->b:I
    return-void
.end method
