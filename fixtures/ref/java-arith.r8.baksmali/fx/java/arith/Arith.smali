.class public Lfx/java/arith/Arith;
.super Ljava/lang/Object;
.source "SourceFile"


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static compareDouble(DD)I
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    cmpg-double v0, p0, p2

    if-gez v0, :cond_0

    const/4 p0, -0x1

    return p0

    :cond_0
    cmpl-double p0, p0, p2

    if-lez p0, :cond_1

    const/4 p0, 0x1

    return p0

    :cond_1
    if-gtz v0, :cond_2

    if-ltz p0, :cond_2

    const/4 p0, 0x0

    return p0

    :cond_2
    const/4 p0, 0x2

    return p0
.end method

.method public static compareFloat(FF)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    cmpg-float v0, p0, p1

    if-gez v0, :cond_0

    const/4 p0, -0x1

    return p0

    :cond_0
    cmpl-float p0, p0, p1

    if-lez p0, :cond_1

    const/4 p0, 0x1

    return p0

    :cond_1
    if-gtz v0, :cond_2

    if-ltz p0, :cond_2

    const/4 p0, 0x0

    return p0

    :cond_2
    const/4 p0, 0x2

    return p0
.end method

.method public static compareLong(JJ)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    cmp-long p0, p0, p2

    if-gez p0, :cond_0

    const/4 p0, -0x1

    return p0

    :cond_0
    if-lez p0, :cond_1

    const/4 p0, 0x1

    return p0

    :cond_1
    if-nez p0, :cond_2

    const/4 p0, 0x0

    return p0

    :cond_2
    const/4 p0, 0x2

    return p0
.end method

.method public static comparisonsAsValues(JJFFDD)[Z
    .registers 11
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "l",
            "m",
            "f",
            "g",
            "d",
            "e"
        }
    .end annotation

    cmp-long p0, p0, p2

    const/4 p1, 0x0

    const/4 p2, 0x1

    if-gez p0, :cond_0

    move p3, p2

    goto :goto_0

    :cond_0
    move p3, p1

    :goto_0
    if-ltz p0, :cond_1

    move p0, p2

    goto :goto_1

    :cond_1
    move p0, p1

    :goto_1
    cmpg-float v0, p4, p5

    if-gez v0, :cond_2

    move v0, p2

    goto :goto_2

    :cond_2
    move v0, p1

    :goto_2
    cmpl-float p4, p4, p5

    if-lez p4, :cond_3

    move p4, p2

    goto :goto_3

    :cond_3
    move p4, p1

    :goto_3
    cmpg-double p5, p6, p8

    if-gtz p5, :cond_4

    move p5, p2

    goto :goto_4

    :cond_4
    move p5, p1

    :goto_4
    cmpl-double p6, p6, p8

    if-eqz p6, :cond_5

    move p6, p2

    goto :goto_5

    :cond_5
    move p6, p1

    :goto_5
    const/4 p7, 0x6

    .line 227
    new-array p7, p7, [Z

    aput-boolean p3, p7, p1

    aput-boolean p0, p7, p2

    const/4 p0, 0x2

    aput-boolean v0, p7, p0

    const/4 p0, 0x3

    aput-boolean p4, p7, p0

    const/4 p0, 0x4

    aput-boolean p5, p7, p0

    const/4 p0, 0x5

    aput-boolean p6, p7, p0

    return-object p7
.end method

.method public static doubleOps(DD)D
    .registers 12
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    add-double v0, p0, p2

    sub-double v2, p0, p2

    mul-double v4, p0, p2

    div-double v6, p0, p2

    rem-double p2, p0, p2

    neg-double p0, p0

    add-double/2addr v0, v2

    sub-double/2addr v0, v4

    mul-double/2addr v0, v6

    div-double/2addr v0, p2

    rem-double/2addr v0, p0

    const-wide/high16 p0, 0x4004000000000000L    # 2.5

    add-double/2addr v0, p0

    return-wide v0
.end method

.method public static floatOps(FF)F
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    add-float v0, p0, p1

    sub-float v1, p0, p1

    mul-float v2, p0, p1

    div-float v3, p0, p1

    rem-float p1, p0, p1

    neg-float p0, p0

    add-float/2addr v0, v1

    sub-float/2addr v0, v2

    mul-float/2addr v0, v3

    div-float/2addr v0, p1

    rem-float/2addr v0, p0

    const/high16 p0, 0x3fc00000    # 1.5f

    add-float/2addr v0, p0

    return v0
.end method

.method public static incDec(I)I
    .registers 1
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    return p0
.end method

.method public static intBinary(II)I
    .registers 12
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    add-int v0, p0, p1

    sub-int v1, p0, p1

    mul-int v2, p0, p1

    .line 11
    div-int v3, p0, p1

    .line 12
    rem-int v4, p0, p1

    and-int v5, p0, p1

    or-int v6, p0, p1

    xor-int v7, p0, p1

    shl-int v8, p0, p1

    shr-int v9, p0, p1

    ushr-int/2addr p0, p1

    xor-int/2addr v0, v1

    xor-int/2addr v0, v2

    xor-int/2addr v0, v3

    xor-int/2addr v0, v4

    xor-int/2addr v0, v5

    xor-int/2addr v0, v6

    xor-int/2addr v0, v7

    xor-int/2addr v0, v8

    xor-int/2addr v0, v9

    xor-int/2addr v0, p0

    return v0
.end method

.method public static intLargeLiteral(I)I
    .registers 7
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    const v0, 0x186a0

    add-int/2addr v0, p0

    const v1, 0x12345678

    mul-int/2addr v1, p0

    const/high16 v2, 0x7fff0000

    and-int/2addr v2, p0

    const v3, 0xf4240

    sub-int/2addr v3, p0

    const v4, 0x7fffffff

    add-int/2addr v4, p0

    const/high16 v5, -0x80000000

    sub-int/2addr p0, v5

    xor-int/2addr v0, v1

    xor-int/2addr v0, v2

    xor-int/2addr v0, v3

    xor-int/2addr v0, v4

    xor-int/2addr v0, p0

    return v0
.end method

.method public static intLit16(I)I
    .registers 10
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    add-int/lit16 v0, p0, 0x3e8

    add-int/lit16 v1, p0, -0x3e8

    rsub-int v2, p0, 0x3e8

    mul-int/lit16 v3, p0, 0x3e8

    .line 62
    div-int/lit16 v4, p0, 0x3e8

    .line 63
    rem-int/lit16 v5, p0, 0x3e8

    and-int/lit16 v6, p0, 0x7fff

    or-int/lit16 v7, p0, 0x1000

    xor-int/lit16 v8, p0, 0x5555

    add-int/lit16 p0, p0, -0x8000

    xor-int/2addr v0, v1

    xor-int/2addr v0, v2

    xor-int/2addr v0, v3

    xor-int/2addr v0, v4

    xor-int/2addr v0, v5

    xor-int/2addr v0, v6

    xor-int/2addr v0, v7

    xor-int/2addr v0, v8

    xor-int/2addr v0, p0

    return v0
.end method

.method public static intLit8(I)I
    .registers 13
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    add-int/lit8 v0, p0, 0x7

    add-int/lit8 v1, p0, -0x7

    rsub-int/lit8 v2, p0, 0x7

    mul-int/lit8 v3, p0, 0x7

    .line 44
    div-int/lit8 v4, p0, 0x7

    .line 45
    rem-int/lit8 v5, p0, 0x7

    and-int/lit8 v6, p0, 0x7f

    or-int/lit8 v7, p0, 0x10

    xor-int/lit8 v8, p0, 0x55

    shl-int/lit8 v9, p0, 0x3

    shr-int/lit8 v10, p0, 0x3

    ushr-int/lit8 v11, p0, 0x3

    add-int/lit8 p0, p0, -0x80

    xor-int/2addr v0, v1

    xor-int/2addr v0, v2

    xor-int/2addr v0, v3

    xor-int/2addr v0, v4

    xor-int/2addr v0, v5

    xor-int/2addr v0, v6

    xor-int/2addr v0, v7

    xor-int/2addr v0, v8

    xor-int/2addr v0, v9

    xor-int/2addr v0, v10

    xor-int/2addr v0, v11

    xor-int/2addr v0, p0

    return v0
.end method

.method public static intTwoAddr(II)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    add-int/2addr p0, p1

    sub-int/2addr p0, p1

    mul-int/2addr p0, p1

    .line 27
    div-int/2addr p0, p1

    .line 28
    rem-int/2addr p0, p1

    and-int/2addr p0, p1

    or-int/2addr p0, p1

    xor-int/2addr p0, p1

    shl-int/2addr p0, p1

    shr-int/2addr p0, p1

    ushr-int/2addr p0, p1

    return p0
.end method

.method public static intUnary(I)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    neg-int v0, p0

    not-int p0, p0

    xor-int/2addr v0, p0

    return v0
.end method

.method public static longBinary(JJI)J
    .registers 27
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "s"
        }
    .end annotation

    add-long v0, p0, p2

    sub-long v2, p0, p2

    mul-long v4, p0, p2

    .line 105
    div-long v6, p0, p2

    .line 106
    rem-long v8, p0, p2

    and-long v10, p0, p2

    or-long v12, p0, p2

    xor-long v14, p0, p2

    shl-long v16, p0, p4

    shr-long v18, p0, p4

    ushr-long v20, p0, p4

    xor-long/2addr v0, v2

    xor-long/2addr v0, v4

    xor-long/2addr v0, v6

    xor-long/2addr v0, v8

    xor-long/2addr v0, v10

    xor-long/2addr v0, v12

    xor-long/2addr v0, v14

    xor-long v0, v0, v16

    xor-long v0, v0, v18

    xor-long v0, v0, v20

    return-wide v0
.end method

.method public static longLiterals(J)J
    .registers 12
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    const-wide/16 v0, 0x7

    add-long/2addr v0, p0

    const-wide/32 v2, 0x186a0

    mul-long/2addr v2, p0

    const-wide/high16 v4, 0x4000000000000000L    # 2.0

    or-long/2addr v4, p0

    const-wide v6, 0x123456789abcdefL

    xor-long/2addr v6, p0

    const-wide/16 v8, -0x1

    sub-long/2addr p0, v8

    xor-long/2addr v0, v2

    xor-long/2addr v0, v4

    xor-long/2addr v0, v6

    xor-long/2addr v0, p0

    return-wide v0
.end method

.method public static longTwoAddr(JJI)J
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "s"
        }
    .end annotation

    add-long/2addr p0, p2

    sub-long/2addr p0, p2

    mul-long/2addr p0, p2

    .line 121
    div-long/2addr p0, p2

    .line 122
    rem-long/2addr p0, p2

    and-long/2addr p0, p2

    or-long/2addr p0, p2

    xor-long/2addr p0, p2

    shl-long/2addr p0, p4

    shr-long/2addr p0, p4

    ushr-long/2addr p0, p4

    return-wide p0
.end method

.method public static longUnary(J)J
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    neg-long v0, p0

    not-long p0, p0

    xor-long/2addr v0, p0

    return-wide v0
.end method

.method public static mixedWidths(IJFD)D
    .registers 9
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d"
        }
    .end annotation

    int-to-long v0, p0

    mul-long/2addr v0, p1

    int-to-float v2, p0

    mul-float/2addr v2, p3

    long-to-double p1, p1

    mul-double/2addr p1, p4

    long-to-float p3, v0

    add-float/2addr p3, v2

    float-to-double p3, p3

    add-double/2addr p3, p1

    int-to-double p0, p0

    const-wide/high16 v0, 0x4008000000000000L    # 3.0

    div-double/2addr p0, v0

    add-double/2addr p0, p3

    return-wide p0
.end method

.method public static powersOfTwo(I)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    .line 248
    div-int/lit8 v0, p0, 0x8

    rem-int/lit8 v1, p0, 0x10

    add-int/2addr v1, v0

    div-int/lit16 v0, p0, 0x400

    add-int/2addr v0, v1

    const/high16 v1, 0x10000

    rem-int/2addr p0, v1

    add-int/2addr p0, v0

    return p0
.end method

.method public static shiftEdges(IJ)I
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    shl-int/lit8 v0, p0, 0x21

    shr-int/lit8 p0, p0, -0x1

    const/16 v1, 0x41

    ushr-long/2addr p1, v1

    xor-int/2addr v0, p0

    long-to-int p0, p1

    xor-int/2addr v0, p0

    return v0
.end method
