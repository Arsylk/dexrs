.class public final Lf/StrFin;
.super Ljava/lang/Object;

.field final z:Ljava/lang/String;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const-string v0, "Z"
    iput-object v0, p0, Lf/StrFin;->z:Ljava/lang/String;
    return-void
.end method

.method protected finalize()V
    .registers 1
    return-void
.end method
