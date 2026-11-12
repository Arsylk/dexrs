.class public Lbl/PzUse;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

# Another unit names the anonymous class Pz$1.
.method public static is(Ljava/lang/Object;)Z
    .registers 2
    instance-of v0, p0, Lbl/Pz$1;
    return v0
.end method
