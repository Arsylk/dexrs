# A subclass of Pa with a field of its own.
.class public Lq/Pb;
.super Lq/Pa;

.field public static z:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lq/Pa;-><init>()V
    return-void
.end method
