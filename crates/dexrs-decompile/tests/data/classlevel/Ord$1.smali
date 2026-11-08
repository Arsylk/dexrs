# The constant body of Ord.BETA: its constructor passes the name and ordinal on, swapped.
.class final enum Lt/Ord$1;
.super Lt/Ord;
.source "Ord.java"

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lt/Ord;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x4010
    name = null
.end annotation

.method constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p2, p1}, Lt/Ord;-><init>(ILjava/lang/String;)V
    return-void
.end method

.method public label()Ljava/lang/String;
    .registers 2
    const-string v0, "body"
    return-object v0
.end method
