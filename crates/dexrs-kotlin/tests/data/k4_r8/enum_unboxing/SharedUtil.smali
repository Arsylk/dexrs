.class public final synthetic Lfx/r8test/$EnumUnboxingSharedUtility;
.super Ljava/lang/Object;

.method public static zeroCheck(I)V
    .registers 2
    if-eqz p0, :null_err
    return-void
    :null_err
    const/4 v0, 0x0
    throw v0
.end method

.method public static ordinal(I)I
    .registers 2
    if-eqz p0, :null_err
    add-int/lit8 v0, p0, -0x1
    return v0
    :null_err
    const/4 v0, 0x0
    throw v0
.end method

.method public static compareTo(II)I
    .registers 3
    if-eqz p0, :null_err
    if-eqz p1, :null_err
    sub-int v0, p0, p1
    return v0
    :null_err
    const/4 v0, 0x0
    throw v0
.end method

.method public static equals(II)Z
    .registers 3
    if-eqz p0, :null_err
    if-ne p0, p1, :not_eq
    const/4 v0, 0x1
    return v0
    :not_eq
    const/4 v0, 0x0
    return v0
    :null_err
    const/4 v0, 0x0
    throw v0
.end method
