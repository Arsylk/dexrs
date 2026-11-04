.class public Lfx/java/arrays/Arrays;
.super Ljava/lang/Object;
.source "Arrays.java"


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static accumulateDouble([DD)D
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "arr",
            "v"
        }
    .end annotation

    const/4 v0, 0x0

    .line 162
    aget-wide v1, p0, v0

    add-double/2addr v1, p1

    aput-wide v1, p0, v0

    const-wide/high16 p1, 0x4000000000000000L    # 2.0

    div-double/2addr v1, p1

    const/4 p1, 0x1

    .line 163
    aput-wide v1, p0, p1

    return-wide v1
.end method

.method public static accumulateLong([JJ)J
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "arr",
            "v"
        }
    .end annotation

    const/4 v0, 0x0

    .line 155
    aget-wide v1, p0, v0

    add-long/2addr v1, p1

    aput-wide v1, p0, v0

    const-wide/16 p1, 0x2

    mul-long/2addr v1, p1

    const/4 p1, 0x1

    .line 156
    aput-wide v1, p0, p1

    return-wide v1
.end method

.method public static copyAndSort([I)[I
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "src"
        }
    .end annotation

    .line 196
    invoke-virtual {p0}, [I->clone()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [I

    .line 197
    array-length p0, p0

    const/4 v1, 0x1

    add-int/2addr p0, v1

    new-array p0, p0, [I

    const/4 v2, 0x0

    .line 198
    array-length v3, v0

    invoke-static {v0, v2, p0, v1, v3}, Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V

    .line 199
    invoke-static {p0}, Ljava/util/Arrays;->sort([I)V

    return-object p0
.end method

.method public static countNonNull([Ljava/lang/Object;)I
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "arr"
        }
    .end annotation

    .line 186
    array-length v0, p0

    const/4 v1, 0x0

    move v2, v1

    :goto_0
    if-ge v1, v0, :cond_1

    aget-object v3, p0, v1

    if-eqz v3, :cond_0

    add-int/lit8 v2, v2, 0x1

    :cond_0
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    :cond_1
    return v2
.end method

.method public static fillBooleans()[Z
    .registers 1

    const/4 v0, 0x5

    .line 44
    new-array v0, v0, [Z

    fill-array-data v0, :array_0

    return-object v0

    nop

    :array_0
    .array-data 1
        0x1t
        0x0t
        0x1t
        0x1t
        0x0t
    .end array-data
.end method

.method public static fillBytes()[B
    .registers 1

    const/4 v0, 0x7

    .line 49
    new-array v0, v0, [B

    fill-array-data v0, :array_0

    return-object v0

    nop

    :array_0
    .array-data 1
        0x1t
        -0x2t
        0x3t
        0x7ft
        -0x80t
        0x0t
        0x2at
    .end array-data
.end method

.method public static fillChars()[C
    .registers 1

    const/4 v0, 0x5

    .line 54
    new-array v0, v0, [C

    fill-array-data v0, :array_0

    return-object v0

    nop

    :array_0
    .array-data 2
        0x61s
        0x62s
        0x1234s
        -0x1s
        0x0s
    .end array-data
.end method

.method public static fillDoubles()[D
    .registers 1

    const/4 v0, 0x5

    .line 79
    new-array v0, v0, [D

    fill-array-data v0, :array_0

    return-object v0

    nop

    :array_0
    .array-data 8
        0x3ff8000000000000L    # 1.5
        -0x3ffe000000000000L    # -2.25
        0x7ff8000000000000L    # Double.NaN
        -0x10000000000000L    # Double.NEGATIVE_INFINITY
        0x7e37e43c8800759cL    # 1.0E300
    .end array-data
.end method

.method public static fillFloats()[F
    .registers 1

    const/4 v0, 0x5

    .line 69
    new-array v0, v0, [F

    fill-array-data v0, :array_0

    return-object v0

    nop

    :array_0
    .array-data 4
        0x3fc00000    # 1.5f
        -0x3ff00000    # -2.25f
        0x0
        0x7fc00000    # Float.NaN
        0x7f800000    # Float.POSITIVE_INFINITY
    .end array-data
.end method

.method public static fillInts()[I
    .registers 1

    const/4 v0, 0x7

    .line 64
    new-array v0, v0, [I

    fill-array-data v0, :array_0

    return-object v0

    nop

    :array_0
    .array-data 4
        0x1
        0x2
        0x3
        0x7fffffff
        -0x80000000
        -0x1
        0x12345678
    .end array-data
.end method

.method public static fillLargeTable()[I
    .registers 1

    const/16 v0, 0x1a

    .line 84
    new-array v0, v0, [I

    fill-array-data v0, :array_0

    return-object v0

    :array_0
    .array-data 4
        0x0
        0x1
        0x1
        0x2
        0x3
        0x5
        0x8
        0xd
        0x15
        0x22
        0x37
        0x59
        0x90
        0xe9
        0x179
        0x262
        0x3db
        0x63d
        0xa18
        0x1055
        0x1a6d
        0x2ac2
        0x452f
        0x6ff1
        0xb520
        0x12511
    .end array-data
.end method

.method public static fillLongs()[J
    .registers 1

    const/4 v0, 0x7

    .line 74
    new-array v0, v0, [J

    fill-array-data v0, :array_0

    return-object v0

    nop

    :array_0
    .array-data 8
        0x1
        0x2
        0x7fffffffffffffffL
        -0x8000000000000000L
        -0x1
        0x123456789abcdefL
        0x0
    .end array-data
.end method

.method public static fillShorts()[S
    .registers 1

    const/4 v0, 0x6

    .line 59
    new-array v0, v0, [S

    fill-array-data v0, :array_0

    return-object v0

    nop

    :array_0
    .array-data 2
        0x1s
        -0x2s
        0x12cs
        0x7fffs
        -0x8000s
        0x7s
    .end array-data
.end method

.method public static filledNewArray(III)[I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c"
        }
    .end annotation

    .line 24
    filled-new-array {p0, p1, p2}, [I

    move-result-object p0

    return-object p0
.end method

.method public static filledNewArrayFive(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)[Ljava/lang/Object;
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d",
            "e"
        }
    .end annotation

    .line 29
    filled-new-array {p0, p1, p2, p3, p4}, [Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public static filledNewArrayRange(IIIIIII)[I
    .registers 7
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d",
            "e",
            "f",
            "g"
        }
    .end annotation

    .line 34
    filled-new-array/range {p0 .. p6}, [I

    move-result-object p0

    return-object p0
.end method

.method public static firstOfLast([[Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "grid",
            "replacement"
        }
    .end annotation

    .line 176
    array-length v0, p0

    add-int/lit8 v0, v0, -0x1

    aget-object v0, p0, v0

    const/4 v1, 0x0

    .line 177
    aget-object v2, v0, v1

    .line 178
    aput-object p1, v0, v1

    .line 179
    aput-object v0, p0, v1

    return-object v2
.end method

.method public static flipBooleans([ZI)Z
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "arr",
            "i"
        }
    .end annotation

    .line 126
    aget-boolean v0, p0, p1

    xor-int/lit8 v1, v0, 0x1

    .line 127
    aput-boolean v1, p0, p1

    return v0
.end method

.method public static jagged(I)[[Ljava/lang/String;
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 102
    new-array v0, p0, [[Ljava/lang/String;

    const/4 v1, 0x0

    :goto_0
    if-ge v1, p0, :cond_0

    add-int/lit8 v2, v1, 0x1

    .line 104
    new-array v3, v2, [Ljava/lang/String;

    aput-object v3, v0, v1

    move v1, v2

    goto :goto_0

    :cond_0
    return-object v0
.end method

.method public static lengthOfAny(Ljava/lang/Object;)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 205
    instance-of v0, p0, [I

    if-eqz v0, :cond_0

    .line 206
    check-cast p0, [I

    array-length p0, p0

    return p0

    .line 208
    :cond_0
    instance-of v0, p0, [Ljava/lang/Object;

    if-eqz v0, :cond_1

    .line 209
    check-cast p0, [Ljava/lang/Object;

    array-length p0, p0

    return p0

    :cond_1
    const/4 p0, -0x1

    return p0
.end method

.method public static multi(II)[[I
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

    const/4 v0, 0x2

    .line 92
    new-array v0, v0, [I

    const/4 v1, 0x1

    aput p1, v0, v1

    const/4 p1, 0x0

    aput p0, v0, p1

    sget-object p0, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;

    invoke-static {p0, v0}, Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;[I)Ljava/lang/Object;

    move-result-object p0

    check-cast p0, [[I

    return-object p0
.end method

.method public static multiThree()[[[J
    .registers 4

    const/4 v0, 0x3

    .line 97
    new-array v1, v0, [I

    const/4 v2, 0x2

    const/4 v3, 0x4

    aput v3, v1, v2

    const/4 v3, 0x1

    aput v0, v1, v3

    const/4 v0, 0x0

    aput v2, v1, v0

    sget-object v0, Ljava/lang/Long;->TYPE:Ljava/lang/Class;

    invoke-static {v0, v1}, Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;[I)Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [[[J

    return-object v0
.end method

.method public static negateShort([SI)S
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "arr",
            "i"
        }
    .end annotation

    .line 148
    aget-short v0, p0, p1

    neg-int v1, v0

    int-to-short v1, v1

    .line 149
    aput-short v1, p0, p1

    return v0
.end method

.method public static nestedInitialiser(I)[[I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    const/4 v0, 0x1

    const/4 v1, 0x2

    .line 111
    filled-new-array {v0, v1}, [I

    move-result-object v0

    const/4 v1, 0x4

    filled-new-array {p0, v1}, [I

    move-result-object p0

    const/4 v1, 0x0

    new-array v1, v1, [I

    filled-new-array {v0, p0, v1}, [[I

    move-result-object p0

    return-object p0
.end method

.method public static newArrays(I)[Ljava/lang/Object;
    .registers 12
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 8
    new-array v0, p0, [Z

    .line 9
    new-array v1, p0, [B

    .line 10
    new-array v2, p0, [C

    .line 11
    new-array v3, p0, [S

    .line 12
    new-array v4, p0, [I

    .line 13
    new-array v5, p0, [J

    .line 14
    new-array v6, p0, [F

    .line 15
    new-array v7, p0, [D

    .line 16
    new-array v8, p0, [Ljava/lang/String;

    .line 17
    new-array v9, p0, [Ljava/lang/Object;

    .line 18
    new-array v10, p0, [[I

    .line 19
    filled-new-array/range {v0 .. v10}, [Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public static scaleFloat([FIF)F
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "arr",
            "i",
            "k"
        }
    .end annotation

    .line 169
    aget v0, p0, p1

    mul-float/2addr p2, v0

    .line 170
    aput p2, p0, p1

    return v0
.end method

.method public static single(Ljava/lang/String;)[Ljava/lang/String;
    .registers 1
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 39
    filled-new-array {p0}, [Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static sumAndDouble([I)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "arr"
        }
    .end annotation

    const/4 v0, 0x0

    move v1, v0

    .line 117
    :goto_0
    array-length v2, p0

    if-ge v0, v2, :cond_0

    .line 118
    aget v2, p0, v0

    add-int/2addr v1, v2

    mul-int/lit8 v2, v2, 0x2

    .line 119
    aput v2, p0, v0

    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    :cond_0
    return v1
.end method

.method public static swapBytes([BII)B
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "arr",
            "i",
            "j"
        }
    .end annotation

    .line 133
    aget-byte v0, p0, p1

    .line 134
    aget-byte v1, p0, p2

    aput-byte v1, p0, p1

    .line 135
    aput-byte v0, p0, p2

    return v0
.end method

.method public static upperChar([CI)C
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "arr",
            "i"
        }
    .end annotation

    .line 141
    aget-char v0, p0, p1

    .line 142
    invoke-static {v0}, Ljava/lang/Character;->toUpperCase(C)C

    move-result v1

    aput-char v1, p0, p1

    return v0
.end method

.method public static varargs varargsLength([I)I
    .registers 1
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .line 216
    array-length p0, p0

    return p0
.end method
