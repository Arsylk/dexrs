.class public abstract Lk;
.super Li;
.source "r8-map-id-c5c0cd684d31c58582637553854fee8d2dc6b37f0cd3ff992e105af1656452fd"


# direct methods
.method public static varargs f([Ljava/lang/Object;)Ljava/util/List;
    .registers 2

    .line 1
    array-length v0, p0

    .line 2
    if-lez v0, :cond_0

    .line 3
    .line 4
    invoke-static {p0}, Ljava/util/Arrays;->asList([Ljava/lang/Object;)Ljava/util/List;

    .line 5
    .line 6
    .line 7
    move-result-object p0

    .line 8
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 9
    .line 10
    .line 11
    return-object p0

    .line 12
    :cond_0
    sget-object p0, Ls;->a:Ls;

    .line 13
    .line 14
    return-object p0
.end method
