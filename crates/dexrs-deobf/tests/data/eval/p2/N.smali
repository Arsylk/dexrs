# Overrides M.f, which is public: transitively an override of A.f from another package.
.class public Lt/p2/N;
.super Lt/p1/M;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lt/p1/M;-><init>()V
    return-void
.end method

.method public f()Ljava/lang/String;
    .registers 2
    const-string v0, "N"
    return-object v0
.end method
