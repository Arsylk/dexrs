.class public final Lx;
.super Ljava/lang/Object;
.source "r8-map-id-a45d921e81728e4637b3abb5664c5405e72bdcffef70e2ab7e11ee69522300e1"

# interfaces
.implements Lz;


# virtual methods
.method public final equals(Ljava/lang/Object;)Z
    .registers 2

    .line 1
    if-eq p0, p1, :cond_0

    .line 2
    .line 3
    instance-of p0, p1, Lx;

    .line 4
    .line 5
    if-nez p0, :cond_0

    .line 6
    .line 7
    const/4 p0, 0x0

    .line 8
    return p0

    .line 9
    :cond_0
    const/4 p0, 0x1

    .line 10
    return p0
.end method

.method public final hashCode()I
    .registers 1

    .line 1
    const/16 p0, 0x5d

    .line 2
    .line 3
    return p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 1

    .line 1
    const-string p0, "Failed(code=3, reason=null)"

    .line 2
    .line 3
    return-object p0
.end method
