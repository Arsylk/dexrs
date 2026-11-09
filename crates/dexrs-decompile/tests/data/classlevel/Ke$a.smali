# An entry class of t/Ke as kotlinc writes it (no ACC_ENUM), ordinal 1.
.class final Lt/Ke$a;
.super Lt/Ke;
.source "SourceFile"

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lt/Ke;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = "a"
.end annotation

.method constructor <init>(Ljava/lang/String;I)V
    .registers 4
    const/4 v0, 0x0
    invoke-direct {p0, p1, p2, v0}, Lt/Ke;-><init>(Ljava/lang/String;ILjava/lang/Object;)V
    return-void
.end method

.method public final k()I
    .registers 2
    const/16 v0, 0x11
    return v0
.end method
