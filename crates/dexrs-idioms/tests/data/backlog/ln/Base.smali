.class public Lln/Base;
.super Ljava/lang/Object;

.field public a:I

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const/4 v0, 0x1
    iput v0, p0, Lln/Base;->a:I
    return-void
.end method

.method public go(Ljava/lang/Object;)Ljava/lang/String;
    .registers 3
    const-string v0, "base"
    return-object v0
.end method
