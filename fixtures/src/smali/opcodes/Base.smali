# Superclass of Opcodes: the target of invoke-super and invoke-super/range.
.class public Lfx/smali/opcodes/Base;
.super Ljava/lang/Object;
.source "Base.smali"

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public virt(I)I
    .registers 2
    return p1
.end method

.method public many(IIIIII)I
    .registers 8
    add-int v0, p1, p2
    add-int v0, v0, p3
    add-int v0, v0, p4
    add-int v0, v0, p5
    add-int v0, v0, p6
    return v0
.end method
