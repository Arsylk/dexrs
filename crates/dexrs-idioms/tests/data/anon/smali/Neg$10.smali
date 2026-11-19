.class final Lan/Neg$10;
.super Lan/Kb;
.source "Neg.java"

.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lan/Neg;->coroutine(Lan/Ka;)Ljava/lang/String;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x8
    name = null
.end annotation

.method constructor <init>(Lan/Ka;)V
    .registers 2
    invoke-direct {p0, p1}, Lan/Kb;-><init>(Lan/Ka;)V
    return-void
.end method

.method public m(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3
    const-string v0, "coro"
    return-object v0
.end method
