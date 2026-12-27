# An obfuscator overloads b by its return type alone.
.class public Lt/He;
.super Lt/Hd;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lt/Hd;-><init>()V
    return-void
.end method

.method public b()Z
    .registers 2
    const/4 v0, 0x0
    return v0
.end method
