.class final Lan/Neg$5;
.super Ljava/lang/Object;
.source "Neg.java"

.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lan/Neg;->countdown(I)I
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x8
    name = null
.end annotation

.field final synthetic val$x:I

.method constructor <init>(I)V
    .registers 2
    iput p1, p0, Lan/Neg$5;->val$x:I
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method ok()Z
    .registers 2
    iget v0, p0, Lan/Neg$5;->val$x:I
    if-lez v0, :no
    const/4 v0, 0x1
    return v0
    :no
    const/4 v0, 0x0
    return v0
.end method
