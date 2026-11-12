# A public f in another package than A's: it does not override A.f.
.class public Lt/p2/C;
.super Lt/p1/A;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lt/p1/A;-><init>()V
    return-void
.end method

.method public f()Ljava/lang/String;
    .registers 2
    const-string v0, "C"
    return-object v0
.end method
