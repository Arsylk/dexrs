.class public Lr8/ReadsField;
.super Lr8/IntBase;

.field public f:I

.method public constructor <init>(I)V
    .registers 3
    iput p1, p0, Lr8/ReadsField;->f:I
    iget v0, p0, Lr8/ReadsField;->f:I
    invoke-direct {p0, v0}, Lr8/IntBase;-><init>(I)V
    return-void
.end method
