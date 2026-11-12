.class public Lt/P;
.super Lt/G;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lt/G;-><init>()V
    return-void
.end method

.method public m()Ljava/lang/String;
    .registers 2
    const-string v0, "P"
    return-object v0
.end method
