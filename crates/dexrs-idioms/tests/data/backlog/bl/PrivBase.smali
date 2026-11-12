.class public Lbl/PrivBase;
.super Ljava/lang/Object;

.field public n:I

.method private constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public constructor <init>(I)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p1, p0, Lbl/PrivBase;->n:I
    return-void
.end method

.method public static make()Lbl/PrivBase;
    .registers 1
    new-instance v0, Lbl/PrivBase;
    invoke-direct {v0}, Lbl/PrivBase;-><init>()V
    return-object v0
.end method
