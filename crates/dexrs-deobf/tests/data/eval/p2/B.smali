# A private f: a direct method, never selected by a virtual call.
.class public Lt/p2/B;
.super Lt/p1/A;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lt/p1/A;-><init>()V
    return-void
.end method

.method private f()Ljava/lang/String;
    .registers 2
    const-string v0, "B"
    return-object v0
.end method
