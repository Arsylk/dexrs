.class final Lan/Neg$14$1;
.super Ljava/lang/Object;
.source "Neg.java"

.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lan/Neg$14;->run()I
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x0
    name = null
.end annotation

.field final synthetic this$1:Lan/Neg$14;

.method constructor <init>(Lan/Neg$14;)V
    .registers 2
    iput-object p1, p0, Lan/Neg$14$1;->this$1:Lan/Neg$14;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method get()I
    .registers 2
    iget-object v0, p0, Lan/Neg$14$1;->this$1:Lan/Neg$14;
    iget-object v0, v0, Lan/Neg$14;->this$0:Lan/Neg;
    if-nez v0, :set
    const/4 v0, 0x0
    return v0
    :set
    const/4 v0, 0x1
    return v0
.end method
