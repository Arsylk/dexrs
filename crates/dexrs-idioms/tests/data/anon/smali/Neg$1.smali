.class final Lan/Neg$1;
.super Ljava/lang/Object;
.source "Neg.java"

.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lan/Neg;->twoSites(Z)Ljava/lang/String;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x8
    name = null
.end annotation

.field final synthetic val$s:Ljava/lang/String;

.method constructor <init>(Ljava/lang/String;)V
    .registers 2
    iput-object p1, p0, Lan/Neg$1;->val$s:Ljava/lang/String;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public toString()Ljava/lang/String;
    .registers 2
    iget-object v0, p0, Lan/Neg$1;->val$s:Ljava/lang/String;
    return-object v0
.end method
