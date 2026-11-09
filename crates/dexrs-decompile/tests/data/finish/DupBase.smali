# DupBase: a constructor that calls an overridable method (see Dup.smali).
.class public Lt/DupBase;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    invoke-virtual {p0}, Lt/DupBase;->init()V
    return-void
.end method

.method public init()V
    .registers 1
    return-void
.end method
