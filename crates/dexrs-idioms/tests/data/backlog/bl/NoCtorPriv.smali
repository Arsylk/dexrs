.class public Lbl/NoCtorPriv;
.super Lbl/PrivBase;

# No constructor (R8 removed it): PrivBase's constructor without parameters is private to
# another unit, so the synthesised one calls PrivBase(int).

.method public static triple(I)I
    .registers 2
    mul-int/lit8 v0, p0, 0x3
    return v0
.end method
