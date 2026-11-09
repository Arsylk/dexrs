# Ap: m() creates the anonymous class Ap$1, named nowhere else: it stays local to m().
.class public Lt/Ap;
.super Ljava/lang/Object;
.source "SourceFile"

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static m()Ljava/lang/Runnable;
    .registers 1
    new-instance v0, Lt/Ap$1;
    invoke-direct {v0}, Lt/Ap$1;-><init>()V
    return-object v0
.end method
