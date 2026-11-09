# A constant body of t/Dot (ordinal 1, name B) whose EnclosingClass annotation names
# t/DotHost, outside the enum's unit.
.class final enum Lt/DotB;
.super Lt/Dot;
.source "SourceFile"

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lt/DotHost;
.end annotation

.method constructor <init>()V
    .registers 3
    const-string v0, "B"
    const/4 v1, 0x1
    invoke-direct {p0, v0, v1}, Lt/Dot;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public final k()I
    .registers 2
    const/4 v0, 0x1
    return v0
.end method
