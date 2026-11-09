# The constant body of t/Eh$Ev that R8 moved out and stripped of its annotations.
.class final enum Lt/Ev1;
.super Lt/Eh$Ev;
.source "SourceFile"

.method constructor <init>()V
    .registers 3
    const-string v0, "ONE"
    const/4 v1, 0x0
    invoke-direct {p0, v0, v1}, Lt/Eh$Ev;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public final k()I
    .registers 2
    const/4 v0, 0x1
    return v0
.end method
