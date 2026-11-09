# Rb, RbIt, RbBoth, Rv: R8 merged a bridge into its target and kept the erased form
# (docs/DECOMPILE.md §9, supertypes R8 left unimplemented). Rb implements Comparator<Rv>
# with compare(Object, Object) only: it prints compare(Rv, Rv), whose bridge javac
# regenerates. RbIt implements Iterator<String> with `Object next()` returning a string: it
# prints `String next()`. RbBoth keeps javac's pair (the bridge and compare(Rv, Rv)): the
# bridge stays as it is.
.class public final Lt/Rb;
.super Ljava/lang/Object;
.implements Ljava/util/Comparator;

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Object;",
        "Ljava/util/Comparator<",
        "Lt/Rv;",
        ">;"
    }
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public final compare(Ljava/lang/Object;Ljava/lang/Object;)I
    .registers 4
    check-cast p1, Lt/Rv;
    check-cast p2, Lt/Rv;
    iget v0, p1, Lt/Rv;->x:I
    iget v1, p2, Lt/Rv;->x:I
    sub-int/2addr v0, v1
    return v0
.end method
