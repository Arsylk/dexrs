# A superclass constructor that calls an overridable method on this (DEOBF 4.7: this escapes).
.class public Lf/Base3;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    invoke-virtual {p0}, Lf/Base3;->hook()V
    return-void
.end method

.method public hook()V
    .registers 1
    return-void
.end method
