.class public final Lo;
.super Ljava/lang/Object;
.source "r8-map-id-e9bcdb8ac340637d2727a43b7e410632726e1c0291696ff97215de441e72dcd6"


# virtual methods
.method public final equals(Ljava/lang/Object;)Z
    .registers 3

    .line 1
    const/4 v0, 0x1

    .line 2
    if-ne p0, p1, :cond_0

    .line 3
    .line 4
    return v0

    .line 5
    :cond_0
    instance-of p0, p1, Lo;

    .line 6
    .line 7
    if-nez p0, :cond_1

    .line 8
    .line 9
    const/4 p0, 0x0

    .line 10
    return p0

    .line 11
    :cond_1
    return v0
.end method

.method public final hashCode()I
    .registers 1

    .line 1
    const p0, 0x402c7207

    .line 2
    .line 3
    .line 4
    return p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 1

    .line 1
    const-string p0, "Item(name=pen, price=1.5)"

    .line 2
    .line 3
    return-object p0
.end method
