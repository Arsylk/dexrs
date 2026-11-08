# Part of expr_shapes.dex (see User.smali for how it is assembled): the superclass whose
# field f the subclass B hides.

.class public Lx/A;
.super Ljava/lang/Object;
.source "A.java"

.field public f:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
