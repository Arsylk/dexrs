.class public Lbl/Outer$NoCtorInner;
.super Lbl/Outer$In;

# A static member class without a constructor (R8 removed it) extending an inner class of
# its own unit: the synthesised constructor's super(null, 0) becomes a qualified call whose
# null qualifier is cast to the enclosing class (javac rejects `null.super(0)`).

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lbl/Outer;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "NoCtorInner"
.end annotation

.method public static seven()I
    .registers 1
    const/4 v0, 0x7
    return v0
.end method
