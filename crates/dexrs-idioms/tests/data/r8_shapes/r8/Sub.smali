.class public Lr8/Sub;
.super Lr8/Base;

.field public f:I

.field public static seen:I

.method public constructor <init>(I)V
    .registers 2
    iput p1, p0, Lr8/Sub;->f:I
    invoke-direct {p0}, Lr8/Base;-><init>()V
    return-void
.end method

.method public init()V
    .registers 2
    iget v0, p0, Lr8/Sub;->f:I
    sput v0, Lr8/Sub;->seen:I
    return-void
.end method
