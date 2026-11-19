.class final Lan/Neg$8;
.super Ljava/lang/Object;
.source "Neg.java"

.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lan/Neg;->constant()I
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x0
    name = null
.end annotation

.field final k:I

.method constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const/4 v0, 0x7
    iput v0, p0, Lan/Neg$8;->k:I
    return-void
.end method

.method k()I
    .registers 2
    iget v0, p0, Lan/Neg$8;->k:I
    return v0
.end method
