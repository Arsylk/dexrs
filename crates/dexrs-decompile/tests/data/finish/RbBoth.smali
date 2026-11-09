# See Rb.smali.
.class public final Lt/RbBoth;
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

.method public final compare(Lt/Rv;Lt/Rv;)I
    .registers 5
    iget v0, p1, Lt/Rv;->x:I
    iget v1, p2, Lt/Rv;->x:I
    sub-int/2addr v0, v1
    return v0
.end method

.method public bridge synthetic compare(Ljava/lang/Object;Ljava/lang/Object;)I
    .registers 3
    check-cast p1, Lt/Rv;
    check-cast p2, Lt/Rv;
    invoke-virtual {p0, p1, p2}, Lt/RbBoth;->compare(Lt/Rv;Lt/Rv;)I
    move-result v0
    return v0
.end method
