.class final Lan/Neg$14;
.super Ljava/lang/Object;
.source "Neg.java"

.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lan/Neg;->chain()I
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x0
    name = null
.end annotation

.field synthetic this$0:Lan/Neg;

.method constructor <init>(Lan/Neg;)V
    .registers 2
    iput-object p1, p0, Lan/Neg$14;->this$0:Lan/Neg;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method run()I
    .registers 3
    const/4 v0, 0x0
    iput-object v0, p0, Lan/Neg$14;->this$0:Lan/Neg;
    new-instance v0, Lan/Neg$14$1;
    invoke-direct {v0, p0}, Lan/Neg$14$1;-><init>(Lan/Neg$14;)V
    invoke-virtual {v0}, Lan/Neg$14$1;->get()I
    move-result v0
    return v0
.end method
