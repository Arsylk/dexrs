# Io, Io$In, Io$Leak, IoR: the plan's inner-class decisions (DECOMPILE §8, inner row). Io$In
# stores its R8-renamed synthetic outer field `b` from the parameter before super() and only
# reads it through `this`: the plan's table makes it inner. Io$Leak's outer field is read in
# another unit (IoR reads `leak.b`, as R8's inlining did for hink a.b$b): left out.
.class public Lt/Io;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lt/Io$In;,
        Lt/Io$Leak;
    }
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public make()Lt/Io$In;
    .registers 2
    new-instance v0, Lt/Io$In;
    invoke-direct {v0, p0}, Lt/Io$In;-><init>(Lt/Io;)V
    return-object v0
.end method
