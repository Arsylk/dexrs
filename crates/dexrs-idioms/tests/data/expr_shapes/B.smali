# Part of expr_shapes.dex: a subclass declaring a field f of its own, which hides A.f
# (JLS §8.3): `b.f` names B.f, so a read of A.f through a B needs `((A) b).f`.

.class public Lx/B;
.super Lx/A;
.source "B.java"

.field public f:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lx/A;-><init>()V
    return-void
.end method
