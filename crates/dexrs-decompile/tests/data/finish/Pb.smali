# Pb, Pb$1, Pb$1$1, PbUse: an anonymous class named outside its method (PbUse declares a
# field of its type) whose run() declares a local class L capturing a local. Finish places
# Pb$1 as a member of Pb; the inner-classes pass places L inside Pb$1.run() before that,
# which the top-level class does not reach until Pb$1 moves: L is declared once.
# Pc, Pc$1, PcUse: an anonymous class capturing m()'s parameter that another unit names
# (PcUse): Java can name it only as a member of Pc, which keeps its capture a constructor
# parameter, so it prints as one, never as a local class of m().
.class public Lt/Pb;
.super Ljava/lang/Object;
.source "SourceFile"

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static m()Ljava/lang/Runnable;
    .registers 1
    new-instance v0, Lt/Pb$1;
    invoke-direct {v0}, Lt/Pb$1;-><init>()V
    return-object v0
.end method
