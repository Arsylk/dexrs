.class final Lan/Neg$9$1;
.super Ljava/lang/Object;
.source "Neg.java"

.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lan/Neg$9;->run()I
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x0
    name = null
.end annotation

.field final synthetic this$0:Lan/Neg$9;

.method constructor <init>(Lan/Neg$9;)V
    .registers 2
    iput-object p1, p0, Lan/Neg$9$1;->this$0:Lan/Neg$9;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method get()I
    .registers 2
    iget-object v0, p0, Lan/Neg$9$1;->this$0:Lan/Neg$9;
    invoke-virtual {v0}, Lan/Neg$9;->v()I
    move-result v0
    return v0
.end method
