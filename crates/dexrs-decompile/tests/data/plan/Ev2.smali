# Another constant body of t/Eh$Ev, as kotlinc writes an enum entry class (final, no
# ACC_ENUM), with its annotations stripped: it joins its enum's unit too.
.class final Lt/Ev2;
.super Lt/Eh$Ev;
.source "SourceFile"

.method constructor <init>()V
    .registers 3
    const-string v0, "TWO"
    const/4 v1, 0x1
    invoke-direct {p0, v0, v1}, Lt/Eh$Ev;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public final k()I
    .registers 2
    const/4 v0, 0x2
    return v0
.end method
