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
    .registers 7
    .param p0, "arr"    # [D
    .param p1, "v"    # D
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

    .line 162
    const/4 v0, 0x0

    aget-wide v1, p0, v0

    add-double/2addr v1, p1

    aput-wide v1, p0, v0

    .line 163
    aget-wide v0, p0, v0

    const-wide/high16 v2, 0x4000000000000000L    # 2.0

    div-double/2addr v0, v2

    const/4 v2, 0x1

    aput-wide v0, p0, v2

    .line 164
    aget-wide v0, p0, v2

    return-wide v0
.end method

.method public static accumulateLong([JJ)J
    .registers 7
    .param p0, "arr"    # [J
    .param p1, "v"    # J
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

    .line 155
    const/4 v0, 0x0

    aget-wide v1, p0, v0

    add-long/2addr v1, p1

    aput-wide v1, p0, v0

    .line 156
    aget-wide v0, p0, v0

    const-wide/16 v2, 0x2

    mul-long/2addr v0, v2

    const/4 v2, 0x1

    aput-wide v0, p0, v2

    .line 157
    aget-wide v0, p0, v2

    return-wide v0
.end method

.method public static copyAndSort([I)[I
    .registers 6
    .param p0, "src"    # [I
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
    .local v0, "copy":[I
    array-length v1, p0

    const/4 v2, 0x1

    add-int/2addr v1, v2

    new-array v1, v1, [I

    .line 198
    .local v1, "dst":[I
    const/4 v3, 0x0

    array-length v4, v0

    invoke-static {v0, v3, v1, v2, v4}, Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V

    .line 199
    invoke-static {v1}, Ljava/util/Arrays;->sort([I)V

    .line 200
    return-object v1
.end method

.method public static countNonNull([Ljava/lang/Object;)I
    .registers 5
    .param p0, "arr"    # [Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "arr"
        }
    .end annotation

    .line 185
    const/4 v0, 0x0

    .line 186
    .local v0, "n":I
    array-length v1, p0

    const/4 v2, 0x0

    :goto_0
    if-ge v2, v1, :cond_1

    aget-object v3, p0, v2

    .line 187
    .local v3, "o":Ljava/lang/Object;
    if-eqz v3, :cond_0

    .line 188
    add-int/lit8 v0, v0, 0x1

    .line 186
    .end local v3    # "o":Ljava/lang/Object;
    :cond_0
    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 191
    :cond_1
    return v0
.end method

.method public static fillBooleans()[Z
    .registers 1

    .line 44
    const/4 v0, 0x5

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

    .line 49
    const/4 v0, 0x7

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

    .line 54
    const/4 v0, 0x5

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

    .line 79
    const/4 v0, 0x5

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

    .line 69
    const/4 v0, 0x5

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

    .line 64
    const/4 v0, 0x7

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

    .line 84
    const/16 v0, 0x1a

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

    .line 74
    const/4 v0, 0x7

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

    .line 59
    const/4 v0, 0x6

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
    .registers 4
    .param p0, "a"    # I
    .param p1, "b"    # I
    .param p2, "c"    # I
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

    move-result-object v0

    return-object v0
.end method

.method public static filledNewArrayFive(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)[Ljava/lang/Object;
    .registers 6
    .param p0, "a"    # Ljava/lang/Object;
    .param p1, "b"    # Ljava/lang/Object;
    .param p2, "c"    # Ljava/lang/Object;
    .param p3, "d"    # Ljava/lang/Object;
    .param p4, "e"    # Ljava/lang/Object;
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

    move-result-object v0

    return-object v0
.end method

.method public static filledNewArrayRange(IIIIIII)[I
    .registers 8
    .param p0, "a"    # I
    .param p1, "b"    # I
    .param p2, "c"    # I
    .param p3, "d"    # I
    .param p4, "e"    # I
    .param p5, "f"    # I
    .param p6, "g"    # I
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

    move-result-object v0

    return-object v0
.end method

.method public static firstOfLast([[Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    .registers 5
    .param p0, "grid"    # [[Ljava/lang/String;
    .param p1, "replacement"    # Ljava/lang/String;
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

    .line 177
    .local v0, "last":[Ljava/lang/String;
    const/4 v1, 0x0

    aget-object v2, v0, v1

    .line 178
    .local v2, "first":Ljava/lang/String;
    aput-object p1, v0, v1

    .line 179
    aput-object v0, p0, v1

    .line 180
    return-object v2
.end method

.method public static flipBooleans([ZI)Z
    .registers 4
    .param p0, "arr"    # [Z
    .param p1, "i"    # I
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

    .line 127
    .local v0, "old":Z
    xor-int/lit8 v1, v0, 0x1

    aput-boolean v1, p0, p1

    .line 128
    return v0
.end method

.method public static jagged(I)[[Ljava/lang/String;
    .registers 4
    .param p0, "n"    # I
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

    .line 103
    .local v0, "out":[[Ljava/lang/String;
    const/4 v1, 0x0

    .local v1, "i":I
    :goto_0
    if-ge v1, p0, :cond_0

    .line 104
    add-int/lit8 v2, v1, 0x1

    new-array v2, v2, [Ljava/lang/String;

    aput-object v2, v0, v1

    .line 103
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 106
    .end local v1    # "i":I
    :cond_0
    return-object v0
.end method

.method public static lengthOfAny(Ljava/lang/Object;)I
    .registers 2
    .param p0, "o"    # Ljava/lang/Object;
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
    move-object v0, p0

    check-cast v0, [I

    array-length v0, v0

    return v0

    .line 208
    :cond_0
    instance-of v0, p0, [Ljava/lang/Object;

    if-eqz v0, :cond_1

    .line 209
    move-object v0, p0

    check-cast v0, [Ljava/lang/Object;

    array-length v0, v0

    return v0

    .line 211
    :cond_1
    const/4 v0, -0x1

    return v0
.end method

.method public static multi(II)[[I
    .registers 4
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

    .line 92
    const/4 v0, 0x2

    new-array v0, v0, [I

    const/4 v1, 0x1

    aput p1, v0, v1

    const/4 v1, 0x0

    aput p0, v0, v1

    sget-object v1, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;

    invoke-static {v1, v0}, Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;[I)Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [[I

    return-object v0
.end method

.method public static multiThree()[[[J
    .registers 4

    .line 97
    const/4 v0, 0x3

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
    .param p0, "arr"    # [S
    .param p1, "i"    # I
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

    .line 149
    .local v0, "s":S
    neg-int v1, v0

    int-to-short v1, v1

    aput-short v1, p0, p1

    .line 150
    return v0
.end method

.method public static nestedInitialiser(I)[[I
    .registers 4
    .param p0, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 111
    const/4 v0, 0x1

    const/4 v1, 0x2

    filled-new-array {v0, v1}, [I

    move-result-object v0

    const/4 v1, 0x4

    filled-new-array {p0, v1}, [I

    move-result-object v1

    const/4 v2, 0x0

    new-array v2, v2, [I

    filled-new-array {v0, v1, v2}, [[I

    move-result-object v0

    return-object v0
.end method

.method public static newArrays(I)[Ljava/lang/Object;
    .registers 13
    .param p0, "n"    # I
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
    .local v0, "z":[Z
    new-array v1, p0, [B

    .line 10
    .local v1, "b":[B
    new-array v2, p0, [C

    .line 11
    .local v2, "c":[C
    new-array v3, p0, [S

    .line 12
    .local v3, "s":[S
    new-array v4, p0, [I

    .line 13
    .local v4, "i":[I
    new-array v5, p0, [J

    .line 14
    .local v5, "j":[J
    new-array v6, p0, [F

    .line 15
    .local v6, "f":[F
    new-array v7, p0, [D

    .line 16
    .local v7, "d":[D
    new-array v8, p0, [Ljava/lang/String;

    .line 17
    .local v8, "str":[Ljava/lang/String;
    new-array v9, p0, [Ljava/lang/Object;

    .line 18
    .local v9, "obj":[Ljava/lang/Object;
    new-array v10, p0, [[I

    .line 19
    .local v10, "ii":[[I
    filled-new-array/range {v0 .. v10}, [Ljava/lang/Object;

    move-result-object v11

    return-object v11
.end method

.method public static scaleFloat([FIF)F
    .registers 5
    .param p0, "arr"    # [F
    .param p1, "i"    # I
    .param p2, "k"    # F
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

    .line 170
    .local v0, "old":F
    mul-float v1, v0, p2

    aput v1, p0, p1

    .line 171
    return v0
.end method

.method public static single(Ljava/lang/String;)[Ljava/lang/String;
    .registers 2
    .param p0, "s"    # Ljava/lang/String;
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

    move-result-object v0

    return-object v0
.end method

.method public static sumAndDouble([I)I
    .registers 4
    .param p0, "arr"    # [I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "arr"
        }
    .end annotation

    .line 116
    const/4 v0, 0x0

    .line 117
    .local v0, "sum":I
    const/4 v1, 0x0

    .local v1, "i":I
    :goto_0
    array-length v2, p0

    if-ge v1, v2, :cond_0

    .line 118
    aget v2, p0, v1

    add-int/2addr v0, v2

    .line 119
    aget v2, p0, v1

    mul-int/lit8 v2, v2, 0x2

    aput v2, p0, v1

    .line 117
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 121
    .end local v1    # "i":I
    :cond_0
    return v0
.end method

.method public static swapBytes([BII)B
    .registers 5
    .param p0, "arr"    # [B
    .param p1, "i"    # I
    .param p2, "j"    # I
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
    .local v0, "t":B
    aget-byte v1, p0, p2

    aput-byte v1, p0, p1

    .line 135
    aput-byte v0, p0, p2

    .line 136
    return v0
.end method

.method public static upperChar([CI)C
    .registers 4
    .param p0, "arr"    # [C
    .param p1, "i"    # I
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
    .local v0, "c":C
    invoke-static {v0}, Ljava/lang/Character;->toUpperCase(C)C

    move-result v1

    aput-char v1, p0, p1

    .line 143
    return v0
.end method

.method public static varargs varargsLength([I)I
    .registers 2
    .param p0, "xs"    # [I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .line 216
    array-length v0, p0

    return v0
.end method
