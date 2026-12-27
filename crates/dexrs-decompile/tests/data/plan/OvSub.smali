# Implements Runnable.run with the method it inherits from Ov, which may then declare nothing.
.class public Lt/OvSub;
.super Lt/Ov;
.implements Ljava/lang/Runnable;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lt/Ov;-><init>()V
    return-void
.end method
