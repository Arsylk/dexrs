# An override of a framework method that reads K1's table: a framework callback may run it.
.class public final Lc/Show;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public toString()Ljava/lang/String;
    .registers 3
    sget-object v0, Lc/K1;->a:[J
    const/4 v1, 0x0
    aget-wide v0, v0, v1
    invoke-static {v0, v1}, Ljava/lang/Long;->toString(J)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
