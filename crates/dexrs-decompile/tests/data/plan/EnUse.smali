# Reads constants of t/En directly and of t/Eh$Ev through its constant body t/Ev1 (a field
# reference that resolves to the enum's declaration).
.class public Lt/EnUse;
.super Ljava/lang/Object;
.source "SourceFile"

.method public static red()Lt/En;
    .registers 1
    sget-object v0, Lt/En;->a:Lt/En;
    return-object v0
.end method

.method public static one()Lt/Eh$Ev;
    .registers 1
    sget-object v0, Lt/Ev1;->x:Lt/Eh$Ev;
    return-object v0
.end method
