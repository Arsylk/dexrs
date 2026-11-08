.class public Lr8/Deleg;
.super Ljava/lang/Object;

.field public f:I

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const/4 v0, 0x0
    iput v0, p0, Lr8/Deleg;->f:I
    return-void
.end method

.method public constructor <init>(I)V
    .registers 2
    iput p1, p0, Lr8/Deleg;->f:I
    invoke-direct {p0}, Lr8/Deleg;-><init>()V
    return-void
.end method
