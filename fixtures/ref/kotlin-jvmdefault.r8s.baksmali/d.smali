.class public abstract Ld;
.super Ljava/lang/Object;
.source "r8-map-id-9a1a860f65c25dc71d3ea0eacefb5012aef28c82434f864e5f70d9daa15fd05a"


# direct methods
.method public static a(IILjava/lang/String;)Ljava/lang/String;
    .registers 5

    const/4 v0, 0x2

    if-gt v0, p1, :cond_0

    const/16 v1, 0x25

    if-ge p1, v1, :cond_0

    .line 1
    invoke-static {p0, p1}, Ljava/lang/Integer;->toString(II)Ljava/lang/String;

    move-result-object p0

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    invoke-virtual {p2, p0}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 3
    :cond_0
    new-instance p0, Ljava/lang/IllegalArgumentException;

    new-instance p2, Lb;

    const/16 v1, 0x24

    .line 4
    invoke-direct {p2, v0, v1}, Lb;-><init>(II)V

    .line 5
    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "radix "

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string p1, " was not in valid range "

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p1

    invoke-direct {p0, p1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw p0
.end method

.method public static synthetic b(I)Ljava/lang/String;
    .registers 3

    .line 1
    and-int/lit8 p0, p0, 0x2

    .line 2
    .line 3
    if-eqz p0, :cond_0

    .line 4
    .line 5
    const/16 p0, 0xa

    .line 6
    .line 7
    goto :goto_0

    .line 8
    :cond_0
    const/16 p0, 0x10

    .line 9
    .line 10
    :goto_0
    const-string v0, ""

    .line 11
    .line 12
    const/16 v1, 0xff

    .line 13
    .line 14
    invoke-static {v1, p0, v0}, Ld;->a(IILjava/lang/String;)Ljava/lang/String;

    .line 15
    .line 16
    .line 17
    move-result-object p0

    .line 18
    return-object p0
.end method
