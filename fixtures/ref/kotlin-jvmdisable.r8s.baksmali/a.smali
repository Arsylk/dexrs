.class public abstract La;
.super Ljava/lang/Object;
.source "r8-map-id-ca9ed3e885701b8e1ae0c8d9189edd527ba383fd6810864b3bf0416ff7f20454"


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

    new-instance p2, Lc;

    const/16 v1, 0x24

    .line 4
    invoke-direct {p2, v0, v1}, Lc;-><init>(II)V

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

    and-int/lit8 p0, p0, 0x2

    if-eqz p0, :cond_0

    const/16 p0, 0xa

    goto :goto_0

    :cond_0
    const/16 p0, 0x10

    .line 1
    :goto_0
    const-string v0, ""

    const/16 v1, 0xff

    invoke-static {v1, p0, v0}, La;->a(IILjava/lang/String;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
