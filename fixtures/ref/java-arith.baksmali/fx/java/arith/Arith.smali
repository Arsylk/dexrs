.class public Lfx/java/arith/Arith;
.super Ljava/lang/Object;
.source "Arith.java"


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static compareDouble(DD)I
    .registers 5
    .param p0, "a"    # D
    .param p2, "b"    # D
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

    .line 213
    cmpg-double v0, p0, p2

    if-gez v0, :cond_0

    .line 214
    const/4 v0, -0x1

    return v0

    .line 216
    :cond_0
    cmpl-double v0, p0, p2

    if-lez v0, :cond_1

    .line 217
    const/4 v0, 0x1

    return v0

    .line 219
    :cond_1
    cmpg-double v0, p0, p2

    if-gtz v0, :cond_2

    cmpl-double v0, p0, p2

    if-ltz v0, :cond_2

    .line 220
    const/4 v0, 0x0

    return v0

    .line 222
    :cond_2
    const/4 v0, 0x2

    return v0
.end method

.method public static compareFloat(FF)I
    .registers 3
    .param p0, "a"    # F
    .param p1, "b"    # F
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

    .line 199
    cmpg-float v0, p0, p1

    if-gez v0, :cond_0

    .line 200
    const/4 v0, -0x1

    return v0

    .line 202
    :cond_0
    cmpl-float v0, p0, p1

    if-lez v0, :cond_1

    .line 203
    const/4 v0, 0x1

    return v0

    .line 205
    :cond_1
    cmpg-float v0, p0, p1

    if-gtz v0, :cond_2

    cmpl-float v0, p0, p1

    if-ltz v0, :cond_2

    .line 206
    const/4 v0, 0x0

    return v0

    .line 208
    :cond_2
    const/4 v0, 0x2

    return v0
.end method

.method public static compareLong(JJ)I
    .registers 5
    .param p0, "a"    # J
    .param p2, "b"    # J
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

    .line 185
    cmp-long v0, p0, p2

    if-gez v0, :cond_0

    .line 186
    const/4 v0, -0x1

    return v0

    .line 188
    :cond_0
    cmp-long v0, p0, p2

    if-lez v0, :cond_1

    .line 189
    const/4 v0, 0x1

    return v0

    .line 191
    :cond_1
    cmp-long v0, p0, p2

    if-nez v0, :cond_2

    .line 192
    const/4 v0, 0x0

    return v0

    .line 194
    :cond_2
    const/4 v0, 0x2

    return v0
.end method

.method public static comparisonsAsValues(JJFFDD)[Z
    .registers 19
    .param p0, "l"    # J
    .param p2, "m"    # J
    .param p4, "f"    # F
    .param p5, "g"    # F
    .param p6, "d"    # D
    .param p8, "e"    # D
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

    .line 227
    cmp-long v0, p0, p2

    const/4 v1, 0x1

    const/4 v2, 0x0

    if-gez v0, :cond_0

    move v0, v1

    goto :goto_0

    :cond_0
    move v0, v2

    :goto_0
    cmp-long v3, p0, p2

    if-ltz v3, :cond_1

    move v3, v1

    goto :goto_1

    :cond_1
    move v3, v2

    :goto_1
    cmpg-float v4, p4, p5

    if-gez v4, :cond_2

    move v4, v1

    goto :goto_2

    :cond_2
    move v4, v2

    :goto_2
    cmpl-float v5, p4, p5

    if-lez v5, :cond_3

    move v5, v1

    goto :goto_3

    :cond_3
    move v5, v2

    :goto_3
    cmpg-double v6, p6, p8

    if-gtz v6, :cond_4

    move v6, v1

    goto :goto_4

    :cond_4
    move v6, v2

    :goto_4
    cmpl-double v7, p6, p8

    if-eqz v7, :cond_5

    move v7, v1

    goto :goto_5

    :cond_5
    move v7, v2

    :goto_5
    const/4 v8, 0x6

    new-array v8, v8, [Z

    aput-boolean v0, v8, v2

    aput-boolean v3, v8, v1

    const/4 v0, 0x2

    aput-boolean v4, v8, v0

    const/4 v0, 0x3

    aput-boolean v5, v8, v0

    const/4 v0, 0x4

    aput-boolean v6, v8, v0

    const/4 v0, 0x5

    aput-boolean v7, v8, v0

    return-object v8
.end method

.method public static doubleOps(DD)D
    .registers 22
    .param p0, "a"    # D
    .param p2, "b"    # D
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

    .line 168
    move-wide/from16 v0, p0

    add-double v2, v0, p2

    .line 169
    .local v2, "add":D
    sub-double v4, v0, p2

    .line 170
    .local v4, "sub":D
    mul-double v6, v0, p2

    .line 171
    .local v6, "mul":D
    div-double v8, v0, p2

    .line 172
    .local v8, "div":D
    rem-double v10, v0, p2

    .line 173
    .local v10, "rem":D
    neg-double v12, v0

    .line 174
    .local v12, "neg":D
    move-wide v14, v2

    .line 175
    .local v14, "acc":D
    add-double/2addr v14, v4

    .line 176
    sub-double/2addr v14, v6

    .line 177
    mul-double/2addr v14, v8

    .line 178
    div-double/2addr v14, v10

    .line 179
    rem-double/2addr v14, v12

    .line 180
    const-wide/high16 v16, 0x4004000000000000L    # 2.5

    add-double v16, v14, v16

    return-wide v16
.end method

.method public static floatOps(FF)F
    .registers 10
    .param p0, "a"    # F
    .param p1, "b"    # F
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

    .line 151
    add-float v0, p0, p1

    .line 152
    .local v0, "add":F
    sub-float v1, p0, p1

    .line 153
    .local v1, "sub":F
    mul-float v2, p0, p1

    .line 154
    .local v2, "mul":F
    div-float v3, p0, p1

    .line 155
    .local v3, "div":F
    rem-float v4, p0, p1

    .line 156
    .local v4, "rem":F
    neg-float v5, p0

    .line 157
    .local v5, "neg":F
    move v6, v0

    .line 158
    .local v6, "acc":F
    add-float/2addr v6, v1

    .line 159
    sub-float/2addr v6, v2

    .line 160
    mul-float/2addr v6, v3

    .line 161
    div-float/2addr v6, v4

    .line 162
    rem-float/2addr v6, v5

    .line 163
    const/high16 v7, 0x3fc00000    # 1.5f

    add-float/2addr v7, v6

    return v7
.end method

.method public static incDec(I)I
    .registers 1
    .param p0, "a"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    .line 84
    add-int/lit8 p0, p0, 0x1

    .line 85
    add-int/lit8 p0, p0, -0x1

    .line 86
    add-int/lit8 p0, p0, 0x1

    .line 87
    add-int/lit8 p0, p0, -0x1

    .line 88
    add-int/lit8 p0, p0, 0x1

    .line 89
    add-int/lit8 p0, p0, -0x1

    .line 90
    return p0
.end method

.method public static intBinary(II)I
    .registers 14
    .param p0, "a"    # I
    .param p1, "b"    # I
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

    .line 8
    add-int v0, p0, p1

    .line 9
    .local v0, "add":I
    sub-int v1, p0, p1

    .line 10
    .local v1, "sub":I
    mul-int v2, p0, p1

    .line 11
    .local v2, "mul":I
    div-int v3, p0, p1

    .line 12
    .local v3, "div":I
    rem-int v4, p0, p1

    .line 13
    .local v4, "rem":I
    and-int v5, p0, p1

    .line 14
    .local v5, "and":I
    or-int v6, p0, p1

    .line 15
    .local v6, "or":I
    xor-int v7, p0, p1

    .line 16
    .local v7, "xor":I
    shl-int v8, p0, p1

    .line 17
    .local v8, "shl":I
    shr-int v9, p0, p1

    .line 18
    .local v9, "shr":I
    ushr-int v10, p0, p1

    .line 19
    .local v10, "ushr":I
    xor-int v11, v0, v1

    xor-int/2addr v11, v2

    xor-int/2addr v11, v3

    xor-int/2addr v11, v4

    xor-int/2addr v11, v5

    xor-int/2addr v11, v6

    xor-int/2addr v11, v7

    xor-int/2addr v11, v8

    xor-int/2addr v11, v9

    xor-int/2addr v11, v10

    return v11
.end method

.method public static intLargeLiteral(I)I
    .registers 8
    .param p0, "a"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    .line 73
    const v0, 0x186a0

    add-int/2addr v0, p0

    .line 74
    .local v0, "add":I
    const v1, 0x12345678

    mul-int/2addr v1, p0

    .line 75
    .local v1, "mul":I
    const/high16 v2, 0x7fff0000

    and-int/2addr v2, p0

    .line 76
    .local v2, "and":I
    const v3, 0xf4240

    sub-int/2addr v3, p0

    .line 77
    .local v3, "rsub":I
    const v4, 0x7fffffff

    add-int/2addr v4, p0

    .line 78
    .local v4, "max":I
    const/high16 v5, -0x80000000

    sub-int v5, p0, v5

    .line 79
    .local v5, "min":I
    xor-int v6, v0, v1

    xor-int/2addr v6, v2

    xor-int/2addr v6, v3

    xor-int/2addr v6, v4

    xor-int/2addr v6, v5

    return v6
.end method

.method public static intLit16(I)I
    .registers 12
    .param p0, "a"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    .line 58
    add-int/lit16 v0, p0, 0x3e8

    .line 59
    .local v0, "add":I
    add-int/lit16 v1, p0, -0x3e8

    .line 60
    .local v1, "sub":I
    rsub-int v2, p0, 0x3e8

    .line 61
    .local v2, "rsub":I
    mul-int/lit16 v3, p0, 0x3e8

    .line 62
    .local v3, "mul":I
    div-int/lit16 v4, p0, 0x3e8

    .line 63
    .local v4, "div":I
    rem-int/lit16 v5, p0, 0x3e8

    .line 64
    .local v5, "rem":I
    and-int/lit16 v6, p0, 0x7fff

    .line 65
    .local v6, "and":I
    or-int/lit16 v7, p0, 0x1000

    .line 66
    .local v7, "or":I
    xor-int/lit16 v8, p0, 0x5555

    .line 67
    .local v8, "xor":I
    add-int/lit16 v9, p0, -0x8000

    .line 68
    .local v9, "min":I
    xor-int v10, v0, v1

    xor-int/2addr v10, v2

    xor-int/2addr v10, v3

    xor-int/2addr v10, v4

    xor-int/2addr v10, v5

    xor-int/2addr v10, v6

    xor-int/2addr v10, v7

    xor-int/2addr v10, v8

    xor-int/2addr v10, v9

    return v10
.end method

.method public static intLit8(I)I
    .registers 15
    .param p0, "a"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    .line 40
    add-int/lit8 v0, p0, 0x7

    .line 41
    .local v0, "add":I
    add-int/lit8 v1, p0, -0x7

    .line 42
    .local v1, "sub":I
    rsub-int/lit8 v2, p0, 0x7

    .line 43
    .local v2, "rsub":I
    mul-int/lit8 v3, p0, 0x7

    .line 44
    .local v3, "mul":I
    div-int/lit8 v4, p0, 0x7

    .line 45
    .local v4, "div":I
    rem-int/lit8 v5, p0, 0x7

    .line 46
    .local v5, "rem":I
    and-int/lit8 v6, p0, 0x7f

    .line 47
    .local v6, "and":I
    or-int/lit8 v7, p0, 0x10

    .line 48
    .local v7, "or":I
    xor-int/lit8 v8, p0, 0x55

    .line 49
    .local v8, "xor":I
    shl-int/lit8 v9, p0, 0x3

    .line 50
    .local v9, "shl":I
    shr-int/lit8 v10, p0, 0x3

    .line 51
    .local v10, "shr":I
    ushr-int/lit8 v11, p0, 0x3

    .line 52
    .local v11, "ushr":I
    add-int/lit8 v12, p0, -0x80

    .line 53
    .local v12, "neg":I
    xor-int v13, v0, v1

    xor-int/2addr v13, v2

    xor-int/2addr v13, v3

    xor-int/2addr v13, v4

    xor-int/2addr v13, v5

    xor-int/2addr v13, v6

    xor-int/2addr v13, v7

    xor-int/2addr v13, v8

    xor-int/2addr v13, v9

    xor-int/2addr v13, v10

    xor-int/2addr v13, v11

    xor-int/2addr v13, v12

    return v13
.end method

.method public static intTwoAddr(II)I
    .registers 2
    .param p0, "a"    # I
    .param p1, "b"    # I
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

    .line 24
    add-int/2addr p0, p1

    .line 25
    sub-int/2addr p0, p1

    .line 26
    mul-int/2addr p0, p1

    .line 27
    div-int/2addr p0, p1

    .line 28
    rem-int/2addr p0, p1

    .line 29
    and-int/2addr p0, p1

    .line 30
    or-int/2addr p0, p1

    .line 31
    xor-int/2addr p0, p1

    .line 32
    shl-int/2addr p0, p1

    .line 33
    shr-int/2addr p0, p1

    .line 34
    ushr-int/2addr p0, p1

    .line 35
    return p0
.end method

.method public static intUnary(I)I
    .registers 4
    .param p0, "a"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    .line 95
    neg-int v0, p0

    .line 96
    .local v0, "neg":I
    not-int v1, p0

    .line 97
    .local v1, "not":I
    xor-int v2, v0, v1

    return v2
.end method

.method public static longBinary(JJI)J
    .registers 29
    .param p0, "a"    # J
    .param p2, "b"    # J
    .param p4, "s"    # I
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

    .line 102
    add-long v0, p0, p2

    .line 103
    .local v0, "add":J
    sub-long v2, p0, p2

    .line 104
    .local v2, "sub":J
    mul-long v4, p0, p2

    .line 105
    .local v4, "mul":J
    div-long v6, p0, p2

    .line 106
    .local v6, "div":J
    rem-long v8, p0, p2

    .line 107
    .local v8, "rem":J
    and-long v10, p0, p2

    .line 108
    .local v10, "and":J
    or-long v12, p0, p2

    .line 109
    .local v12, "or":J
    xor-long v14, p0, p2

    .line 110
    .local v14, "xor":J
    shl-long v16, p0, p4

    .line 111
    .local v16, "shl":J
    shr-long v18, p0, p4

    .line 112
    .local v18, "shr":J
    ushr-long v20, p0, p4

    .line 113
    .local v20, "ushr":J
    xor-long v22, v0, v2

    xor-long v22, v22, v4

    xor-long v22, v22, v6

    xor-long v22, v22, v8

    xor-long v22, v22, v10

    xor-long v22, v22, v12

    xor-long v22, v22, v14

    xor-long v22, v22, v16

    xor-long v22, v22, v18

    xor-long v22, v22, v20

    return-wide v22
.end method

.method public static longLiterals(J)J
    .registers 14
    .param p0, "a"    # J
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    .line 134
    const-wide/16 v0, 0x7

    add-long/2addr v0, p0

    .line 135
    .local v0, "small":J
    const-wide/32 v2, 0x186a0

    mul-long/2addr v2, p0

    .line 136
    .local v2, "medium":J
    const-wide/high16 v4, 0x4000000000000000L    # 2.0

    or-long/2addr v4, p0

    .line 137
    .local v4, "high":J
    const-wide v6, 0x123456789abcdefL

    xor-long/2addr v6, p0

    .line 138
    .local v6, "full":J
    const-wide/16 v8, -0x1

    sub-long v8, p0, v8

    .line 139
    .local v8, "negative":J
    xor-long v10, v0, v2

    xor-long/2addr v10, v4

    xor-long/2addr v10, v6

    xor-long/2addr v10, v8

    return-wide v10
.end method

.method public static longTwoAddr(JJI)J
    .registers 5
    .param p0, "a"    # J
    .param p2, "b"    # J
    .param p4, "s"    # I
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

    .line 118
    add-long/2addr p0, p2

    .line 119
    sub-long/2addr p0, p2

    .line 120
    mul-long/2addr p0, p2

    .line 121
    div-long/2addr p0, p2

    .line 122
    rem-long/2addr p0, p2

    .line 123
    and-long/2addr p0, p2

    .line 124
    or-long/2addr p0, p2

    .line 125
    xor-long/2addr p0, p2

    .line 126
    shl-long/2addr p0, p4

    .line 127
    shr-long/2addr p0, p4

    .line 128
    ushr-long/2addr p0, p4

    .line 129
    return-wide p0
.end method

.method public static longUnary(J)J
    .registers 8
    .param p0, "a"    # J
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    .line 144
    neg-long v0, p0

    .line 145
    .local v0, "neg":J
    not-long v2, p0

    .line 146
    .local v2, "not":J
    xor-long v4, v0, v2

    return-wide v4
.end method

.method public static mixedWidths(IJFD)D
    .registers 17
    .param p0, "a"    # I
    .param p1, "b"    # J
    .param p3, "c"    # F
    .param p4, "d"    # D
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

    .line 232
    int-to-long v0, p0

    mul-long/2addr v0, p1

    .line 233
    .local v0, "ab":J
    int-to-float v2, p0

    mul-float/2addr v2, p3

    .line 234
    .local v2, "ac":F
    long-to-double v3, p1

    mul-double/2addr v3, p4

    .line 235
    .local v3, "bd":D
    long-to-float v5, v0

    add-float/2addr v5, v2

    float-to-double v5, v5

    add-double/2addr v5, v3

    int-to-double v7, p0

    const-wide/high16 v9, 0x4008000000000000L    # 3.0

    div-double/2addr v7, v9

    add-double/2addr v5, v7

    return-wide v5
.end method

.method public static powersOfTwo(I)I
    .registers 3
    .param p0, "a"    # I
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

    add-int/2addr v0, v1

    div-int/lit16 v1, p0, 0x400

    add-int/2addr v0, v1

    const/high16 v1, 0x10000

    rem-int v1, p0, v1

    add-int/2addr v0, v1

    return v0
.end method

.method public static shiftEdges(IJ)I
    .registers 9
    .param p0, "a"    # I
    .param p1, "b"    # J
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

    .line 240
    shl-int/lit8 v0, p0, 0x21

    .line 241
    .local v0, "wrapped":I
    shr-int/lit8 v1, p0, -0x1

    .line 242
    .local v1, "negative":I
    const/16 v2, 0x41

    ushr-long v2, p1, v2

    .line 243
    .local v2, "wide":J
    xor-int v4, v0, v1

    long-to-int v5, v2

    xor-int/2addr v4, v5

    return v4
.end method
