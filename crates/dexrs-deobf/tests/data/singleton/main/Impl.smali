.class public final Lsg/Impl;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public twice(I)I
    .registers 2
    mul-int/lit8 v0, p1, 0x2
    return v0
.end method
