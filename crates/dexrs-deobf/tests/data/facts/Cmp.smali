# A program override of a framework method: a framework callback may reach it.
.class public final Lf/Cmp;
.super Ljava/lang/Object;
.implements Ljava/lang/Comparable;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public compareTo(Ljava/lang/Object;)I
    .registers 3
    sget v0, Lf/Cb;->V:I
    return v0
.end method
