# Ao: m() creates the anonymous class Ao$1 (InnerClass without a name, EnclosingMethod
# Ao.m), whose type R8's type strengthening gave a field and a cast in another unit (AoUse).
# Java names it there only as a member of Ao, so it prints as one (DECOMPILE §9, §10 step 3):
# a local class in m() would not resolve in AoUse. Ap$1 is the same shape named only in its
# method, which stays a local class.
.class public Lt/Ao;
.super Ljava/lang/Object;
.source "SourceFile"

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static m()Ljava/lang/Runnable;
    .registers 1
    new-instance v0, Lt/Ao$1;
    invoke-direct {v0}, Lt/Ao$1;-><init>()V
    return-object v0
.end method
