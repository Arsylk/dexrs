# A constant body of t/Det that R8 moved out of the enum and stripped of its annotations
# (ordinal 0, name A).
.class final enum Lt/DetA;
.super Lt/Det;
.source "SourceFile"

.method constructor <init>()V
    .registers 3
    const-string v0, "A"
    const/4 v1, 0x0
    invoke-direct {p0, v0, v1}, Lt/Det;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public final k()I
    .registers 2
    const/4 v0, 0x0
    return v0
.end method
