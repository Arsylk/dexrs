.class final Lan/Neg$13;
.super Ljava/lang/Object;
.source "Neg.java"

.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lan/Neg;->foreign(Lan/Neg;)Ljava/lang/String;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x0
    name = null
.end annotation

.field final synthetic this$0:Lan/Neg;

.field final synthetic val$other:Lan/Neg;

.method constructor <init>(Lan/Neg;Lan/Neg;)V
    .registers 3
    iput-object p1, p0, Lan/Neg$13;->this$0:Lan/Neg;
    iput-object p2, p0, Lan/Neg$13;->val$other:Lan/Neg;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public toString()Ljava/lang/String;
    .registers 3
    iget-object v0, p0, Lan/Neg$13;->val$other:Lan/Neg;
    iget-object v1, p0, Lan/Neg$13;->this$0:Lan/Neg;
    if-ne v0, v1, :differ
    const-string v0, "same"
    return-object v0
    :differ
    const-string v0, "other"
    return-object v0
.end method
