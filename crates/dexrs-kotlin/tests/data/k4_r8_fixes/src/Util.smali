.class public final synthetic Lfx/fix/$EnumUnboxingSharedUtility;
.super Ljava/lang/Object;

.field public static counter:I

# Side effect before `return p0 - 1`: no `ordinal` utility.
.method public static badOrdinal(I)I
    .registers 2
    if-eqz p0, :null_err
    sput p0, Lfx/fix/$EnumUnboxingSharedUtility;->counter:I
    add-int/lit8 v0, p0, -0x1
    return v0
    :null_err
    const/4 v0, 0x0
    throw v0
.end method

# Throws IllegalArgumentException on 0: no `zeroCheck` utility (`c!!` throws NPE).
.method public static iaeZeroCheck(I)V
    .registers 2
    if-eqz p0, :err
    return-void
    :err
    new-instance v0, Ljava/lang/IllegalArgumentException;
    invoke-direct {v0}, Ljava/lang/IllegalArgumentException;-><init>()V
    throw v0
.end method
