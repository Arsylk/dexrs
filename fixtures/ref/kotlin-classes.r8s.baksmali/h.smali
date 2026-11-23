.class public final Lh;
.super Li;
.source "r8-map-id-c3da9ed702b0c8b5dbf069ef6bf164416824066888e5b1d793e13cc2d10f853e"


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
    instance-of p0, p1, Lh;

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
    const/high16 p0, 0x80000

    .line 2
    .line 3
    return p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 1

    .line 1
    const-string p0, "Rect(w=2.0, h=3.0)"

    .line 2
    .line 3
    return-object p0
.end method
