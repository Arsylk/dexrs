# Overrides A.f from A's own package, and makes it public.
.class public Lt/p1/M;
.super Lt/p1/A;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lt/p1/A;-><init>()V
    return-void
.end method

.method public f()Ljava/lang/String;
    .registers 2
    const-string v0, "M"
    return-object v0
.end method
