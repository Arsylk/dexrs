.class final Lan/Neg$4;
.super Ljava/lang/Object;
.source "Neg.java"

.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lan/Neg;->early(Ljava/lang/String;)Ljava/lang/String;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x8
    name = null
.end annotation

.field final n:I

.method constructor <init>(Ljava/lang/String;)V
    .registers 3
    invoke-static {p1}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I
    move-result v0
    iput v0, p0, Lan/Neg$4;->n:I
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public toString()Ljava/lang/String;
    .registers 2
    iget v0, p0, Lan/Neg$4;->n:I
    invoke-static {v0}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
