.class public Ln/Ext;
.super Lx/a-b/-Base;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lx/a-b/-Base;-><init>()V
    return-void
.end method

.method public size-impl(I)I
    .registers 3
    invoke-static {p1}, Lx/a-b/-Base;->unbox-impl(I)I
    move-result v0
    return v0
.end method
