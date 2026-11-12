.class public Lbl/NoCtorSub;
.super Lbl/NoCtorBase;

# No constructor (R8 removed it): NoCtorBase gets the synthesised one, protected, which
# javac's default constructor of this class calls.

.method public static four()I
    .registers 1
    const/4 v0, 0x4
    return v0
.end method
