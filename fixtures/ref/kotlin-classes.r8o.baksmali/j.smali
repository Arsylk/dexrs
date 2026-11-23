.class public final Lj;
.super Ljava/lang/Object;
.source "r8-map-id-b420f55be17853ebf3cbc4eb8e82c246aa573c4c19a8a18d9041d6b4c4c8b3c2"


# virtual methods
.method public final equals(Ljava/lang/Object;)Z
    .registers 2

    .line 1
    if-eq p0, p1, :cond_0

    .line 2
    .line 3
    instance-of p0, p1, Lj;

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
    const p0, 0x1b735

    .line 2
    .line 3
    .line 4
    return p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 1

    .line 1
    const-string p0, "User(name=u, age=0, email=null)"

    .line 2
    .line 3
    return-object p0
.end method
