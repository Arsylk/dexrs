.class public Lfx/java/loops/Loops;
.super Ljava/lang/Object;
.source "Loops.java"


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 6
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static breakInMiddle([I)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    const/4 v0, 0x0

    move v1, v0

    .line 120
    :cond_0
    array-length v2, p0

    if-lt v0, v2, :cond_1

    return v1

    .line 123
    :cond_1
    aget v2, p0, v0

    add-int/2addr v1, v2

    add-int/lit8 v0, v0, 0x1

    const/16 v2, 0x3e8

    if-le v1, v2, :cond_0

    return v1
.end method

.method public static collatz(I)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    const/4 v0, 0x0

    :goto_0
    const/4 v1, 0x1

    if-eq p0, v1, :cond_1

    and-int/lit8 v2, p0, 0x1

    if-nez v2, :cond_0

    .line 40
    div-int/lit8 p0, p0, 0x2

    goto :goto_1

    :cond_0
    mul-int/lit8 p0, p0, 0x3

    add-int/2addr p0, v1

    :goto_1
    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    :cond_1
    return v0
.end method

.method public static contains([II)Z
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "xs",
            "v"
        }
    .end annotation

    .line 175
    array-length v0, p0

    const/4 v1, 0x0

    move v2, v1

    :goto_0
    if-ge v2, v0, :cond_1

    aget v3, p0, v2

    if-ne v3, p1, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    :cond_1
    return v1
.end method

.method public static countDown(I)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    const/4 v0, 0x0

    :goto_0
    if-lez p0, :cond_0

    add-int/lit8 v0, v0, 0x1

    add-int/lit8 p0, p0, -0x3

    goto :goto_0

    :cond_0
    return v0
.end method

.method public static digits(I)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    const/4 v0, 0x0

    .line 53
    :cond_0
    div-int/lit8 p0, p0, 0xa

    add-int/lit8 v0, v0, 0x1

    if-nez p0, :cond_0

    return v0
.end method

.method public static doWhileExits(I)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    const/4 v0, 0x0

    move v1, v0

    :cond_0
    add-int/lit8 v0, v0, 0x1

    .line 189
    rem-int/lit8 v2, v0, 0x3

    if-nez v2, :cond_1

    goto :goto_0

    :cond_1
    const/16 v2, 0x32

    if-le v1, v2, :cond_2

    return v1

    :cond_2
    add-int/2addr v1, v0

    :goto_0
    if-lt v0, p0, :cond_0

    return v1
.end method

.method public static findPair([[II)I
    .registers 7
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "grid",
            "target"
        }
    .end annotation

    const/4 v0, 0x0

    move v1, v0

    .line 78
    :goto_0
    array-length v2, p0

    if-ge v1, v2, :cond_2

    move v2, v0

    .line 79
    :goto_1
    aget-object v3, p0, v1

    array-length v4, v3

    if-ge v2, v4, :cond_1

    .line 80
    aget v3, v3, v2

    if-ne v3, p1, :cond_0

    mul-int/lit8 v1, v1, 0x64

    add-int/2addr v1, v2

    return v1

    :cond_0
    add-int/lit8 v2, v2, 0x1

    goto :goto_1

    :cond_1
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    :cond_2
    return v0
.end method

.method public static firstNegativeIndex([I)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    const/4 v0, 0x0

    .line 62
    :goto_0
    array-length v1, p0

    if-ge v0, v1, :cond_2

    .line 63
    aget v1, p0, v0

    if-nez v1, :cond_0

    goto :goto_1

    :cond_0
    if-gez v1, :cond_1

    return v0

    :cond_1
    :goto_1
    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    :cond_2
    const/4 p0, -0x1

    return p0
.end method

.method public static lastIndexBelow([II)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "xs",
            "limit"
        }
    .end annotation

    const/4 v0, 0x0

    .line 203
    :goto_0
    array-length v1, p0

    if-ge v0, v1, :cond_1

    .line 204
    aget v1, p0, v0

    if-lt v1, p1, :cond_0

    goto :goto_1

    :cond_0
    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    :cond_1
    :goto_1
    return v0
.end method

.method public static loopUntilReturn(I)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "seed"
        }
    .end annotation

    :cond_0
    const v0, 0x41c64e6d

    mul-int/2addr p0, v0

    add-int/lit16 p0, p0, 0x3039

    const v0, 0x7fffffff

    and-int/2addr p0, v0

    .line 109
    rem-int/lit8 v0, p0, 0x61

    if-nez v0, :cond_0

    return p0
.end method

.method public static rowsWithoutZero([[I)I
    .registers 9
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "grid"
        }
    .end annotation

    .line 93
    array-length v0, p0

    const/4 v1, 0x0

    move v2, v1

    move v3, v2

    :goto_0
    if-ge v2, v0, :cond_2

    aget-object v4, p0, v2

    .line 94
    array-length v5, v4

    move v6, v1

    :goto_1
    if-ge v6, v5, :cond_1

    aget v7, v4, v6

    if-nez v7, :cond_0

    goto :goto_2

    :cond_0
    add-int/lit8 v6, v6, 0x1

    goto :goto_1

    :cond_1
    add-int/lit8 v3, v3, 0x1

    :goto_2
    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    :cond_2
    return v3
.end method

.method public static scan([II)I
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "xs",
            "limit"
        }
    .end annotation

    const/4 v0, 0x0

    move v1, v0

    .line 167
    :goto_0
    array-length v2, p0

    if-ge v0, v2, :cond_0

    add-int/lit8 v2, v0, 0x1

    aget v0, p0, v0

    add-int/2addr v1, v0

    if-ge v1, p1, :cond_0

    move v0, v2

    goto :goto_0

    :cond_0
    return v1
.end method

.method public static searchGrid([[I)I
    .registers 9
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "grid"
        }
    .end annotation

    const/4 v0, 0x0

    move v1, v0

    .line 225
    :cond_0
    array-length v2, p0

    move v3, v0

    :goto_0
    if-ge v3, v2, :cond_3

    aget-object v4, p0, v3

    .line 226
    array-length v5, v4

    move v6, v0

    :goto_1
    if-ge v6, v5, :cond_2

    aget v7, v4, v6

    if-gez v7, :cond_1

    return v1

    :cond_1
    add-int/2addr v1, v7

    add-int/lit8 v6, v6, 0x1

    goto :goto_1

    :cond_2
    add-int/lit8 v3, v3, 0x1

    goto :goto_0

    :cond_3
    const/16 v2, 0x2710

    if-le v1, v2, :cond_0

    return v1
.end method

.method public static series(J)D
    .registers 12
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "terms"
        }
    .end annotation

    const-wide/16 v0, 0x0

    const-wide/16 v2, 0x1

    move-wide v4, v2

    :goto_0
    cmp-long v6, v4, p0

    if-gtz v6, :cond_0

    mul-long v6, v4, v4

    long-to-double v6, v6

    const-wide/high16 v8, 0x3ff0000000000000L    # 1.0

    div-double/2addr v8, v6

    add-double/2addr v0, v8

    add-long/2addr v4, v2

    goto :goto_0

    :cond_0
    return-wide v0
.end method

.method public static sumTo(I)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    const/4 v0, 0x0

    const/4 v1, 0x1

    :goto_0
    if-gt v1, p0, :cond_0

    add-int/2addr v0, v1

    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    :cond_0
    return v0
.end method

.method public static total(Ljava/util/List;)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Ljava/lang/Integer;",
            ">;)I"
        }
    .end annotation

    .line 135
    invoke-interface {p0}, Ljava/util/List;->iterator()Ljava/util/Iterator;

    move-result-object p0

    const/4 v0, 0x0

    :goto_0
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    move-result v1

    if-eqz v1, :cond_0

    invoke-interface {p0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v1

    check-cast v1, Ljava/lang/Integer;

    invoke-virtual {v1}, Ljava/lang/Integer;->intValue()I

    move-result v1

    add-int/2addr v0, v1

    goto :goto_0

    :cond_0
    return v0
.end method

.method public static totalLongs([J)J
    .registers 7
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .line 144
    array-length v0, p0

    const-wide/16 v1, 0x0

    const/4 v3, 0x0

    :goto_0
    if-ge v3, v0, :cond_0

    aget-wide v4, p0, v3

    add-long/2addr v1, v4

    add-int/lit8 v3, v3, 0x1

    goto :goto_0

    :cond_0
    return-wide v1
.end method

.method public static triangle(I)I
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    const/4 v0, 0x0

    move v1, v0

    move v2, v1

    :goto_0
    if-ge v1, p0, :cond_1

    move v3, v0

    :goto_1
    if-gt v3, v1, :cond_0

    add-int/lit8 v2, v2, 0x1

    add-int/lit8 v3, v3, 0x1

    goto :goto_1

    :cond_0
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    :cond_1
    return v2
.end method

.method public static twoVars(I)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    const/4 v0, 0x0

    move v1, v0

    :goto_0
    if-ge v0, p0, :cond_0

    mul-int v2, v0, p0

    add-int/2addr v1, v2

    add-int/lit8 v0, v0, 0x1

    add-int/lit8 p0, p0, -0x1

    goto :goto_0

    :cond_0
    return v1
.end method
