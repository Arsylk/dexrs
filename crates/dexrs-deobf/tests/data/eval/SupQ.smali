.class public Lt/Q;
.super Lt/P;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lt/P;-><init>()V
    return-void
.end method

.method public callSuper()Ljava/lang/String;
    .registers 2
    invoke-super {p0}, Lt/G;->m()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static make()Ljava/lang/String;
    .registers 2
    new-instance v0, Lt/Q;
    invoke-direct {v0}, Lt/Q;-><init>()V
    invoke-virtual {v0}, Lt/Q;->callSuper()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
